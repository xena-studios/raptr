//! The manager: one background task that keeps the agent and the tunnels matching
//! the servers being shared, with backoff on failures.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::process::Child;
use tokio::sync::Notify;

use crate::storage::paths::Paths;
use crate::{ConsoleLine, Event, LineSource, Result};

use super::agent::{
    Saved, SavedTunnel, ensure_agent, kill_leftover, load_saved, parse_secret, pid_path,
    read_secret, save_saved, secret_path, spawn_agent,
};
use super::api::{ApiError, Live, call, find, origin_config, tunnel_live, tunnel_local_port};
use super::{CLAIM_TIMEOUT, Target, ascii};

pub struct Playit {
    pub(super) s: Arc<Shared>,
}

pub(super) struct Shared {
    pub(super) rt: tokio::runtime::Handle,
    pub(super) paths: Paths,
    pub(super) http: reqwest::Client,
    pub(super) events: async_channel::Sender<Event>,
    pub(super) st: Mutex<St>,
    pub(super) wake: Notify,
}

#[derive(Default)]
pub(super) struct St {
    pub(super) saved: Saved,
    pub(super) secret: Option<String>,
    /// Running servers, shared or not, and what their tunnel needs.
    pub(super) running: HashMap<String, Target>,
    pub(super) live: HashMap<String, Live>,
    /// What's wrong with the agent as a whole (download failed, crashed…).
    pub(super) agent_problem: Option<String>,
    pub(super) agent_starting: bool,
    child: Option<Child>,
    task: bool,
    pub(super) claim: Option<(String, String)>,
    pub(super) claim_error: Option<String>,
    pub(super) claim_generation: u64,
    agent_id: Option<String>,
    shutting_down: bool,
    /// Set once this process owns the data folder (see [`Playit::take_ownership`]):
    /// only the owner runs the agent or ends one left behind.
    owner: bool,
}

impl St {
    fn wanted(&self) -> Vec<(String, Target)> {
        if self.secret.is_none() || self.shutting_down || !self.owner {
            return Vec::new();
        }
        self.running
            .iter()
            .filter(|(id, _)| self.saved.shared.contains(*id))
            .map(|(id, t)| (id.clone(), t.clone()))
            .collect()
    }
}

impl Playit {
    pub(crate) fn new(
        rt: tokio::runtime::Handle,
        paths: Paths,
        http: reqwest::Client,
        events: async_channel::Sender<Event>,
    ) -> Self {
        let st = St {
            saved: load_saved(&paths),
            secret: read_secret(&paths),
            ..St::default()
        };
        Self {
            s: Arc::new(Shared {
                rt,
                paths,
                http,
                events,
                st: Mutex::new(st),
                wake: Notify::new(),
            }),
        }
    }

    /// Makes this process the one that runs the playit agent: ends an agent an earlier
    /// run left behind, then starts sharing what should be shared. Called by the
    /// control server once it has won the data folder's endpoint, so a CLI command or
    /// a second app never touches the agent of the app that owns the folder.
    pub(crate) fn take_ownership(&self) {
        kill_leftover(&self.s.paths);
        self.s.st.lock().unwrap().owner = true;
        self.s.ensure_task();
        self.s.wake.notify_one();
    }

    /// A server started (`Some`) or stopped (`None`).
    pub(crate) fn set_running(&self, id: &str, target: Option<Target>) {
        let mut st = self.s.st.lock().unwrap();
        match target {
            Some(t) => {
                st.running.insert(id.to_string(), t);
            }
            None => {
                st.running.remove(id);
                st.live.remove(id);
            }
        }
        drop(st);
        self.s.ensure_task();
        self.s.wake.notify_one();
    }

    /// Ends the agent right away. Call when quitting.
    pub(crate) fn shutdown(&self) {
        let mut st = self.s.st.lock().unwrap();
        st.shutting_down = true;
        if let Some(mut child) = st.child.take() {
            let _ = child.start_kill();
        }
        // The PID file is the owner's; another process's must stay.
        if st.owner {
            let _ = std::fs::remove_file(pid_path(&self.s.paths));
        }
        drop(st);
        self.s.wake.notify_one();
    }
}

impl Shared {
    /// The share went online or offline: one activity entry per change.
    fn note_online(&self, id: &str, online: bool, address: Option<&str>, why: Option<&str>) {
        use crate::storage::activity::{Event as Activity, Kind};
        let entry = if online {
            Activity::new(
                Kind::Network,
                match address {
                    Some(a) => format!("Online on playit.gg at {a}"),
                    None => "Online on playit.gg".to_string(),
                },
            )
            .event("playit_online")
            .subject(address.unwrap_or_default())
        } else {
            Activity::new(Kind::Network, "Offline on playit.gg")
                .event("playit_offline")
                .maybe_detail(why.map(str::to_string))
        };
        entry.actor(None).record(&self.paths, id);
        let _ = self.events.try_send(Event::Activity { id: id.into() });
    }

    fn say(&self, id: &str, text: String) {
        let _ = self.events.try_send(Event::Console {
            id: id.into(),
            line: ConsoleLine {
                source: LineSource::Raptr,
                text,
            },
        });
    }

    pub(super) fn ensure_task(self: &Arc<Self>) {
        let mut st = self.st.lock().unwrap();
        if st.task || st.wanted().is_empty() {
            return;
        }
        st.task = true;
        drop(st);
        self.rt.spawn(run(self.clone()));
    }
}

/// Keeps the agent and the tunnels going while any shared server runs.
pub(super) async fn run(s: Arc<Shared>) {
    let mut failures: u32 = 0;
    let mut started_at = Instant::now();
    let mut next_check = Instant::now();
    loop {
        let (wanted, secret) = {
            let mut st = s.st.lock().unwrap();
            let wanted = st.wanted();
            if wanted.is_empty() {
                if let Some(mut child) = st.child.take() {
                    let _ = child.start_kill();
                    let _ = std::fs::remove_file(pid_path(&s.paths));
                }
                st.agent_problem = None;
                st.agent_starting = false;
                st.task = false;
                return;
            }
            (wanted, st.secret.clone().unwrap_or_default())
        };

        // Start the agent, or notice it stopped.
        let exited = {
            let mut st = s.st.lock().unwrap();
            match st.child.as_mut().map(|c| c.try_wait()) {
                Some(Ok(Some(status))) => {
                    st.child = None;
                    Some(format!("playit stopped unexpectedly ({status})"))
                }
                Some(Err(e)) => {
                    st.child = None;
                    Some(format!("playit stopped unexpectedly ({e})"))
                }
                Some(Ok(None)) => None,
                None => {
                    st.agent_starting = true;
                    Some(String::new())
                }
            }
        };
        if let Some(why) = exited {
            if !why.is_empty() {
                tracing::warn!("{why}");
                if started_at.elapsed() > Duration::from_secs(300) {
                    failures = 0;
                }
                failures += 1;
                let wait = backoff(failures);
                s.st.lock().unwrap().agent_problem = Some(format!(
                    "{why}. Trying again in {} seconds.",
                    wait.as_secs()
                ));
                pause(&s, wait).await;
                continue;
            }
            let started = match ensure_agent(&s.http, &s.paths).await {
                Ok(exe) => spawn_agent(&s.paths, &exe),
                Err(e) => Err(e),
            };
            match started {
                Ok(child) => {
                    // When quitting meanwhile, the child is dropped (and killed) here.
                    {
                        let mut st = s.st.lock().unwrap();
                        if !st.shutting_down {
                            st.child = Some(child);
                            st.agent_problem = None;
                        }
                    }
                    started_at = Instant::now();
                    next_check = Instant::now();
                }
                Err(e) => {
                    failures += 1;
                    let wait = backoff(failures);
                    {
                        let mut st = s.st.lock().unwrap();
                        st.agent_starting = false;
                        st.agent_problem =
                            Some(format!("{e} Trying again in {} seconds.", wait.as_secs()));
                    }
                    pause(&s, wait).await;
                    continue;
                }
            }
        }

        if Instant::now() >= next_check {
            let all_online = match reconcile(&s, &secret, &wanted).await {
                Ok(all_online) => {
                    let mut st = s.st.lock().unwrap();
                    st.agent_problem = None;
                    st.agent_starting = false;
                    all_online
                }
                Err(ApiError::BadSecret) => {
                    // The loop's next turn stops the agent.
                    let _ = std::fs::remove_file(secret_path(&s.paths));
                    let mut st = s.st.lock().unwrap();
                    st.secret = None;
                    st.claim_error = Some(ApiError::BadSecret.words());
                    st.live.clear();
                    false
                }
                Err(e) => {
                    let mut st = s.st.lock().unwrap();
                    st.agent_problem = Some(e.words());
                    false
                }
            };
            next_check = Instant::now() + Duration::from_secs(if all_online { 60 } else { 10 });
        }
        tokio::select! {
            _ = s.wake.notified() => next_check = Instant::now(),
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }
}

pub(super) fn backoff(failures: u32) -> Duration {
    Duration::from_secs((5u64 << failures.min(5).saturating_sub(1)).min(120))
}

/// Waits, but wakes early when something changes (a server stops, sharing is turned off).
async fn pause(s: &Shared, wait: Duration) {
    tokio::select! {
        _ = s.wake.notified() => {}
        _ = tokio::time::sleep(wait) => {}
    }
}

/// Makes sure every wanted server has a working tunnel, and reads their addresses.
/// Returns whether they're all online.
async fn reconcile(
    s: &Arc<Shared>,
    secret: &str,
    wanted: &[(String, Target)],
) -> Result<bool, ApiError> {
    let http = &s.http;
    let run = call(http, Some(secret), "/v1/agents/rundata", json!({})).await?;
    let agent_id = run
        .get("agent_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    s.st.lock().unwrap().agent_id = agent_id.clone();
    let list = call(http, Some(secret), "/v1/tunnels/list", json!({})).await?;

    let mut all_online = true;
    for (id, target) in wanted {
        let saved = s.st.lock().unwrap().saved.tunnels.get(id).cloned();
        let existing = saved
            .filter(|t| t.kind == target.kind.key())
            .and_then(|t| find(&list, "tunnels", &t.id));
        let live = match existing {
            Some(tunnel) => {
                let tunnel_id = tunnel.get("id").and_then(Value::as_str).unwrap_or_default();
                if tunnel.get("user_enabled").and_then(Value::as_bool) == Some(false) {
                    let body = json!({ "tunnel_id": tunnel_id, "enabled": true });
                    if let Err(e) = call(http, Some(secret), "/tunnels/enable", body).await {
                        tracing::warn!("playit: couldn't turn the tunnel on: {}", e.words());
                    }
                }
                if tunnel_local_port(tunnel) != Some(target.port) {
                    let body = json!({
                        "tunnel_id": tunnel_id,
                        "new_agent_id": null,
                        "new_config": origin_config(target.port),
                    });
                    if let Err(e) = call(http, Some(secret), "/v1/tunnels/config", body).await {
                        tracing::warn!("playit: couldn't change the tunnel's port: {}", e.words());
                    }
                }
                tunnel_live(&run, tunnel)
            }
            None => match create_tunnel(http, secret, agent_id.as_deref(), target).await {
                Ok(tunnel_id) => {
                    let mut st = s.st.lock().unwrap();
                    st.saved.tunnels.insert(
                        id.clone(),
                        SavedTunnel {
                            id: tunnel_id,
                            kind: target.kind.key().into(),
                        },
                    );
                    save_saved(&s.paths, &st.saved);
                    Live {
                        message: Some("Making a public address…".into()),
                        ..Live::default()
                    }
                }
                Err(ApiError::BadSecret) => return Err(ApiError::BadSecret),
                Err(e) => Live {
                    message: Some(e.words()),
                    problem: true,
                    ..Live::default()
                },
            },
        };
        all_online &= live.online;

        let mut st = s.st.lock().unwrap();
        if !st.running.contains_key(id) || !st.saved.shared.contains(id) {
            continue; // stopped or unshared meanwhile
        }
        let announced = st.live.get(id).and_then(|l| l.announced.clone());
        let was_online = st.live.get(id).is_some_and(|l| l.online);
        if live.online != was_online {
            s.note_online(
                id,
                live.online,
                live.address.as_deref(),
                live.message.as_deref(),
            );
        }
        let announce = live.online && live.address != announced;
        let mut live = live;
        live.announced = if announce {
            live.address.clone()
        } else {
            announced
        };
        if announce && let Some(address) = &live.address {
            s.say(id, format!("Shared online at {address}"));
        }
        st.live.insert(id.clone(), live);
    }
    Ok(all_online)
}

async fn create_tunnel(
    http: &reqwest::Client,
    secret: &str,
    agent_id: Option<&str>,
    target: &Target,
) -> Result<String, ApiError> {
    let name = match ascii(&target.name, 28) {
        n if n.is_empty() => "Raptr server".to_string(),
        n => n,
    };
    let software = match ascii(&target.game, 32) {
        g if g.is_empty() => "Game server".to_string(),
        g => g,
    };
    let body = json!({
        "name": name,
        "protocol": target.kind.protocol_json(&software),
        "origin": { "type": "agent", "data": {
            "agent_id": agent_id,
            "config": origin_config(target.port),
        }},
        "endpoint": { "type": "region", "details": { "region": "global", "port": null } },
        "enabled": true,
    });
    let created = call(http, Some(secret), "/v1/tunnels/create", body).await?;
    created
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ApiError::Other("playit.gg didn't say which tunnel it made.".into()))
}

/// Waits for the user to approve the claim, then trades it for the agent secret.
pub(super) async fn claim(s: &Shared, code: &str, generation: u64) -> Result<String, String> {
    let cancelled = || s.st.lock().unwrap().claim_generation != generation;
    let deadline = Instant::now() + CLAIM_TIMEOUT;
    let version = format!("Raptr {}", env!("CARGO_PKG_VERSION"));
    loop {
        if cancelled() {
            return Err(String::new());
        }
        if Instant::now() > deadline {
            return Err("The link wasn't approved in time. Try again.".into());
        }
        let body = json!({ "code": code, "agent_type": "self-managed", "version": version });
        match call(&s.http, None, "/claim/setup", body).await {
            Ok(Value::String(state)) if state == "UserAccepted" => break,
            Ok(Value::String(state)) if state == "UserRejected" => {
                return Err("The link was declined on playit.gg.".into());
            }
            Ok(_) => {}
            Err(ApiError::Fail(_)) => {
                return Err("The link expired. Try again.".into());
            }
            Err(e) => tracing::debug!("playit claim: {}", e.words()),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    for _ in 0..30 {
        if cancelled() {
            return Err(String::new());
        }
        match call(&s.http, None, "/claim/exchange", json!({ "code": code })).await {
            Ok(data) => {
                if let Some(secret) = data
                    .get("secret_key")
                    .and_then(Value::as_str)
                    .and_then(parse_secret)
                {
                    return Ok(secret);
                }
                return Err("playit.gg sent an unexpected reply. Try again.".into());
            }
            Err(ApiError::Fail(v)) if v == "UserRejected" || v == "CodeExpired" => {
                return Err("The link was declined or expired. Try again.".into());
            }
            Err(e) => tracing::debug!("playit claim exchange: {}", e.words()),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Err("playit.gg approved the link but didn't finish it. Try again.".into())
}

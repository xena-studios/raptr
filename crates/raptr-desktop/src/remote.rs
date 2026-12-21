//! Other machines' engines, reached over SSH (`ssh box raptr proxy`, through
//! [`raptr_core::integrations::machines`]). The window talks to them with the same three
//! commands as to the engine in this process, plus a machine id.
//!
//! Each machine gets one connection, opened the first time something asks for it,
//! opened again with a growing pause when it drops, and closed after a while with no
//! subscribers and no calls. Requests are matched to replies by their JSON-RPC id, and
//! the engine's events go to every subscriber whose filter wants them. How the
//! connection is doing goes to the window as `machine-state` events.
//!
//! Raptr Cloud's machines (ids with an underscore, `mch_…`; SSH machines' ids never have
//! one) keep the same bookkeeping here, and [`crate::cloud::supervise`] runs their session.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use raptr_core::integrations::machines::{self as remote, MachineError};
use raptr_core::protocol::{Compat, Subscribe, compatible};
use raptr_core::storage::paths::Paths;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter as _, Manager as _};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::cloud::Cloud;
use crate::engine::RpcFailure;

/// How long a connection stays open with no subscribers and no calls.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// The longest pause between tries to reconnect.
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// How long a call waits for a connection that's on its way.
const CONNECT_WAIT: Duration = Duration::from_secs(20);

/// How a machine's connection is doing, as the window's `ConnectionState` reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConnState {
    Connecting,
    Connected,
    Reconnecting {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Offline {
        reason: String,
    },
    NotInstalled,
    NotRunning,
    UpdateNeeded,
}

impl ConnState {
    fn usable(&self) -> bool {
        matches!(self, ConnState::Connected | ConnState::UpdateNeeded)
    }
}

#[derive(Clone, Serialize)]
struct StatePayload<'a> {
    machine: &'a str,
    state: &'a ConnState,
}

type Reply = Result<Value, RpcFailure>;

struct Subscriber {
    filter: Subscribe,
    channel: Channel<Value>,
}

/// One machine's connection.
pub(crate) struct Remote {
    pub(crate) id: String,
    pub(crate) state: Mutex<ConnState>,
    /// Lines to send, while connected.
    pub(crate) outbox: Mutex<Option<mpsc::UnboundedSender<String>>>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    subscribers: Mutex<HashMap<u32, Subscriber>>,
    /// The filter last sent to the engine (`None`: nothing asked).
    pub(crate) asked: Mutex<Option<String>>,
    next_id: AtomicU64,
    last_used: Mutex<Instant>,
    /// Try to connect now (Reconnect, or a call while waiting to retry).
    pub(crate) wake: Notify,
    /// Stop for good (the machine was removed).
    pub(crate) stop: Notify,
    /// The state changed (for calls waiting to connect).
    changed: tokio::sync::watch::Sender<()>,
}

/// Every machine's connection.
pub struct Remotes {
    paths: Paths,
    cloud: Arc<Cloud>,
    app: std::sync::OnceLock<AppHandle>,
    remotes: Mutex<HashMap<String, Arc<Remote>>>,
    next_sub: AtomicU32,
}

/// Raptr Cloud's machine ids hold an underscore; SSH machines' never do.
pub fn is_cloud(id: &str) -> bool {
    id.contains('_')
}

impl Remotes {
    pub fn new(paths: Paths, cloud: Arc<Cloud>) -> Self {
        Remotes {
            paths,
            cloud,
            app: std::sync::OnceLock::new(),
            remotes: Mutex::new(HashMap::new()),
            next_sub: AtomicU32::new(1),
        }
    }

    /// Where `machine-state` events go (set once the app is up).
    pub fn set_app(&self, app: AppHandle) {
        let _ = self.app.set(app);
    }

    /// The machine's connection, started if it wasn't.
    fn get(&self, id: &str) -> Result<Arc<Remote>, RpcFailure> {
        let mut remotes = self.remotes.lock().unwrap();
        if let Some(r) = remotes.get(id) {
            return Ok(r.clone());
        }
        // Cloud machines are Cloud's to know; SSH ones are in machines.toml.
        if !is_cloud(id) {
            let known =
                remote::get(&self.paths, id).map_err(|e| RpcFailure::failed(e.to_string()))?;
            if known.is_none() {
                return Err(RpcFailure::failed(format!(
                    "no machine \"{id}\"; see machines_list"
                )));
            }
        }
        let (changed, _) = tokio::sync::watch::channel(());
        let r = Arc::new(Remote {
            id: id.to_string(),
            state: Mutex::new(ConnState::Connecting),
            outbox: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(HashMap::new()),
            asked: Mutex::new(None),
            next_id: AtomicU64::new(1),
            last_used: Mutex::new(Instant::now()),
            wake: Notify::new(),
            stop: Notify::new(),
            changed,
        });
        remotes.insert(id.to_string(), r.clone());
        let app = self.app.get().cloned();
        let task = r.clone();
        if is_cloud(id) {
            let cloud = self.cloud.clone();
            tauri::async_runtime::spawn(
                async move { crate::cloud::supervise(task, cloud, app).await },
            );
        } else {
            let paths = self.paths.clone();
            tauri::async_runtime::spawn(async move { supervise(task, paths, app).await });
        }
        Ok(r)
    }

    /// Runs one method on the machine's engine.
    pub async fn call(&self, machine: &str, method: &str, params: Value) -> Reply {
        let r = self.get(machine)?;
        r.touch();
        r.wait_usable().await?;
        let id = r.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        r.pending.lock().unwrap().insert(id, tx);
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if !r.send(line.to_string()) {
            r.pending.lock().unwrap().remove(&id);
            return Err(RpcFailure::failed(r.unreachable()));
        }
        let reply = rx
            .await
            .unwrap_or_else(|_| Err(RpcFailure::failed(r.unreachable())));
        r.touch();
        reply
    }

    /// Sends the engine's events that `filter` wants down `channel`, until unsubscribe.
    pub fn subscribe(
        &self,
        machine: &str,
        filter: Subscribe,
        channel: Channel<Value>,
    ) -> Result<u32, RpcFailure> {
        let r = self.get(machine)?;
        let id = self.next_sub.fetch_add(1, Ordering::Relaxed);
        r.subscribers
            .lock()
            .unwrap()
            .insert(id, Subscriber { filter, channel });
        r.touch();
        r.sync_subscription();
        Ok(id)
    }

    pub fn unsubscribe(&self, machine: &str, id: u32) {
        let r = self.remotes.lock().unwrap().get(machine).cloned();
        if let Some(r) = r
            && r.subscribers.lock().unwrap().remove(&id).is_some()
        {
            r.touch();
            r.sync_subscription();
        }
    }

    /// Ends every subscription (the window closed).
    pub fn drop_subscriptions(&self) {
        for r in self.remotes.lock().unwrap().values() {
            r.subscribers.lock().unwrap().clear();
            r.sync_subscription();
        }
    }

    /// How the machine's connection is doing (connecting, if nothing asked for it yet).
    pub fn state(&self, machine: &str) -> ConnState {
        match self.get(machine) {
            Ok(r) => r.state.lock().unwrap().clone(),
            Err(e) => ConnState::Offline { reason: e.message },
        }
    }

    /// Drops the connection and connects again now.
    pub fn reconnect(&self, machine: &str) -> Result<(), RpcFailure> {
        let r = self.get(machine)?;
        // Closing the outbox ends the live connection; the supervisor then tries again
        // at once rather than after its pause.
        r.outbox.lock().unwrap().take();
        r.wake.notify_one();
        Ok(())
    }

    /// Forgets every Raptr Cloud machine's session (signed out, or another Cloud).
    pub fn forget_cloud(&self) {
        let ids: Vec<String> = self
            .remotes
            .lock()
            .unwrap()
            .keys()
            .filter(|id| is_cloud(id))
            .cloned()
            .collect();
        for id in ids {
            self.forget(&id);
        }
    }

    /// Cloud machines waiting after a failure try again now (signed in again).
    pub fn wake_cloud(&self) {
        for (id, r) in self.remotes.lock().unwrap().iter() {
            if is_cloud(id) {
                r.wake.notify_one();
            }
        }
    }

    /// An idle connection's supervisor ended: forget it, so the next use starts afresh.
    pub(crate) fn drop_idle(&self, r: &Arc<Remote>) {
        let mut all = self.remotes.lock().unwrap();
        if all.get(&r.id).is_some_and(|x| Arc::ptr_eq(x, r)) {
            all.remove(&r.id);
        }
    }

    /// Forgets the machine (it was removed).
    pub fn forget(&self, machine: &str) {
        if let Some(r) = self.remotes.lock().unwrap().remove(machine) {
            r.stop.notify_one();
            r.outbox.lock().unwrap().take();
            r.fail_pending("the machine was removed");
        }
    }
}

impl Remote {
    fn touch(&self) {
        *self.last_used.lock().unwrap() = Instant::now();
    }

    fn send(&self, line: String) -> bool {
        self.outbox
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|tx| tx.send(line).is_ok())
    }

    fn unreachable(&self) -> String {
        match &*self.state.lock().unwrap() {
            ConnState::NotInstalled => format!("Raptr isn't installed on {}.", self.id),
            ConnState::NotRunning => format!("Raptr isn't running on {}.", self.id),
            ConnState::Offline { reason } => reason.clone(),
            _ if is_cloud(&self.id) => {
                "Can't reach this machine through Raptr Cloud right now; reconnecting.".into()
            }
            _ => format!("Can't reach {} right now; reconnecting.", self.id),
        }
    }

    /// Waits a while for a connection on its way; fails at once when it's down.
    async fn wait_usable(&self) -> Result<(), RpcFailure> {
        let mut changed = self.changed.subscribe();
        let until = tokio::time::Instant::now() + CONNECT_WAIT;
        loop {
            let state = self.state.lock().unwrap().clone();
            match state {
                s if s.usable() => return Ok(()),
                ConnState::Connecting | ConnState::Reconnecting { .. } => {}
                // Waiting to try again. Calls never cut the pause short: each try is an
                // SSH sign-in, and a screen asking every few seconds would look like an
                // attack to the machine (fail2ban). Only Reconnect does.
                _ => return Err(RpcFailure::failed(self.unreachable())),
            }
            if tokio::time::timeout_at(until, changed.changed())
                .await
                .is_err()
            {
                return Err(RpcFailure::failed(self.unreachable()));
            }
        }
    }

    pub(crate) fn set_state(&self, state: ConnState, app: Option<&AppHandle>) {
        {
            let mut current = self.state.lock().unwrap();
            if *current == state {
                return;
            }
            *current = state.clone();
        }
        let _ = self.changed.send(());
        if let Some(app) = app {
            let _ = app.emit(
                "machine-state",
                StatePayload {
                    machine: &self.id,
                    state: &state,
                },
            );
        }
    }

    pub(crate) fn fail_pending(&self, why: &str) {
        for (_, tx) in self.pending.lock().unwrap().drain() {
            let _ = tx.send(Err(RpcFailure::failed(why.to_string())));
        }
    }

    /// Asks the engine for what the subscribers want together, if that changed. The
    /// engine keeps one subscription per connection.
    pub(crate) fn sync_subscription(&self) {
        // The union is worked out while holding `asked`, so two changes at once can't
        // send their subscriptions in the other order.
        let mut asked = self.asked.lock().unwrap();
        let filter = union(self.subscribers.lock().unwrap().values().map(|s| &s.filter));
        let key = filter.as_ref().map(|f| f.to_string());
        if *asked == key {
            return;
        }
        let (method, params) = match filter {
            Some(f) => ("subscribe", f),
            None => ("unsubscribe", json!({})),
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        // Sent now if connected; otherwise on connecting (asked stays unset).
        if self.send(line.to_string()) {
            *asked = key;
        }
    }

    /// One line from the engine: a reply, or an event for the subscribers.
    pub(crate) fn receive(&self, line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if message.get("method").and_then(Value::as_str) == Some("event") {
            let Some(event) = message.get("params") else {
                return;
            };
            let mut gone = Vec::new();
            for (id, s) in self.subscribers.lock().unwrap().iter() {
                if wants(&s.filter, event) && s.channel.send(event.clone()).is_err() {
                    gone.push(*id);
                }
            }
            if !gone.is_empty() {
                let mut subs = self.subscribers.lock().unwrap();
                for id in gone {
                    subs.remove(&id);
                }
            }
            return;
        }
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return;
        };
        let Some(tx) = self.pending.lock().unwrap().remove(&id) else {
            return;
        };
        let reply = match message.get("error") {
            Some(error) => Err(RpcFailure {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(-32000),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("it failed")
                    .to_string(),
            }),
            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = tx.send(reply);
    }

    pub(crate) fn idle(&self) -> bool {
        self.subscribers.lock().unwrap().is_empty()
            && self.pending.lock().unwrap().is_empty()
            && self.last_used.lock().unwrap().elapsed() > IDLE
    }
}

/// How long a connection must stay up before a drop counts as a fresh start.
const STABLE: Duration = Duration::from_secs(30);

/// The pause before the next try: doubling up to [`MAX_BACKOFF`] while tries fail or
/// connections drop soon after they open, back to the start only after a connection
/// stayed up for [`STABLE`].
#[derive(Debug)]
pub(crate) struct Backoff {
    next: Duration,
}

impl Backoff {
    const FIRST: Duration = Duration::from_secs(1);

    pub(crate) fn new() -> Self {
        Backoff { next: Self::FIRST }
    }

    /// A try failed: wait this long.
    pub(crate) fn failed(&mut self) -> Duration {
        let wait = self.next;
        self.next = (self.next * 2).min(MAX_BACKOFF);
        wait
    }

    /// A connection that was up for `uptime` dropped: wait this long.
    pub(crate) fn dropped(&mut self, uptime: Duration) -> Duration {
        if uptime >= STABLE {
            self.next = Self::FIRST;
            Duration::from_millis(500)
        } else {
            self.failed()
        }
    }
}

/// Keeps one machine connected while it's wanted: connects, serves the connection until
/// it drops, waits (longer each time, or until Reconnect), and connects again.
async fn supervise(r: Arc<Remote>, paths: Paths, app: Option<AppHandle>) {
    let app = app.as_ref();
    let mut backoff = Backoff::new();
    let mut first = true;
    loop {
        let Ok(Some(machine)) = remote::get(&paths, &r.id) else {
            r.set_state(
                ConnState::Offline {
                    reason: format!("{} isn't in Raptr's machines any more.", r.id),
                },
                app,
            );
            r.fail_pending("the machine was removed");
            return;
        };
        r.set_state(
            if first {
                ConnState::Connecting
            } else {
                ConnState::Reconnecting { reason: None }
            },
            app,
        );
        let attempt = remote::connect(&machine.ssh, false, Some("app")).await;
        let waited = match attempt {
            Ok((connection, hello)) => {
                first = false;
                let opened = std::time::Instant::now();
                let engine = hello.get("version").and_then(Value::as_str).unwrap_or("");
                let state = match compatible(env!("CARGO_PKG_VERSION"), engine) {
                    Compat::Ok => ConnState::Connected,
                    _ => ConnState::UpdateNeeded,
                };
                let why = serve(&r, connection, state, app).await;
                r.fail_pending(&why);
                if r.idle() {
                    // Nobody's using it: it's opened again when something asks.
                    tracing::info!("closed the idle connection to {}", r.id);
                    break;
                }
                r.set_state(ConnState::Reconnecting { reason: Some(why) }, app);
                backoff.dropped(opened.elapsed())
            }
            Err(e) => {
                let state = match &e {
                    MachineError::NotInstalled { .. } => ConnState::NotInstalled,
                    MachineError::NotRunning { .. } => ConnState::NotRunning,
                    other if !first && backoff.next <= Duration::from_secs(8) => {
                        ConnState::Reconnecting {
                            reason: Some(other.to_string()),
                        }
                    }
                    other => ConnState::Offline {
                        reason: other.to_string(),
                    },
                };
                r.set_state(state, app);
                r.fail_pending(&e.to_string());
                first = false;
                let wait = backoff.failed();
                if r.idle() {
                    break;
                }
                wait
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(waited) => {}
            // Reconnect tries now, but keeps the pause for the next failure.
            _ = r.wake.notified() => {}
            _ = r.stop.notified() => return,
        }
    }
    // Idle: forget this connection, so the next use starts a fresh one.
    if let Some(app) = app
        && let Some(remotes) = app.try_state::<Remotes>()
    {
        remotes.drop_idle(&r);
    }
}

/// Serves one live connection until it ends; returns why it ended.
async fn serve(
    r: &Arc<Remote>,
    connection: remote::Connection,
    state: ConnState,
    app: Option<&AppHandle>,
) -> String {
    let (mut writer, mut reader) = connection.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    *r.outbox.lock().unwrap() = Some(tx);
    *r.asked.lock().unwrap() = None;
    r.set_state(state, app);
    r.sync_subscription();
    let mut idle_check = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            line = rx.recv() => match line {
                Some(line) => {
                    if let Err(e) = writer.send(&line).await {
                        r.outbox.lock().unwrap().take();
                        return format!("the connection closed: {e}");
                    }
                }
                // Reconnect or forget closed the outbox.
                None => return "it was asked to reconnect".into(),
            },
            line = reader.next_line() => match line {
                Ok(line) => r.receive(&line),
                Err(e) => {
                    r.outbox.lock().unwrap().take();
                    return e.to_string();
                }
            },
            _ = idle_check.tick() => {
                if r.idle() {
                    r.outbox.lock().unwrap().take();
                    return "nobody was using it".into();
                }
            }
            _ = r.stop.notified() => {
                r.outbox.lock().unwrap().take();
                return "the machine was removed".into();
            }
        }
    }
}

/// One filter wanting everything the given ones want (`None` for none), as the TS
/// LineTransport does.
pub(crate) fn union<'a>(filters: impl Iterator<Item = &'a Subscribe>) -> Option<Value> {
    let filters: Vec<&Subscribe> = filters.collect();
    if filters.is_empty() {
        return None;
    }
    let servers = if filters.iter().any(|f| f.servers.is_none()) {
        Value::Null
    } else {
        let mut all: Vec<&String> = filters
            .iter()
            .flat_map(|f| f.servers.iter().flatten())
            .collect();
        all.sort();
        all.dedup();
        json!(all)
    };
    Some(json!({
        "servers": servers,
        "console": filters.iter().any(|f| f.console),
        "stats": filters.iter().any(|f| f.stats),
    }))
}

/// Whether an event (as JSON, so a newer engine's events pass too) is one `filter`
/// wants, as `Subscribe::wants` decides.
pub(crate) fn wants(filter: &Subscribe, event: &Value) -> bool {
    let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
    let ok = match kind {
        "console" => filter.console,
        "stats" | "players" | "db_host_stats" => filter.stats,
        _ => true,
    };
    if !ok {
        return false;
    }
    let about_server = matches!(
        kind,
        "server_deleted"
            | "state"
            | "console"
            | "stats"
            | "players"
            | "busy"
            | "backups_changed"
            | "java_hint"
            | "diagnosis"
            | "activity"
    );
    match (
        &filter.servers,
        about_server.then(|| event.get("id")).flatten(),
    ) {
        (Some(servers), Some(Value::String(id))) => servers.iter().any(|s| s == id),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(servers: Option<&[&str]>, console: bool, stats: bool) -> Subscribe {
        Subscribe {
            servers: servers.map(|s| s.iter().map(|x| x.to_string()).collect()),
            console,
            stats,
        }
    }

    #[test]
    fn filters_combine_like_the_web_app() {
        assert_eq!(union(std::iter::empty()), None);
        let a = sub(Some(&["smp"]), true, false);
        let b = sub(Some(&["lobby", "smp"]), false, true);
        assert_eq!(
            union([&a, &b].into_iter()),
            Some(json!({ "servers": ["lobby", "smp"], "console": true, "stats": true }))
        );
        let all = sub(None, false, false);
        assert_eq!(
            union([&a, &all].into_iter()),
            Some(json!({ "servers": null, "console": true, "stats": false }))
        );
    }

    #[test]
    fn events_go_where_filters_want_them() {
        let smp_console = sub(Some(&["smp"]), true, false);
        let line = json!({ "type": "console", "id": "smp", "line": {} });
        assert!(wants(&smp_console, &line));
        assert!(!wants(
            &smp_console,
            &json!({ "type": "console", "id": "other" })
        ));
        assert!(!wants(
            &smp_console,
            &json!({ "type": "stats", "id": "smp" })
        ));
        // Not about a server: always.
        assert!(wants(&smp_console, &json!({ "type": "servers_changed" })));
        // A newer engine's event: passes.
        assert!(wants(
            &smp_console,
            &json!({ "type": "something_new", "id": "x" })
        ));
    }

    #[test]
    fn the_pause_grows_until_a_connection_stays_up() {
        let mut b = Backoff::new();
        let waits: Vec<u64> = (0..8).map(|_| b.failed().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
        // A connection that drops straight after hello doesn't start over...
        assert_eq!(b.dropped(Duration::from_secs(2)), Duration::from_secs(60));
        // ...one that stayed up does.
        assert_eq!(b.dropped(STABLE), Duration::from_millis(500));
        assert_eq!(b.failed(), Duration::from_secs(1));
        let mut b = Backoff::new();
        assert_eq!(b.dropped(Duration::ZERO), Duration::from_secs(1));
        assert_eq!(b.dropped(Duration::ZERO), Duration::from_secs(2));
    }

    #[test]
    fn states_read_as_the_web_app_expects() {
        assert_eq!(
            serde_json::to_value(ConnState::Offline {
                reason: "no".into()
            })
            .unwrap(),
            json!({ "state": "offline", "reason": "no" })
        );
        assert_eq!(
            serde_json::to_value(ConnState::Reconnecting { reason: None }).unwrap(),
            json!({ "state": "reconnecting" })
        );
        assert_eq!(
            serde_json::to_value(ConnState::NotInstalled).unwrap(),
            json!({ "state": "not_installed" })
        );
    }
}

//! The engine inside the app, and the three commands the web view uses to reach it:
//! `rpc` (one protocol method), `subscribe` (events over a channel) and `unsubscribe`.
//! The web view gets nothing else: every screen goes through the protocol, exactly as a
//! client on the control socket would. Each takes a machine: `local` (or none) is this
//! computer's engine (the one in this process, or the data folder's owner when another
//! engine stays its owner: [`crate::owner`]), any other the machine's engine over SSH
//! ([`crate::remote`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use raptr_core::Core;
use raptr_core::integrations::control::{CallError, Server};
use raptr_core::protocol::{Event, Subscribe};
use serde::Serialize;
use serde_json::Value;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{broadcast, watch};

use crate::owner::OwnerLink;
use crate::remote::{Remotes, union, wants};

/// This computer's engine, among machines.
const LOCAL: &str = "local";
/// How long a call waits for the data folder to be claimed (a guest handing over its
/// servers takes a few seconds).
const START_WAIT: Duration = Duration::from_secs(30);

fn is_local(machine: &Option<String>) -> bool {
    machine.as_deref().is_none_or(|m| m == LOCAL)
}

/// Who runs this computer's servers, for the window ([`crate::owner`]).
#[derive(Clone)]
pub enum Mode {
    /// The data folder is being claimed.
    Starting,
    /// The engine in this process owns it ([`Engine::server`]).
    Owner,
    /// Another engine owns it, and this app is its client.
    Client(Arc<OwnerLink>),
    /// Nobody can be reached, saying why (claiming carries on meanwhile).
    Unavailable(String),
}

struct Subscriber {
    filter: Subscribe,
    channel: Channel<Value>,
}

/// What the app keeps for the engine.
pub struct Engine {
    pub core: Core,
    /// The control server, once this process owns the data folder: it serves the socket
    /// and is the window's way in.
    pub server: OnceLock<Server>,
    mode: watch::Sender<Mode>,
    /// The window's subscriptions to this computer's engine, whoever runs it: they carry
    /// on when a client becomes the owner.
    subscribers: Mutex<HashMap<u32, Subscriber>>,
    next: AtomicU32,
}

impl Engine {
    pub fn new(core: Core) -> Self {
        Engine {
            core,
            server: OnceLock::new(),
            mode: watch::Sender::new(Mode::Starting),
            subscribers: Mutex::new(HashMap::new()),
            next: AtomicU32::new(1),
        }
    }

    /// Who runs the servers now. Once there's an engine (or it's known there isn't),
    /// the window reads everything again: what it read meanwhile failed, or came from
    /// another engine.
    pub fn set_mode(&self, mode: Mode) {
        let ready = !matches!(mode, Mode::Starting);
        self.mode.send_replace(mode);
        if ready {
            self.reread();
        }
    }

    /// Makes `link` the way to the servers, unless its connection ended already.
    pub fn set_client(&self, link: Arc<OwnerLink>) -> bool {
        let set = self.mode.send_if_modified(|mode| {
            if link.closed() {
                return false;
            }
            *mode = Mode::Client(link.clone());
            true
        });
        if set {
            link.sync(self.wanted());
            self.reread();
        }
        set
    }

    /// `link`'s connection ended: if it was the way to the servers, they're being
    /// claimed again (true).
    pub fn drop_client(&self, link: &Arc<OwnerLink>) -> bool {
        self.mode.send_if_modified(|mode| match mode {
            Mode::Client(current) if Arc::ptr_eq(current, link) => {
                *mode = Mode::Starting;
                true
            }
            _ => false,
        })
    }

    /// Who runs the servers now. Only owner.rs's tests ask, and they run on Unix.
    #[cfg(all(test, unix))]
    pub fn mode(&self) -> Mode {
        self.mode.borrow().clone()
    }

    /// Waits a while for the data folder to be claimed.
    async fn ready(&self) -> Result<Mode, RpcFailure> {
        let mut mode = self.mode.subscribe();
        let claimed =
            tokio::time::timeout(START_WAIT, mode.wait_for(|m| !matches!(m, Mode::Starting))).await;
        match claimed {
            Ok(Ok(mode)) => match &*mode {
                Mode::Unavailable(why) => Err(RpcFailure::failed(why.clone())),
                mode => Ok(mode.clone()),
            },
            _ => Err(RpcFailure::failed("Raptr is still starting".into())),
        }
    }

    /// Sends this process's engine's events to the subscribers for as long as it runs.
    pub fn pump(&self, app: tauri::AppHandle, mut events: broadcast::Receiver<Event>) {
        tauri::async_runtime::spawn(async move {
            use tauri::Manager as _;
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let event = match events.recv().await {
                    Ok(event) => event,
                    Err(RecvError::Lagged(missed)) => Event::Lagged { missed },
                    Err(RecvError::Closed) => return,
                };
                if let Ok(value) = serde_json::to_value(&event) {
                    app.state::<Engine>().fan_out(&value);
                }
            }
        });
    }

    /// One event to every subscriber that wants it.
    pub fn fan_out(&self, event: &Value) {
        let mut subscribers = self.subscribers.lock().unwrap();
        // The web view went away: forget its subscriptions.
        subscribers
            .retain(|_, s| !wants(&s.filter, event) || s.channel.send(event.clone()).is_ok());
    }

    /// Tells the window to read everything again (as after missed events).
    fn reread(&self) {
        if let Ok(lagged) = serde_json::to_value(Event::Lagged { missed: 0 }) {
            self.fan_out(&lagged);
        }
    }

    /// What the subscribers want together, for an owner this app is a client of.
    fn wanted(&self) -> Option<Value> {
        union(self.subscribers.lock().unwrap().values().map(|s| &s.filter))
    }

    /// Asks the owner this app is a client of for what the subscribers want now.
    fn resync(&self) {
        if let Mode::Client(link) = &*self.mode.borrow() {
            link.sync(self.wanted());
        }
    }
}

/// A failed call, as the TypeScript client's `RpcError` reads it.
#[derive(Debug, Serialize)]
pub struct RpcFailure {
    pub code: i64,
    pub message: String,
}

impl RpcFailure {
    /// The engine refused, or the machine couldn't be reached.
    pub fn failed(message: String) -> Self {
        RpcFailure {
            code: -32000,
            message,
        }
    }
}

impl From<CallError> for RpcFailure {
    fn from(e: CallError) -> Self {
        RpcFailure {
            code: e.code,
            message: e.message,
        }
    }
}

/// Runs one protocol method on a machine's engine.
#[tauri::command]
pub async fn rpc(
    engine: State<'_, Engine>,
    remotes: State<'_, Remotes>,
    machine: Option<String>,
    method: String,
    params: Value,
) -> Result<Value, RpcFailure> {
    if !is_local(&machine) {
        let machine = machine.unwrap_or_default();
        return remotes.call(&machine, &method, params).await;
    }
    match engine.ready().await? {
        Mode::Client(link) => link.call(&method, params).await,
        _ => match engine.server.get() {
            Some(server) => Ok(server.call(&method, params).await?),
            None => Err(RpcFailure::failed("Raptr is still starting".into())),
        },
    }
}

/// Sends a machine's engine's events that `filter` wants down `channel` until
/// `unsubscribe`. Returns the subscription's id.
#[tauri::command]
pub fn subscribe(
    engine: State<'_, Engine>,
    remotes: State<'_, Remotes>,
    machine: Option<String>,
    filter: Subscribe,
    channel: Channel<Value>,
) -> Result<u32, RpcFailure> {
    if !is_local(&machine) {
        return remotes.subscribe(&machine.unwrap_or_default(), filter, channel);
    }
    let id = engine.next.fetch_add(1, Ordering::Relaxed);
    engine
        .subscribers
        .lock()
        .unwrap()
        .insert(id, Subscriber { filter, channel });
    engine.resync();
    Ok(id)
}

#[tauri::command]
pub fn unsubscribe(
    engine: State<'_, Engine>,
    remotes: State<'_, Remotes>,
    machine: Option<String>,
    id: u32,
) {
    if !is_local(&machine) {
        return remotes.unsubscribe(&machine.unwrap_or_default(), id);
    }
    if engine.subscribers.lock().unwrap().remove(&id).is_some() {
        engine.resync();
    }
}

/// Ends every subscription (the window closed, and its web view with it).
pub fn drop_subscriptions(engine: &Engine) {
    engine.subscribers.lock().unwrap().clear();
    engine.resync();
}

/// An error from the web view, kept in the app's log.
#[tauri::command]
pub fn log_error(message: String) {
    tracing::error!(target: "webview", "{message}");
}

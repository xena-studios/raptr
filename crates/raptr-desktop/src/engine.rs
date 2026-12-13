//! The engine inside the app, and the three commands the web view uses to reach it:
//! `rpc` (one protocol method), `subscribe` (events over a channel) and `unsubscribe`.
//! The web view gets nothing else: every screen goes through the protocol, exactly as a
//! client on the control socket would. Each takes a machine: `local` (or none) is the
//! engine in this process, any other the machine's engine over SSH ([`crate::remote`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use raptr_core::Core;
use raptr_core::integrations::control::{CallError, Server};
use raptr_core::protocol::{Event, Subscribe};
use serde::Serialize;
use serde_json::Value;
use tauri::State;
use tauri::ipc::Channel;

use crate::remote::Remotes;

/// This computer's engine, among machines.
const LOCAL: &str = "local";

fn is_local(machine: &Option<String>) -> bool {
    machine.as_deref().is_none_or(|m| m == LOCAL)
}

/// What the app keeps for the engine.
pub struct Engine {
    pub core: Core,
    /// The control server: owns the data folder, serves the socket, and is the window's
    /// way in. Set once the app has started.
    pub server: OnceLock<Server>,
    subscriptions: Mutex<HashMap<u32, tauri::async_runtime::JoinHandle<()>>>,
    next: AtomicU32,
}

impl Engine {
    pub fn new(core: Core) -> Self {
        Engine {
            core,
            server: OnceLock::new(),
            subscriptions: Mutex::new(HashMap::new()),
            next: AtomicU32::new(1),
        }
    }

    fn server(&self) -> Result<&Server, RpcFailure> {
        self.server.get().ok_or(RpcFailure {
            code: -32000,
            message: "Raptr is still starting".into(),
        })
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
    Ok(engine.server()?.call(&method, params).await?)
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
    let mut events = engine.server()?.events();
    let id = engine.next.fetch_add(1, Ordering::Relaxed);
    let task = tauri::async_runtime::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(missed)) => Event::Lagged { missed },
                Err(RecvError::Closed) => return,
            };
            if !filter.wants(&event) {
                continue;
            }
            let Ok(value) = serde_json::to_value(&event) else {
                continue;
            };
            if channel.send(value).is_err() {
                // The web view went away.
                return;
            }
        }
    });
    engine.subscriptions.lock().unwrap().insert(id, task);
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
    if let Some(task) = engine.subscriptions.lock().unwrap().remove(&id) {
        task.abort();
    }
}

/// Ends every subscription (the window closed, and its web view with it).
pub fn drop_subscriptions(engine: &Engine) {
    for (_, task) in engine.subscriptions.lock().unwrap().drain() {
        task.abort();
    }
}

/// An error from the web view, kept in the app's log.
#[tauri::command]
pub fn log_error(message: String) {
    tracing::error!(target: "webview", "{message}");
}

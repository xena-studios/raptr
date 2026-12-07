//! The engine inside the app, and the three commands the web view uses to reach it:
//! `rpc` (one protocol method), `subscribe` (events over a channel) and `unsubscribe`.
//! The web view gets nothing else: every screen goes through the protocol, exactly as a
//! client on the control socket would.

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
    code: i64,
    message: String,
}

impl From<CallError> for RpcFailure {
    fn from(e: CallError) -> Self {
        RpcFailure {
            code: e.code,
            message: e.message,
        }
    }
}

/// Runs one protocol method.
#[tauri::command]
pub async fn rpc(
    engine: State<'_, Engine>,
    method: String,
    params: Value,
) -> Result<Value, RpcFailure> {
    Ok(engine.server()?.call(&method, params).await?)
}

/// Sends the engine's events that `filter` wants down `channel` until `unsubscribe`.
/// Returns the subscription's id.
#[tauri::command]
pub fn subscribe(
    engine: State<'_, Engine>,
    filter: Subscribe,
    channel: Channel<Event>,
) -> Result<u32, RpcFailure> {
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
            if filter.wants(&event) && channel.send(event).is_err() {
                // The web view went away.
                return;
            }
        }
    });
    engine.subscriptions.lock().unwrap().insert(id, task);
    Ok(id)
}

#[tauri::command]
pub fn unsubscribe(engine: State<'_, Engine>, id: u32) {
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

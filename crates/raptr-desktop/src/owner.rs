//! Who runs this computer's servers: the engine in this process, or, when another one
//! owns the data folder and stays (`raptr serve`, or a guest engine its app keeps
//! starting again), that engine, reached as a client on its control socket.
//!
//! [`start`] claims the folder ([`control::claim`]): it takes it over from a guest
//! engine, more than once if the guest's app starts it again in the moment between (the
//! race packaged QA found with Marble), and otherwise becomes a client of the owner. While
//! a client, losing the owner (it quit, or handed over) claims the folder again, so the
//! app owns it once nobody else does. The window never waits on a claim that went
//! nowhere: calls fail with what's wrong, and once there's an engine the window is told
//! to read everything again.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use raptr_core::integrations::control::{self, Claim, Client, Hook, Server, StartError};
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager as _};
use tauri_plugin_dialog::{DialogExt as _, MessageDialogKind};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::{mpsc, oneshot};

use crate::engine::{Engine, Mode, RpcFailure};

/// What the window is told while an engine holds the data folder without answering.
pub const SILENT_OWNER: &str = "Another Raptr engine holds your servers' data folder but \
     isn't answering. Raptr keeps trying; if this lasts, quit the other Raptr (or stop \
     `raptr serve`) and open Raptr again.";
/// How long to wait before claiming again after a claim found a silent owner.
const RETRY: Duration = Duration::from_secs(5);

/// Claims the data folder in the background; the window opens meanwhile.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || claim(&app, true));
}

/// Claims the data folder until this app owns it or is a client of its owner.
fn claim(app: &AppHandle, first: bool) {
    let mut told = false;
    loop {
        let engine = app.state::<Engine>();
        match control::claim(&engine.core, Some(on_show(app))) {
            Ok(Claim::Owner(server)) => return become_owner(app, server),
            // Another Raptr app: its window, not this one (as when it's found at launch).
            Ok(Claim::Client(hello)) if first && hello["window"] == true => {
                if let Ok(mut other) = Client::connect(engine.core.paths()) {
                    let _ = other.call("show_window", json!({}));
                }
                crate::mark_quitting();
                app.exit(0);
                return;
            }
            Ok(Claim::Client(hello)) => {
                let paths = engine.core.paths().clone();
                let (events, gone) = (app.clone(), app.clone());
                let connected = tauri::async_runtime::block_on(OwnerLink::connect(
                    &paths,
                    move |event| events.state::<Engine>().fan_out(event),
                    move |link, why| owner_gone(&gone, link, &why),
                ));
                match connected {
                    // Unless it went away already: then claim again.
                    Ok(link) if engine.set_client(link.clone()) => {
                        tracing::info!(
                            "another engine owns the data folder ({}): Raptr is its client",
                            owner_name(&hello)
                        );
                        return;
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("couldn't connect to the data folder's owner: {e}"),
                }
            }
            Err(StartError::AlreadyRunning) => {
                tracing::warn!("the data folder's owner doesn't answer; trying again");
                engine.set_mode(Mode::Unavailable(SILENT_OWNER.into()));
                if !told {
                    told = true;
                    app.dialog()
                        .message(SILENT_OWNER)
                        .title("Raptr can't reach your servers yet")
                        .kind(MessageDialogKind::Warning)
                        .show(|_| {});
                }
                std::thread::sleep(RETRY);
                continue;
            }
            Err(e) => {
                tracing::error!("{e}");
                engine.set_mode(Mode::Unavailable(format!(
                    "Raptr couldn't start its engine: {e}"
                )));
                let app = app.clone();
                app.dialog()
                    .message(format!("Raptr couldn't start its engine: {e}"))
                    .kind(MessageDialogKind::Error)
                    .show(move |_| {
                        crate::mark_quitting();
                        app.exit(1);
                    });
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// How the owner's `hello` names it, for the log.
fn owner_name(hello: &Value) -> String {
    match hello["guest"].as_str() {
        Some(app) => format!("a guest engine of {app}"),
        None => "raptr serve".into(),
    }
}

/// This process owns the data folder: it serves the socket, runs the servers, and starts
/// the ones set to start (and those a guest handed over).
fn become_owner(app: &AppHandle, server: Server) {
    let engine = app.state::<Engine>();
    let events = server.events();
    if engine.server.set(server).is_err() {
        // Can't happen: an owner never lets go while the app runs.
        return;
    }
    engine.pump(app.clone(), events);
    engine.set_mode(Mode::Owner);
    engine.core.start_autostart_servers();
    crate::notify::watch(app.clone());
    crate::tray::refresh(app);
}

/// The owner this app was a client of went away (it quit, or handed over): claim again.
fn owner_gone(app: &AppHandle, link: &Arc<OwnerLink>, why: &str) {
    // Not yet the app's link: the claim that connected it claims again itself.
    if !app.state::<Engine>().drop_client(link) {
        return;
    }
    tracing::info!("the data folder's owner went away ({why}); claiming it");
    let app = app.clone();
    std::thread::spawn(move || claim(&app, false));
}

/// What the owner does for `show_window`: bring this app's window forward.
fn on_show(app: &AppHandle) -> Hook {
    let show_app = app.clone();
    Arc::new(move || {
        let app = show_app.clone();
        let _ = show_app.run_on_main_thread(move || crate::window::show_main(&app));
    })
}

type Reply = Result<Value, RpcFailure>;

/// A connection to the engine that owns the data folder, as a client on its socket.
pub struct OwnerLink {
    outbox: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    next_id: AtomicU64,
    /// The filter last sent (`None`: no subscription).
    asked: Mutex<Option<String>>,
    /// The connection ended.
    closed: AtomicBool,
}

#[cfg(unix)]
fn into_tokio(stream: control::RawStream) -> std::io::Result<tokio::net::UnixStream> {
    stream.set_nonblocking(true)?;
    tokio::net::UnixStream::from_std(stream)
}

#[cfg(not(unix))]
fn into_tokio(stream: control::RawStream) -> std::io::Result<tokio::net::TcpStream> {
    stream.set_nonblocking(true)?;
    tokio::net::TcpStream::from_std(stream)
}

impl OwnerLink {
    /// Connects to the owner and says hello. Its events go to `on_event`; `on_close` runs
    /// once when the connection ends, with why.
    pub async fn connect(
        paths: &Paths,
        on_event: impl Fn(&Value) + Send + 'static,
        on_close: impl FnOnce(&Arc<OwnerLink>, String) + Send + 'static,
    ) -> Result<Arc<OwnerLink>, String> {
        let (stream, token) = control::open_raw(paths).map_err(|e| e.to_string())?;
        let stream = into_tokio(stream).map_err(|e| e.to_string())?;
        let (reader, mut writer) = tokio::io::split(stream);
        let (outbox, mut lines) = mpsc::unbounded_channel::<String>();
        let link = Arc::new(OwnerLink {
            outbox,
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            asked: Mutex::new(None),
            closed: AtomicBool::new(false),
        });
        tauri::async_runtime::spawn(async move {
            while let Some(mut line) = lines.recv().await {
                line.push('\n');
                if writer.write_all(line.as_bytes()).await.is_err() {
                    return;
                }
            }
        });
        let reading = link.clone();
        tauri::async_runtime::spawn(async move {
            let mut reader = BufReader::new(reader).lines();
            let why = loop {
                match reader.next_line().await {
                    Ok(Some(line)) => reading.receive(&on_event, &line),
                    Ok(None) => break "the engine closed the connection".to_string(),
                    Err(e) => break e.to_string(),
                }
            };
            reading.closed.store(true, Ordering::SeqCst);
            reading.fail_pending("Raptr lost its connection to the engine; reconnecting.");
            on_close(&reading, why);
        });
        link.call("hello", json!({ "token": token, "client": "app" }))
            .await
            .map_err(|e| e.message)?;
        Ok(link)
    }

    /// The connection ended.
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Runs one method on the owner.
    pub async fn call(&self, method: &str, params: Value) -> Reply {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        // Checked after the reply is awaited: a connection that ends from here on fails it.
        if self.closed() || self.outbox.send(line.to_string()).is_err() {
            self.pending.lock().unwrap().remove(&id);
            return Err(gone());
        }
        rx.await.unwrap_or_else(|_| Err(gone()))
    }

    /// Asks the owner for the events `filter` wants (`None`: none), if that changed.
    pub fn sync(&self, filter: Option<Value>) {
        let mut asked = self.asked.lock().unwrap();
        let key = filter.as_ref().map(Value::to_string);
        if *asked == key {
            return;
        }
        let (method, params) = match filter {
            Some(f) => ("subscribe", f),
            None => ("unsubscribe", json!({})),
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if self.outbox.send(line.to_string()).is_ok() {
            *asked = key;
        }
    }

    /// One line from the owner: an event for the subscribers, or a reply.
    fn receive(&self, on_event: &impl Fn(&Value), line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if message.get("method").and_then(Value::as_str) == Some("event") {
            if let Some(event) = message.get("params") {
                on_event(event);
            }
            return;
        }
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return;
        };
        let Some(tx) = self.pending.lock().unwrap().remove(&id) else {
            return;
        };
        let _ = tx.send(match message.get("error") {
            Some(error) => Err(RpcFailure {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(-32000),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("it failed")
                    .to_string(),
            }),
            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
        });
    }

    fn fail_pending(&self, why: &str) {
        for (_, tx) in self.pending.lock().unwrap().drain() {
            let _ = tx.send(Err(RpcFailure::failed(why.to_string())));
        }
    }
}

fn gone() -> RpcFailure {
    RpcFailure::failed("Raptr lost its connection to the engine; reconnecting.".into())
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{BufRead as _, BufReader as StdBufReader, Write as _};
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc as std_mpsc;

    use raptr_core::integrations::control::SOCKET_FILE;

    use super::*;

    /// An engine owning `paths`' folder for one connection: it answers `hello` and
    /// `list_servers`, and with `leave_after_subscribe` sends one event when subscribed
    /// to, then goes away (as a guest does when it hands over). Otherwise it goes away
    /// right after `hello`.
    fn fake_owner(paths: &Paths, leave_after_subscribe: bool) -> std::thread::JoinHandle<()> {
        let listener = UnixListener::bind(paths.root().join(SOCKET_FILE)).unwrap();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut out = stream.try_clone().unwrap();
            for line in StdBufReader::new(stream).lines() {
                let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
                let (id, method) = (&request["id"], request["method"].as_str().unwrap());
                let result = match method {
                    "hello" => json!({ "app": "raptr", "guest": "marble" }),
                    "list_servers" => json!([]),
                    _ => json!({}),
                };
                let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result });
                writeln!(out, "{reply}").unwrap();
                match method {
                    "hello" if !leave_after_subscribe => return,
                    "subscribe" => {
                        let event = json!({
                            "jsonrpc": "2.0",
                            "method": "event",
                            "params": { "type": "servers_changed" },
                        });
                        writeln!(out, "{event}").unwrap();
                        return;
                    }
                    _ => {}
                }
            }
        })
    }

    /// A short data folder, so the socket's path fits.
    fn folder() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        (dir, paths)
    }

    fn connect(
        paths: &Paths,
    ) -> (
        Arc<OwnerLink>,
        std_mpsc::Receiver<Value>,
        std_mpsc::Receiver<String>,
    ) {
        let (events, heard) = std_mpsc::channel();
        let (closed, gone) = std_mpsc::channel();
        let link = tauri::async_runtime::block_on(OwnerLink::connect(
            paths,
            move |event| {
                let _ = events.send(event.clone());
            },
            move |_, why| {
                let _ = closed.send(why);
            },
        ))
        .unwrap();
        (link, heard, gone)
    }

    /// As a client the app calls the owner and hears its events, and learns when the
    /// owner goes away, so it can claim the folder again.
    #[test]
    fn a_client_calls_the_owner_hears_its_events_and_sees_it_go() {
        let (_dir, paths) = folder();
        let owner = fake_owner(&paths, true);
        let (link, heard, gone) = connect(&paths);
        let servers = tauri::async_runtime::block_on(link.call("list_servers", json!({})));
        assert_eq!(servers.unwrap(), json!([]));

        let filter = json!({ "servers": null, "console": false, "stats": false });
        link.sync(Some(filter.clone()));
        let event = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(event["type"], "servers_changed");
        gone.recv_timeout(Duration::from_secs(5)).unwrap();
        owner.join().unwrap();
        assert!(link.closed());
        // The same filter isn't sent twice; calls now fail at once, saying why.
        link.sync(Some(filter));
        let after = tauri::async_runtime::block_on(link.call("list_servers", json!({})));
        assert!(after.unwrap_err().message.contains("lost its connection"));
    }

    /// The race behind "Raptr is still starting": the owner goes away between the app
    /// connecting to it and the app using that connection. The app doesn't keep the dead
    /// connection (the claim that made it claims again), and a live one that drops
    /// later puts the app back to claiming.
    #[test]
    fn an_owner_that_goes_away_meanwhile_is_not_kept() {
        let (_dir, paths) = folder();
        let engine = Engine::new(raptr_core::Core::new(paths.clone()).unwrap());

        let owner = fake_owner(&paths, false);
        let (early, _, gone) = connect(&paths);
        gone.recv_timeout(Duration::from_secs(5)).unwrap();
        owner.join().unwrap();
        assert!(!engine.set_client(early.clone()));
        assert!(matches!(engine.mode(), Mode::Starting));
        // Its close isn't the app's to act on.
        assert!(!engine.drop_client(&early));

        std::fs::remove_file(paths.root().join(SOCKET_FILE)).unwrap();
        let owner = fake_owner(&paths, true);
        let (live, _, gone) = connect(&paths);
        assert!(engine.set_client(live.clone()));
        assert!(matches!(engine.mode(), Mode::Client(_)));
        // The owner goes away (this fake one once subscribed to).
        live.sync(Some(
            json!({ "servers": null, "console": false, "stats": false }),
        ));
        gone.recv_timeout(Duration::from_secs(5)).unwrap();
        owner.join().unwrap();
        assert!(!engine.drop_client(&early));
        assert!(engine.drop_client(&live));
        assert!(matches!(engine.mode(), Mode::Starting));
    }
}

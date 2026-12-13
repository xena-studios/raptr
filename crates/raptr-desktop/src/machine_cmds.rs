//! The window's commands for machines that aren't protocol methods: how a connection is
//! doing (and reconnecting it), the hosts in ~/.ssh/config, a terminal signed in to a
//! machine, and saving a file downloaded from one.

use std::collections::HashSet;
use std::io::{Seek as _, SeekFrom, Write as _};
use std::path::PathBuf;
use std::sync::Mutex;

use base64::Engine as _;
use raptr_core::integrations::machines as remote;
use raptr_core::integrations::tools;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt as _;

use crate::engine::{Engine, RpcFailure};
use crate::remote::{ConnState, Remotes};

#[tauri::command]
pub fn machine_state(remotes: State<'_, Remotes>, machine: String) -> ConnState {
    remotes.state(&machine)
}

#[tauri::command]
pub fn machine_reconnect(remotes: State<'_, Remotes>, machine: String) -> Result<(), RpcFailure> {
    remotes.reconnect(&machine)
}

#[tauri::command]
pub fn machine_forget(remotes: State<'_, Remotes>, machine: String) {
    remotes.forget(&machine);
}

/// The concrete `Host` entries in ~/.ssh/config.
#[tauri::command]
pub async fn ssh_hosts() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(crate::ssh_config::hosts)
        .await
        .unwrap_or_default()
}

/// Opens the preferred terminal running `ssh` to the machine.
#[tauri::command]
pub async fn machine_terminal(
    engine: State<'_, Engine>,
    machine: String,
) -> Result<(), RpcFailure> {
    let fail = |e: String| RpcFailure::failed(e);
    let paths = engine.core.paths().clone();
    let preferred = engine.core.settings().preferred_terminal.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let known = remote::get(&paths, &machine)
            .map_err(|e| fail(e.to_string()))?
            .ok_or_else(|| fail(format!("no machine \"{machine}\"")))?;
        let ssh = &known.ssh;
        // The same checks as every connection: plain names only.
        remote::check(ssh).map_err(|e| fail(e.to_string()))?;
        let mut run = vec!["ssh".to_string()];
        if let Some(port) = ssh.port {
            run.extend(["-p".into(), port.to_string()]);
        }
        if let Some(user) = &ssh.user {
            run.extend(["-l".into(), user.clone()]);
        }
        if let Some(identity) = &ssh.identity {
            run.extend(["-i".into(), identity.clone()]);
        }
        run.extend(["--".into(), ssh.host.clone()]);
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        tools::open_terminal(&tools::detected(), preferred.as_deref(), &home, Some(&run))
            .map_err(|e| fail(e.to_string()))
    })
    .await
    .map_err(|e| fail(e.to_string()))?
}

/// The files picked to save downloads into: only these may be written.
#[derive(Default)]
pub struct Downloads(Mutex<HashSet<PathBuf>>);

/// Asks where to save a download; remembers the answer for `download_write`.
#[tauri::command]
pub async fn download_pick(
    app: AppHandle,
    downloads: State<'_, Downloads>,
    name: String,
) -> Result<Option<String>, RpcFailure> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(&name)
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| RpcFailure::failed(e.to_string()))?;
    downloads.0.lock().unwrap().insert(path.clone());
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Writes one piece of a download (base64) at `offset` of a file picked with
/// `download_pick`; the first piece starts the file afresh.
#[tauri::command]
pub async fn download_write(
    downloads: State<'_, Downloads>,
    path: String,
    offset: u64,
    data: String,
) -> Result<(), RpcFailure> {
    let path = PathBuf::from(path);
    if !downloads.0.lock().unwrap().contains(&path) {
        return Err(RpcFailure::failed("pick where to save it first".into()));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| RpcFailure::failed(format!("a piece of the download was garbled: {e}")))?;
    tauri::async_runtime::spawn_blocking(move || -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(offset == 0)
            .open(&path)?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(&bytes)
    })
    .await
    .map_err(|e| RpcFailure::failed(e.to_string()))?
    .map_err(|e| RpcFailure::failed(format!("couldn't save it: {e}")))
}

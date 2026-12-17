//! Raptr updating itself: Tauri's updater, from signed releases on GitHub. The stable
//! and beta channels each have a manifest on the `updater` release; the settings pick
//! which. Builds without the project's public key (anything not built by the release
//! workflow) can't update themselves and say so.
//!
//! Installing downloads first, then stops the servers (they can save, and they start
//! again on the next launch), then installs and restarts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use raptr_core::ServerState;
use raptr_core::storage::settings::UpdateChannel;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt as _};

use crate::engine::Engine;

/// The updater's public key, set by the release workflow (`RAPTR_UPDATER_PUBKEY`).
const PUBLIC_KEY: Option<&str> = option_env!("RAPTR_UPDATER_PUBKEY");

const STABLE: &str = "https://github.com/xena-studios/raptr/releases/download/updater/stable.json";
const BETA: &str = "https://github.com/xena-studios/raptr/releases/download/updater/beta.json";

/// Where to download Raptr by hand.
pub const RELEASES: &str = "https://github.com/xena-studios/raptr/releases";

#[derive(Debug, Serialize)]
pub struct AppUpdate {
    version: String,
    current: String,
    notes: Option<String>,
    date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Progress {
    Downloading { done: u64, total: Option<u64> },
    Stopping,
    Installing,
}

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let Some(key) = PUBLIC_KEY.filter(|k| !k.is_empty()) else {
        return Err(format!(
            "This build of Raptr can't update itself. New versions are at {RELEASES}."
        ));
    };
    let channel = app.state::<Engine>().core.settings().update_channel;
    let url = match channel {
        UpdateChannel::Stable => STABLE,
        UpdateChannel::Beta => BETA,
    };
    // Windows ends the process itself to run the installer (`std::process::exit`), so
    // Raptr's own way out never runs: the log is written out here.
    let handle = app.clone();
    app.updater_builder()
        .on_before_exit(move || {
            handle.cleanup_before_exit(); // what the plugin's own hook does
            raptr_core::crash::clean_exit();
            crate::flush_log();
        })
        .pubkey(key)
        .endpoints(vec![url.parse().map_err(|e| format!("{e}"))?])
        .map_err(|e| e.to_string())?
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| format!("Couldn't check for updates: {e}"))
}

/// A newer Raptr on the chosen channel, if there is one.
#[tauri::command]
pub async fn app_update_check(app: AppHandle) -> Result<Option<AppUpdate>, String> {
    Ok(find(&app).await?.map(|u| AppUpdate {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone(),
        date: u.date.map(|d| d.to_string()),
    }))
}

/// One install at a time (the sidebar and Settings both offer it).
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// How long servers get to stop and save before an update gives up.
const STOP_WAIT: Duration = Duration::from_secs(120);

/// Downloads the update the person confirmed (`version`), installs it and restarts
/// Raptr. Servers are stopped so they can save, and start again after. On Windows the
/// installer needs them stopped first; elsewhere the new version is installed first, so
/// a failed install leaves everything running.
#[tauri::command]
pub async fn app_update_install(
    app: AppHandle,
    engine: State<'_, Engine>,
    version: String,
    progress: Channel<Progress>,
) -> Result<(), String> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("An update is already being installed.".into());
    }
    let result = install(&app, &engine, &version, &progress).await;
    INSTALLING.store(false, Ordering::SeqCst);
    result
}

async fn install(
    app: &AppHandle,
    engine: &Engine,
    version: &str,
    progress: &Channel<Progress>,
) -> Result<(), String> {
    let core = &engine.core;
    if let Some(s) = core
        .servers()
        .into_iter()
        .find(|s| s.busy.is_some() || s.state == ServerState::Installing)
    {
        let what = s.busy.unwrap_or_else(|| "installing".into());
        return Err(format!(
            "Wait for {} to finish ({what}), then update.",
            s.config.name
        ));
    }
    let update = find(app)
        .await?
        .ok_or_else(|| "Raptr is up to date.".to_string())?;
    if update.version != version {
        return Err(format!(
            "Raptr {} is out now instead of {version}. Check again.",
            update.version
        ));
    }
    let mut done = 0u64;
    let bytes = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let _ = progress.send(Progress::Downloading { done, total });
            },
            || {},
        )
        .await
        .map_err(|e| format!("The download failed: {e}"))?;

    let running: Vec<String> = core
        .servers()
        .into_iter()
        .filter(|s| s.state.can_stop())
        .map(|s| s.config.id)
        .collect();
    let paths = core.paths().clone();

    if cfg!(windows) {
        let _ = progress.send(Progress::Stopping);
        stop_all(core, &running).await?;
        raptr_core::integrations::updates::remember_running(&paths, &running)
            .map_err(|e| e.to_string())?;
        let _ = progress.send(Progress::Installing);
        if let Err(e) = update.install(bytes) {
            // Nothing changed: bring the servers back.
            let _ = raptr_core::integrations::updates::take_resume(&paths);
            for id in &running {
                let _ = core.start(id);
            }
            return Err(format!("The install failed: {e}"));
        }
    } else {
        let _ = progress.send(Progress::Installing);
        update
            .install(bytes)
            .map_err(|e| format!("The install failed: {e}"))?;
        // The new version is in place; now the servers stop so they can save.
        let _ = progress.send(Progress::Stopping);
        raptr_core::integrations::updates::remember_running(&paths, &running)
            .map_err(|e| e.to_string())?;
        let core = core.clone();
        tauri::async_runtime::spawn_blocking(move || core.shutdown(STOP_WAIT))
            .await
            .map_err(|e| e.to_string())?;
    }
    crate::mark_quitting();
    app.restart();
}

/// Asks every running server to stop and waits until they have. If one won't, the ones
/// that stopped start again and the update doesn't go ahead.
async fn stop_all(core: &raptr_core::Core, ids: &[String]) -> Result<(), String> {
    for id in ids {
        let _ = core.stop(id);
    }
    let deadline = std::time::Instant::now() + STOP_WAIT;
    loop {
        let still: Vec<String> = ids
            .iter()
            .filter_map(|id| core.server(id))
            .filter(|s| s.state.can_kill())
            .map(|s| s.config.name)
            .collect();
        if still.is_empty() {
            return Ok(());
        }
        if std::time::Instant::now() > deadline {
            for id in ids {
                if core.server(id).is_some_and(|s| s.state.can_start()) {
                    let _ = core.start(id);
                }
            }
            return Err(format!(
                "{} didn't stop in time, so Raptr didn't update. Stop it and try again.",
                still.join(", ")
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

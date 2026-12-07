//! Raptr updating itself: Tauri's updater, from signed releases on GitHub. The stable
//! and beta channels each have a manifest on the `updater` release; the settings pick
//! which. Builds without the project's public key (anything not built by the release
//! workflow) can't update themselves and say so.
//!
//! Installing downloads first, then stops the servers (they can save, and they start
//! again on the next launch), then installs and restarts.

use std::time::Duration;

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
    app.updater_builder()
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

/// Downloads the update, stops the servers, installs it and restarts Raptr.
#[tauri::command]
pub async fn app_update_install(
    app: AppHandle,
    engine: State<'_, Engine>,
    progress: Channel<Progress>,
) -> Result<(), String> {
    let update = find(&app)
        .await?
        .ok_or_else(|| "Raptr is up to date.".to_string())?;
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

    let _ = progress.send(Progress::Stopping);
    let running: Vec<String> = engine
        .core
        .servers()
        .into_iter()
        .filter(|s| s.state.can_stop())
        .map(|s| s.config.id)
        .collect();
    let paths = engine.core.paths().clone();
    raptr_core::integrations::updates::remember_running(&paths, &running)
        .map_err(|e| e.to_string())?;
    let core = engine.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.shutdown(Duration::from_secs(30)))
        .await
        .map_err(|e| e.to_string())?;

    let _ = progress.send(Progress::Installing);
    update
        .install(bytes)
        .map_err(|e| format!("The install failed: {e}"))?;
    crate::mark_quitting();
    app.restart();
}

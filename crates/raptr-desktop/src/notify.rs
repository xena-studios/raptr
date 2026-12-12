//! What happens while nobody's looking: system notifications for crashes and failed
//! installs (always), database hosts' alerts, and "ready" / "installed" when Raptr isn't
//! in front; and the tray menu kept in step with the servers.

use std::collections::HashMap;

use raptr_core::protocol::{Event, State};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt as _;

use crate::engine::Engine;

/// Follows the engine's events for as long as the app runs.
pub fn watch(app: AppHandle) {
    let Some(mut events) = app.state::<Engine>().server.get().map(|s| s.events()) else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let mut last: HashMap<String, State> = HashMap::new();
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    crate::tray::refresh(&app);
                    continue;
                }
                Err(_) => return,
            };
            match event {
                Event::ServersChanged => crate::tray::refresh(&app),
                Event::State { id, state, error } => {
                    let before = last.insert(id.clone(), state);
                    crate::tray::refresh(&app);
                    tell(&app, &id, before, state, error.as_deref());
                }
                Event::DbAlert { id, text, ok, .. } => tell_db(&app, &id, &text, ok),
                _ => {}
            }
        }
    });
}

fn tell(app: &AppHandle, id: &str, before: Option<State>, state: State, error: Option<&str>) {
    let engine = app.state::<Engine>();
    if !engine.core.settings().notifications {
        return;
    }
    let name = engine
        .core
        .server(id)
        .map_or_else(|| id.to_string(), |s| s.config.name);
    let in_front = app
        .get_webview_window(crate::window::MAIN)
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false);
    let (title, body) = match state {
        State::Crashed => (
            format!("{name} crashed"),
            error
                .unwrap_or("Open Raptr to see what happened.")
                .to_string(),
        ),
        State::InstallFailed => (
            format!("{name} couldn't install"),
            error.unwrap_or("Open Raptr to see why.").to_string(),
        ),
        State::Running if !in_front => (format!("{name} is ready"), "Players can join now.".into()),
        State::Stopped if before == Some(State::Installing) && !in_front => (
            format!("{name} is installed"),
            "Start it when you're ready.".into(),
        ),
        _ => return,
    };
    let _ = app.notification().builder().title(title).body(body).show();
}

/// A database host's alert, or its recovery.
fn tell_db(app: &AppHandle, id: &str, text: &str, ok: bool) {
    let engine = app.state::<Engine>();
    if !engine.core.settings().notifications {
        return;
    }
    let name = engine
        .core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == id)
        .map_or_else(|| id.to_string(), |h| h.host.name);
    let title = if ok {
        format!("{name} (database) is fine again")
    } else {
        format!("{name} (database) needs a look")
    };
    let _ = app.notification().builder().title(title).body(text).show();
}

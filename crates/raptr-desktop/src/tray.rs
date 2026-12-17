//! The menu-bar / tray icon: open Raptr, each server with its state (click to open it),
//! and quit. It's rebuilt when servers come, go or change state.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};

use raptr_core::integrations::control::state_word;
use tauri::image::Image;
use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::engine::Engine;

const TRAY: &str = "raptr";

/// The tray icon. macOS draws a template image in the menu bar's own colour; Windows and
/// Linux taskbars can be light or dark, so they get the colour app icon, which shows on
/// both.
#[cfg(target_os = "macos")]
const ICON: &[u8] = include_bytes!("../../../assets/icons/tray/tray@2x.png");
#[cfg(not(target_os = "macos"))]
const ICON: &[u8] = include_bytes!("../../../assets/icons/app/32x32.png");

/// Whether the tray icon is up. Without it, closing the window quits (see
/// [`crate::keep_running`]): Raptr never keeps running with no way back to it.
static INSTALLED: AtomicBool = AtomicBool::new(false);

pub fn installed() -> bool {
    INSTALLED.load(Ordering::SeqCst)
}

/// Puts the tray icon up. A failure, or a panic in the platform's tray library (Linux
/// AppIndicator can panic when it's missing), leaves Raptr without a tray rather than
/// ending it.
pub fn install(app: &AppHandle) {
    let up = match std::panic::catch_unwind(AssertUnwindSafe(|| build(app))) {
        Ok(Ok(())) => true,
        Ok(Err(e)) => {
            tracing::warn!("no tray icon: {e}; closing the window quits Raptr");
            false
        }
        Err(_) => {
            tracing::warn!("no tray icon (it panicked); closing the window quits Raptr");
            false
        }
    };
    INSTALLED.store(up, Ordering::SeqCst);
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    let icon = Image::from_bytes(ICON)?;
    let tray = TrayIconBuilder::with_id(TRAY);
    #[cfg(target_os = "macos")]
    let tray = tray.icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.icon(icon);
    tray.tooltip("Raptr")
        .menu(&menu(app)?)
        .show_menu_on_left_click(true)
        .on_menu_event(on_menu)
        .build(app)?;
    Ok(())
}

/// Rebuilds the menu from the servers as they are now.
pub fn refresh(app: &AppHandle) {
    if !installed() {
        return;
    }
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY), menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let engine = app.state::<Engine>();
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(
        app,
        "open",
        "Open Raptr",
        true,
        None::<&str>,
    )?)?;
    let servers = engine.core.servers();
    if !servers.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        for server in servers {
            let state = state_word(server.state).replace('_', " ");
            let label = format!("{} — {state}", escape_mnemonic(&server.config.name));
            menu.append(&MenuItem::with_id(
                app,
                format!("server:{}", server.config.id),
                label,
                true,
                None::<&str>,
            )?)?;
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        "Quit Raptr",
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

/// A menu label shows `&` as a mnemonic marker (Windows, Linux) or drops it (macOS);
/// doubled, it's an `&` everywhere.
fn escape_mnemonic(text: &str) -> String {
    text.replace('&', "&&")
}

fn on_menu(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        "open" => crate::window::show_main(app),
        "quit" => crate::quit(app),
        id => {
            if let Some(server) = id.strip_prefix("server:") {
                crate::window::show_main(app);
                // The window opens the server named in its address.
                if let Some(window) = app.get_webview_window(crate::window::MAIN) {
                    let script = format!(
                        "window.location.hash = {}",
                        serde_json::to_string(&format!("#/servers/{server}")).unwrap_or_default()
                    );
                    let _ = window.eval(&script);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::escape_mnemonic;

    #[test]
    fn ampersands_in_names_stay() {
        assert_eq!(escape_mnemonic("Tom & Jerry's SMP"), "Tom && Jerry's SMP");
        assert_eq!(escape_mnemonic("Survival"), "Survival");
    }
}

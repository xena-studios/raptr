//! The main window. It's made when it's needed and destroyed when it closes, web view and
//! all, so a Raptr that only runs servers in the background costs the engine and the tray
//! and nothing more.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";

/// A build that isn't a plain release: it says so, and has the developer tools.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `pnpm desktop` / a debug build.
    Dev,
    /// A prerelease (`1.1.0-beta.1`, `-rc.1`): what the Beta update channel offers.
    Beta,
}

impl Flavor {
    pub fn badge(self) -> &'static str {
        match self {
            Flavor::Dev => "DEV",
            Flavor::Beta => "BETA",
        }
    }
}

pub fn flavor() -> Option<Flavor> {
    if cfg!(debug_assertions) {
        Some(Flavor::Dev)
    } else if env!("CARGO_PKG_VERSION").contains('-') {
        Some(Flavor::Beta)
    } else {
        None
    }
}

/// Opens the main window, or brings it forward if it's open.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title(match flavor() {
            Some(Flavor::Dev) => "Raptr Dev",
            Some(Flavor::Beta) => "Raptr Beta",
            None => "Raptr",
        })
        .inner_size(1180.0, 760.0)
        .min_inner_size(900.0, 600.0)
        // The Web Inspector only in development and beta builds.
        .devtools(flavor().is_some())
        .visible(true);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        // Centred in the 52px title strip the web view draws (lib/chrome.ts). AppKit's `y`
        // here is the title bar's height above the buttons' own offset, not their top:
        // 28 puts their centres at 26pt, measured on macOS 26.
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 28.0));
    match builder.build() {
        Ok(window) => {
            let _ = window.set_focus();
            // Development and beta builds wear a badge on the Dock icon.
            #[cfg(target_os = "macos")]
            if let Some(flavor) = flavor() {
                let _ = window.set_badge_label(Some(flavor.badge().into()));
            }
        }
        Err(e) => tracing::error!("couldn't open the window: {e}"),
    }
}

/// The window is gone: nothing listens to events any more, and on macOS Raptr leaves the
/// Dock and stays in the menu bar.
pub fn closed(app: &AppHandle) {
    crate::engine::drop_subscriptions(&app.state::<crate::engine::Engine>());
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

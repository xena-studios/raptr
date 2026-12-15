//! The main window. It's made when it's needed and destroyed when it closes, web view and
//! all, so a Raptr that only runs servers in the background costs the engine and the tray
//! and nothing more.

use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";

/// Where the macOS window buttons go: centred in the 52px title strip the web view draws
/// (lib/chrome.ts). `y` is the title bar's height above the buttons' own AppKit offset,
/// not their top: 28 puts their centres at 26pt, measured on macOS 26.
#[cfg(target_os = "macos")]
const WINDOW_BUTTONS: (f64, f64) = (16.0, 28.0);

/// A build that isn't a plain release: it says so, and has the developer tools.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `pnpm desktop` / a debug build.
    Dev,
    /// A prerelease (`1.1.0-beta.1`, `-rc.1`): what the Beta update channel offers.
    Beta,
}

impl Flavor {
    /// The Dock badge (macOS only).
    #[cfg(target_os = "macos")]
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

/// Opens a web address in the default browser.
pub fn open_url(url: &str) {
    let opened =
        raptr_core::integrations::tools::system_open_command(std::path::Path::new(url)).spawn();
    if let Err(e) = opened {
        tracing::warn!("couldn't open {url}: {e}");
    }
}

/// Opens the main window, or brings it forward if it's open.
pub fn show_main(app: &AppHandle) {
    open_main(app, None);
}

/// Opens the main window for a menu command, or brings it forward. Returns whether it was
/// open already. A window made for it starts with the command in its address
/// (`?menu=new`), which the screen carries out once it's ready, since an event sent now
/// would come before anything listens.
#[cfg(target_os = "macos")]
pub fn show_main_for(app: &AppHandle, command: &str) -> bool {
    open_main(app, Some(command))
}

fn open_main(app: &AppHandle, command: Option<&str>) -> bool {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return true;
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let page = match command {
        Some(command) => format!("index.html?menu={command}"),
        None => "index.html".into(),
    };
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App(page.into()))
        .title(match flavor() {
            Some(Flavor::Dev) => "Raptr Dev",
            Some(Flavor::Beta) => "Raptr Beta",
            None => "Raptr",
        })
        .inner_size(1180.0, 760.0)
        .min_inner_size(900.0, 600.0)
        // The Web Inspector only in development and beta builds.
        .devtools(flavor().is_some())
        // Links that open a new window (`target="_blank"`, `window.open`) go to the
        // browser; anything that isn't a web address is refused.
        .on_new_window(|url, _| {
            if matches!(url.scheme(), "http" | "https") {
                open_url(url.as_str());
            } else {
                tracing::warn!("refused to open {url}");
            }
            NewWindowResponse::Deny
        })
        // A `mailto:` link (an invite to send, the support address) goes to the mail app;
        // the web view can't open it itself.
        .on_navigation(|url| {
            if url.scheme() == "mailto" {
                open_url(url.as_str());
                return false;
            }
            true
        })
        // A reload (or any new page) starts over with no listeners: end the old page's
        // event subscriptions, or the engine keeps feeding them.
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Started {
                crate::engine::drop_subscriptions(&window.state::<crate::engine::Engine>());
                window
                    .state::<crate::remote::Remotes>()
                    .drop_subscriptions();
            }
        })
        .visible(true);
    // WebView2's own keys (F5 and Ctrl+R reload, Ctrl+P print, Ctrl+F find) aren't Raptr's.
    #[cfg(windows)]
    let builder = builder.browser_accelerator_keys(false);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(
            WINDOW_BUTTONS.0,
            WINDOW_BUTTONS.1,
        ));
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
    false
}

/// The window is gone: nothing listens to events any more, and on macOS Raptr leaves the
/// Dock and stays in the menu bar.
pub fn closed(app: &AppHandle) {
    crate::engine::drop_subscriptions(&app.state::<crate::engine::Engine>());
    app.state::<crate::remote::Remotes>().drop_subscriptions();
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

/// Puts the macOS window buttons back where Raptr wants them. Tauri places them only when
/// the window is made, and AppKit moves them back to its default when the window leaves
/// full screen (and on some other changes), so this runs on resizes and focus too. The
/// same steps tao takes when it places them.
#[cfg(target_os = "macos")]
pub fn place_window_buttons(window: &tauri::Window) {
    use objc2_app_kit::{NSWindow, NSWindowButton, NSWindowStyleMask};

    let window = window.clone();
    let _ = window.clone().run_on_main_thread(move || {
        let Ok(ptr) = window.ns_window() else {
            return;
        };
        // SAFETY: Tauri hands back this window's live NSWindow, and we're on the main
        // thread, where AppKit may be used.
        let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
        // Full screen hides the buttons in a bar of its own; leave that to AppKit.
        if ns_window
            .styleMask()
            .contains(NSWindowStyleMask::FullScreen)
        {
            return;
        }
        let (x, y) = WINDOW_BUTTONS;
        let buttons = [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ]
        .map(|b| ns_window.standardWindowButton(b));
        let [Some(close), Some(minimize), _] = &buttons else {
            return;
        };
        // SAFETY: plain view hierarchy reads on the main thread.
        let Some(title_bar) = (unsafe { close.superview().and_then(|v| v.superview()) }) else {
            return;
        };
        let close_frame = close.frame();
        let height = close_frame.size.height + y;
        let mut bar = title_bar.frame();
        bar.size.height = height;
        bar.origin.y = ns_window.frame().size.height - height;
        title_bar.setFrame(bar);
        let step = minimize.frame().origin.x - close_frame.origin.x;
        for (i, button) in buttons.iter().enumerate() {
            if let Some(button) = button {
                let mut origin = button.frame().origin;
                origin.x = x + i as f64 * step;
                button.setFrameOrigin(origin);
            }
        }
    });
}

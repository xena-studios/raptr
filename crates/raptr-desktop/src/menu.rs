//! The macOS menu bar: Raptr, File, Edit, View, Window and Help, and the About panel.
//!
//! Items that act on the screen (new server, settings, text size) are sent to the web view
//! as a `raptr:menu` event; the rest are handled here. Development and beta builds add a
//! Develop menu: the Web Inspector, reload, test servers and the logs.

use std::path::Path;

use raptr_core::integrations::tools::{reveal, system_open_command};
use tauri::image::Image;
use tauri::menu::{
    AboutMetadata, Menu, MenuBuilder, MenuEvent, MenuItem, PredefinedMenuItem, SubmenuBuilder,
};
use tauri::{AppHandle, Manager, Wry};

use crate::engine::Engine;

const WEBSITE: &str = "https://raptr.dev";
const SOURCE: &str = "https://github.com/xena-studios/raptr";
const ISSUES: &str = "https://github.com/xena-studios/raptr/issues";

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str, accel: Option<&str>| {
        MenuItem::with_id(app, format!("menu:{id}"), text, true, accel)
    };

    let raptr = SubmenuBuilder::new(app, "Raptr")
        .item(&PredefinedMenuItem::about(
            app,
            Some("About Raptr"),
            Some(about()),
        )?)
        .item(&item("updates", "Check for Updates…", None)?)
        .separator()
        .item(&item("settings", "Settings…", Some("CmdOrCtrl+,"))?)
        .separator()
        .item(&PredefinedMenuItem::services(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some("Hide Raptr"))?)
        .item(&PredefinedMenuItem::hide_others(app, None)?)
        .item(&PredefinedMenuItem::show_all(app, None)?)
        .separator()
        .item(&item("quit", "Quit Raptr", Some("CmdOrCtrl+Q"))?)
        .build()?;

    let file = SubmenuBuilder::new(app, "File")
        .item(&item("new", "New Server", Some("CmdOrCtrl+N"))?)
        .separator()
        .item(&item("data", "Show Data Folder in Finder", None)?)
        .separator()
        .item(&PredefinedMenuItem::close_window(app, None)?)
        .build()?;

    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    let view = SubmenuBuilder::new(app, "View")
        .item(&item("sidebar", "Toggle Sidebar", Some("CmdOrCtrl+B"))?)
        .separator()
        .item(&item("back", "Back", Some("CmdOrCtrl+["))?)
        .item(&item("forward", "Forward", Some("CmdOrCtrl+]"))?)
        .separator()
        .item(&item("text-bigger", "Bigger Text", Some("CmdOrCtrl+="))?)
        .item(&item("text-smaller", "Smaller Text", Some("CmdOrCtrl+-"))?)
        .item(&item("text-reset", "Actual Size", Some("CmdOrCtrl+0"))?)
        .separator()
        .item(&PredefinedMenuItem::fullscreen(
            app,
            Some("Enter Full Screen"),
        )?)
        .build()?;

    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .item(&PredefinedMenuItem::bring_all_to_front(app, None)?)
        .build()?;

    let help = SubmenuBuilder::new(app, "Help")
        .item(&item("website", "Raptr Website", None)?)
        .item(&item("issues", "Report a Problem…", None)?)
        .item(&item("source", "Source Code", None)?)
        .build()?;

    let builder = MenuBuilder::new(app).items(&[&raptr, &file, &edit, &view]);
    let builder = if crate::window::flavor().is_some() {
        builder.item(
            &SubmenuBuilder::new(app, "Develop")
                .item(&item(
                    "dev-inspector",
                    "Show Web Inspector",
                    Some("Alt+CmdOrCtrl+I"),
                )?)
                .item(&item("dev-reload", "Reload Page", Some("CmdOrCtrl+R"))?)
                .separator()
                .item(&item("dev-fake", "Use Test Servers", None)?)
                .item(&item("dev-real", "Use Real Servers", None)?)
                .separator()
                .item(&item("dev-logs", "Show Logs Folder in Finder", None)?)
                .item(&item("data", "Show Data Folder in Finder", None)?)
                .build()?,
        )
    } else {
        builder
    };
    let menu = builder.items(&[&window, &help]).build()?;
    // macOS adds the window list to Window and a search field to Help.
    window.set_as_windows_menu_for_nsapp()?;
    help.set_as_help_menu_for_nsapp()?;
    Ok(menu)
}

/// The About panel: the icon, name, version with the build's commit, and copyright.
fn about() -> AboutMetadata<'static> {
    AboutMetadata {
        name: Some("Raptr".into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        // Shown in brackets after the version; without it macOS repeats the version.
        short_version: option_env!("RAPTR_COMMIT").map(Into::into),
        copyright: Some("© 2026 Xena Studios · AGPL-3.0".into()),
        icon: Image::from_bytes(include_bytes!("../../../assets/icons/app/256x256.png")).ok(),
        ..Default::default()
    }
}

pub fn on_event(app: &AppHandle, event: &MenuEvent) {
    let Some(id) = event.id().as_ref().strip_prefix("menu:") else {
        return;
    };
    match id {
        "quit" => crate::quit(app),
        "data" => {
            let root = app.state::<Engine>().core.paths().root().to_path_buf();
            if let Err(e) = reveal(&root) {
                tracing::warn!("couldn't show the data folder: {e}");
            }
        }
        "dev-logs" if crate::window::flavor().is_some() => {
            let logs = app.state::<Engine>().core.paths().logs();
            let _ = std::fs::create_dir_all(&logs);
            if let Err(e) = system_open_command(&logs).spawn() {
                tracing::warn!("couldn't show the logs folder: {e}");
            }
        }
        "dev-inspector" | "dev-reload" | "dev-fake" | "dev-real"
            if crate::window::flavor().is_some() =>
        {
            crate::window::show_main(app);
            if let Some(window) = app.get_webview_window(crate::window::MAIN) {
                let _ = match id {
                    "dev-inspector" if window.is_devtools_open() => {
                        window.close_devtools();
                        Ok(())
                    }
                    "dev-inspector" => {
                        window.open_devtools();
                        Ok(())
                    }
                    "dev-reload" => window.eval("location.reload()"),
                    // `?fake` swaps the engine for the made-up test servers (lib/raptr.ts).
                    "dev-fake" => window.eval("location.search = '?fake'"),
                    _ => window.eval("location.search = ''"),
                };
            }
        }
        "website" => open_url(WEBSITE),
        "issues" => open_url(ISSUES),
        "source" => open_url(SOURCE),
        // updates, settings, new, text-*, sidebar, back, forward: the screen handles them.
        other => {
            crate::window::show_main(app);
            if let Some(window) = app.get_webview_window(crate::window::MAIN) {
                let detail = serde_json::to_string(other).unwrap_or_default();
                let _ = window.eval(format!(
                    "window.dispatchEvent(new CustomEvent('raptr:menu', {{ detail: {detail} }}))"
                ));
            }
        }
    }
}

fn open_url(url: &str) {
    if let Err(e) = system_open_command(Path::new(url)).spawn() {
        tracing::warn!("couldn't open {url}: {e}");
    }
}

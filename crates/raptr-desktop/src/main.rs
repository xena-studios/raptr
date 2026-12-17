//! Raptr's desktop app: the Tauri shell around the engine.
//!
//! The engine runs in this process and owns the data folder (it serves the control socket
//! for `raptr` and AI tools, too). The React app in the window reaches it only through
//! the protocol: the `rpc` and `subscribe` commands in [`engine`]. The window is made on
//! demand and destroyed on close; the tray keeps Raptr (and its servers) running.

// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cloud;
mod engine;
mod machine_cmds;
#[cfg(target_os = "macos")]
mod menu;
mod notify;
mod remote;
mod ssh_config;
mod tray;
mod updater;
mod window;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use raptr_core::Core;
use raptr_core::integrations::control::{Client, Hook, Server, StartError};
use raptr_core::storage::paths::Paths;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt as _, MessageDialogButtons, MessageDialogKind};

use crate::engine::Engine;

/// Set once quitting has been decided, so the exit isn't stopped again.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// Set once the servers have been stopped for quitting.
static SHUT_DOWN: AtomicBool = AtomicBool::new(false);
/// The log file's writer thread. `app.run` never returns, so it's flushed by hand on
/// the way out ([`flush_log`]).
static LOG: std::sync::Mutex<Option<tracing_appender::non_blocking::WorkerGuard>> =
    std::sync::Mutex::new(None);

fn main() {
    let paths = match Paths::default_location() {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("Raptr can't find its data folder: {e}");
            std::process::exit(1);
        }
    };
    // Before anything writes in it (the log included): made, or closed, to this user only.
    let ensured = paths.ensure_root();
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) =
        ensured.is_ok().then(|| logging(&paths)).flatten();
    let context = tauri::generate_context!();
    if let Err(e) = ensured {
        fatal(context, format!("Raptr can't make its data folder: {e}"));
    }
    raptr_core::crash::install_hook(&paths, "app");
    let background = std::env::args().any(|a| a == "--background");

    // Another Raptr owns this data folder: bring its window forward instead.
    if let Ok(mut client) = Client::connect(&paths)
        && client.hello["window"] == true
    {
        if !background {
            let _ = client.call("show_window", serde_json::json!({}));
        }
        return;
    }
    // An engine another app started for itself (Amber's `raptr serve --guest amber`):
    // its servers stop and save, and this app owns them from here, starting them again
    // once its engine is up (decision 0012). An engine the person runs themselves stays,
    // and the dialog below explains it.
    match Client::take_over_from_guest(&paths) {
        Ok(Some(resume)) => tracing::info!(
            "took the data folder over from a guest engine ({} server(s) to start again)",
            resume.len()
        ),
        Ok(None) => {}
        Err(e) => tracing::warn!("couldn't take over from the guest engine: {e}"),
    }

    let cloud = std::sync::Arc::new(cloud::Cloud::new(paths.clone()));
    let remotes = remote::Remotes::new(paths.clone(), cloud.clone());
    // A folder from a newer Raptr, a storage drive that isn't connected, a folder that
    // can't be updated: said in a dialog, not only on a console nobody sees.
    let core = match Core::new(paths) {
        Ok(core) => core,
        Err(e) => {
            tracing::error!("Raptr couldn't start: {e}");
            fatal(context, e.to_string());
        }
    };

    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(menu::build)
        .on_menu_event(|app, event| menu::on_event(app, &event));
    let app = builder
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--background") {
                window::show_main(app);
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Engine::new(core))
        .manage(remotes)
        .manage(cloud)
        .manage(machine_cmds::Downloads::default())
        .invoke_handler(tauri::generate_handler![
            engine::rpc,
            engine::subscribe,
            engine::unsubscribe,
            engine::log_error,
            machine_cmds::machine_state,
            machine_cmds::machine_reconnect,
            machine_cmds::machine_forget,
            machine_cmds::ssh_hosts,
            machine_cmds::machine_terminal,
            machine_cmds::download_pick,
            machine_cmds::download_write,
            cloud::cloud_request,
            cloud::cloud_upload,
            cloud::cloud_url,
            cloud::cloud_set_url,
            cloud::cloud_sign_in_start,
            cloud::cloud_sign_in_cancel,
            cloud::cloud_sign_out,
            updater::app_update_check,
            updater::app_update_install,
            app_quit,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            handle.state::<remote::Remotes>().set_app(handle.clone());
            handle
                .state::<std::sync::Arc<cloud::Cloud>>()
                .set_app(handle.clone());
            start_engine(&handle);
            tray::install(&handle);
            notify::watch(handle.clone());
            // Keep the login item pointing at this copy of the app (it may have moved, or
            // been registered by an older version). Not from development builds.
            if !cfg!(debug_assertions) && handle.state::<Engine>().core.settings().open_at_login {
                let app = handle.clone();
                std::thread::spawn(move || {
                    // Unless it was turned off in the meantime.
                    if !app.state::<Engine>().core.settings().open_at_login {
                        return;
                    }
                    if let Err(e) = raptr_core::storage::settings::set_open_at_login(true) {
                        tracing::warn!("{e}");
                    }
                });
            }
            if background {
                #[cfg(target_os = "macos")]
                let _ = handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
            } else {
                window::show_main(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // AppKit puts the window buttons back to its default on leaving full screen.
            #[cfg(target_os = "macos")]
            WindowEvent::Resized(_) | WindowEvent::Focused(true)
                if window.label() == window::MAIN =>
            {
                window::place_window_buttons(window);
            }
            // Without the tray option, closing the window is quitting.
            WindowEvent::CloseRequested { api, .. } if !keep_running(window.app_handle()) => {
                api.prevent_close();
                quit(window.app_handle());
            }
            WindowEvent::Destroyed if window.label() == window::MAIN => {
                window::closed(window.app_handle());
            }
            _ => {}
        })
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            tracing::error!("Raptr couldn't open: {e}");
            flush_log();
            std::process::exit(1);
        }
    };
    app.run(|app, event| match event {
        // The last window closed, or Cmd-Q: Raptr stays in the tray unless quitting was
        // decided (which asks first when servers run).
        RunEvent::ExitRequested { api, code, .. } if !QUITTING.load(Ordering::SeqCst) => {
            api.prevent_exit();
            if code.is_some() {
                quit(app);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show_main(app),
        // macOS ends the app without asking at shutdown, logout, or Quit from the Dock's
        // menu: stop the servers so they save before the process goes.
        RunEvent::Exit => {
            if !QUITTING.swap(true, Ordering::SeqCst) {
                let core = &app.state::<Engine>().core;
                let running = core.running_count();
                if running > 0 {
                    tracing::info!("Raptr is being ended: stopping {running} server(s) first");
                    core.shutdown(Duration::from_secs(20));
                }
            } else {
                // A quit was already stopping the servers when macOS ended the app (Dock
                // Quit, logout): let it finish rather than leave them running.
                let until = std::time::Instant::now() + Duration::from_secs(35);
                while !SHUT_DOWN.load(Ordering::SeqCst) && std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            raptr_core::crash::clean_exit();
            flush_log();
            finish_uninstall(app.state::<Engine>().core.paths());
        }
        _ => {}
    });
}

/// Quits the app as its menu does (asking first while servers run). The window's way
/// out after "Remove Raptr from this computer…".
#[tauri::command]
fn app_quit(app: AppHandle) {
    quit(&app);
}

/// After "Remove Raptr from this computer…", once everything has stopped: the data
/// folder (when it was to go) and the web view's data, which this process had open.
/// Windows won't delete files a process still has open, so there `raptr uninstall
/// --finish` does it after this process has gone.
fn finish_uninstall(paths: &Paths) {
    use raptr_core::integrations::uninstall;
    #[cfg(windows)]
    if let Some(delete_data) = uninstall::pending() {
        let raptr = raptr_core::integrations::ai_tools::raptr_binary();
        if raptr.is_absolute() && raptr.is_file() {
            let mut command = std::process::Command::new(raptr);
            command.args(["uninstall", "--finish"]);
            if delete_data {
                command.arg("--purge");
            }
            command.env(raptr_core::storage::paths::HOME_VAR, paths.root());
            {
                use std::os::windows::process::CommandExt as _;
                const DETACHED_PROCESS: u32 = 0x0000_0008;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                command.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
            }
            if command.spawn().is_ok() {
                uninstall::forget_pending();
                return;
            }
        }
    }
    let _ = paths;
    uninstall::finish_pending();
}

/// What to say when `raptr serve` (often the service install.sh sets up) already owns the
/// data folder: exactly how to stop it.
#[cfg(target_os = "macos")]
const ALREADY_RUNNING: &str = "Raptr's engine is already running without a window (`raptr serve`, \
     usually the service the install script set up), and it owns your servers.\n\n\
     To stop it, run this in Terminal, then open Raptr again:\n\
     launchctl bootout gui/$(id -u)/dev.raptr.serve\n\n\
     To keep it from starting when you log in: \
     rm ~/Library/LaunchAgents/dev.raptr.serve.plist";
#[cfg(target_os = "linux")]
const ALREADY_RUNNING: &str = "Raptr's engine is already running without a window (`raptr serve`, \
     usually the service the install script set up), and it owns your servers.\n\n\
     To stop it, run this in a terminal, then open Raptr again:\n\
     systemctl --user stop raptr\n\n\
     To keep it from starting with your computer: systemctl --user disable raptr";
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const ALREADY_RUNNING: &str = "Raptr's engine is already running without a window (`raptr serve`), \
     and it owns your servers. Stop it (Ctrl-C in its window), then open Raptr again.";

/// Writes out what's waiting for the log file. Call it last before the process ends:
/// lines logged after it are dropped.
pub fn flush_log() {
    // Dropping the guard flushes the file and waits (briefly) for that.
    drop(LOG.lock().unwrap_or_else(|e| e.into_inner()).take());
}

/// Shows why Raptr can't open, then quits.
fn fatal(context: tauri::Context, message: String) -> ! {
    eprintln!("Raptr can't open: {message}");
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            app.dialog()
                .message(message)
                .title("Raptr can't open")
                .kind(MessageDialogKind::Error)
                .show(move |_| handle.exit(1));
            Ok(())
        })
        .run(context);
    if let Err(e) = result {
        eprintln!("{e}");
    }
    flush_log();
    std::process::exit(1)
}

/// Wins the data folder's control endpoint, which makes this process the owner of its
/// servers. When `raptr serve` already owns it, explain and leave.
fn start_engine(app: &AppHandle) {
    let engine = app.state::<Engine>();
    let show_app = app.clone();
    let on_show: Hook = std::sync::Arc::new(move || {
        let app = show_app.clone();
        let _ = show_app.run_on_main_thread(move || window::show_main(&app));
    });
    match Server::start(&engine.core, Some(on_show)) {
        Ok(server) => {
            let _ = engine.server.set(server);
            engine.core.start_autostart_servers();
        }
        Err(StartError::AlreadyRunning) => {
            let app = app.clone();
            app.dialog()
                .message(ALREADY_RUNNING)
                .title("Raptr is already running")
                .kind(MessageDialogKind::Warning)
                .show(move |_| {
                    mark_quitting();
                    app.exit(1);
                });
        }
        Err(e) => {
            tracing::error!("{e}");
            let app = app.clone();
            app.dialog()
                .message(format!("Raptr couldn't start its engine: {e}"))
                .kind(MessageDialogKind::Error)
                .show(move |_| {
                    mark_quitting();
                    app.exit(1);
                });
        }
    }
}

/// Closing the window leaves Raptr in the tray (Settings → "Running in the background"),
/// but only when there is a tray: without one, closing quits (docs/PLATFORMS.md).
fn keep_running(app: &AppHandle) -> bool {
    keeps_running(
        app.state::<Engine>()
            .core
            .settings()
            .keep_running_in_menu_bar,
        tray::installed(),
    )
}

fn keeps_running(setting: bool, tray: bool) -> bool {
    setting && tray
}

/// Quitting has been decided elsewhere, with no servers left to stop (an update
/// stopped them before restarting the app; the engine never started). Exit doesn't
/// wait for a shutdown then.
pub fn mark_quitting() {
    SHUT_DOWN.store(true, Ordering::SeqCst);
    QUITTING.store(true, Ordering::SeqCst);
}

/// Quits, asking first when servers run (they're stopped so they can save) or are in
/// the middle of a job such as a restore.
pub fn quit(app: &AppHandle) {
    let core = &app.state::<Engine>().core;
    let running = core.running_count();
    let busy: Vec<String> = core
        .servers()
        .into_iter()
        .filter_map(|s| Some(format!("{} ({})", s.config.name, s.busy?)))
        .collect();
    if running == 0 && busy.is_empty() {
        finish(app);
        return;
    }
    let app = app.clone();
    let mut message = match running {
        0 => String::new(),
        1 => "1 server is running. Quitting stops it first, so it can save.".to_string(),
        n => format!("{n} servers are running. Quitting stops them first, so they can save."),
    };
    if !busy.is_empty() {
        if !message.is_empty() {
            message.push_str("\n\n");
        }
        message.push_str(&format!(
            "Still busy: {}. Quitting waits up to 30 seconds for that, then stops it, \
             which can leave it half done.",
            busy.join(", ")
        ));
    }
    app.dialog()
        .message(message)
        .title("Quit Raptr?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            if busy.is_empty() {
                "Stop and quit"
            } else {
                "Quit anyway"
            }
            .into(),
            "Cancel".into(),
        ))
        .show(move |stop| {
            if stop {
                finish(&app);
            }
        });
}

fn finish(app: &AppHandle) {
    QUITTING.store(true, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        app.state::<Engine>().core.shutdown(Duration::from_secs(30));
        SHUT_DOWN.store(true, Ordering::SeqCst);
        app.exit(0);
    });
}

/// The app's log: a file a day in the data folder's `logs/` (seven kept), and stderr in
/// development.
fn logging(paths: &Paths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("raptr")
        .filename_suffix("log")
        .max_log_files(7)
        .build(paths.root().join("logs"))
        .ok();
    let (file, guard) = match appender {
        Some(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (
                Some(
                    tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .with_writer(writer),
                ),
                Some(guard),
            )
        }
        None => (None, None),
    };
    let stderr = cfg!(debug_assertions).then(tracing_subscriber::fmt::layer);
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file)
        .with(stderr)
        .try_init();
    guard
}

#[cfg(test)]
mod tests {
    use super::{ALREADY_RUNNING, keeps_running};

    #[test]
    fn closing_quits_without_a_tray() {
        assert!(keeps_running(true, true));
        assert!(!keeps_running(true, false));
        assert!(!keeps_running(false, true));
    }

    #[test]
    fn already_running_says_how_to_stop_the_service() {
        #[cfg(target_os = "macos")]
        assert!(ALREADY_RUNNING.contains("launchctl bootout gui/$(id -u)/dev.raptr.serve"));
        #[cfg(target_os = "linux")]
        assert!(ALREADY_RUNNING.contains("systemctl --user stop raptr"));
        assert!(ALREADY_RUNNING.contains("open Raptr again"));
    }
}

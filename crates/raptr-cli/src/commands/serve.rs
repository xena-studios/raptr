//! `serve`: the engine without a window. It owns this data folder's servers the way the
//! desktop app does (control socket, schedules, playit.gg sharing, servers set to start
//! with Raptr), until Ctrl-C or SIGTERM, then stops them so they save.

use std::time::Duration;

use anyhow::{Result, bail};
use raptr_core::integrations::control::{self, Client, StartError};
use raptr_core::storage::paths::Paths;
use raptr_core::{Core, Event};

/// How long servers get to save and exit when `serve` stops.
const SHUTDOWN: Duration = Duration::from_secs(30);

pub(crate) fn serve(paths: Paths) -> Result<()> {
    if Client::connect(&paths).is_ok() {
        bail!(already_running(&paths));
    }
    raptr_core::crash::install_hook(&paths, "serve");
    if let Some(report) = raptr_core::crash::pending(&paths) {
        eprintln!(
            "Raptr closed unexpectedly last time. The report is in {} (nothing was sent).",
            report.display()
        );
        raptr_core::crash::dismiss(&paths);
    }
    let core = Core::new(paths)?;
    let control = match control::Server::start(&core, None) {
        Ok(server) => server,
        Err(StartError::AlreadyRunning) => bail!(already_running(core.paths())),
        Err(e) => return Err(e.into()),
    };
    core.start_autostart_servers();
    eprintln!(
        "Raptr is serving {} ({} server(s)). Ctrl-C stops it and its servers.",
        core.paths().root().display(),
        core.servers().len()
    );
    let events = core.events();
    let checker = core.clone();
    core.block_on(async move {
        tokio::select! {
            _ = shutdown_signal() => {}
            _ = log_events(events) => {}
            _ = daily_update_check(checker) => {}
        }
    });
    eprintln!("Stopping…");
    drop(control);
    core.shutdown(SHUTDOWN);
    raptr_core::crash::clean_exit();
    Ok(())
}

/// Its own process group (Unix) or no console (Windows), so whoever started it closing
/// (an AI tool, an SSH session) doesn't close it too.
pub(crate) fn detach(command: &mut std::process::Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        std::os::windows::process::CommandExt::creation_flags(
            command,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }
}

fn already_running(paths: &Paths) -> String {
    format!(
        "Raptr is already running for {} (the app, or another `raptr serve`). \
         Use `raptr status`, `start`, `stop` and `console` to drive it.",
        paths.root().display()
    )
}

/// Once a day, logs when a newer Raptr is out (unless updates checks are off in
/// Settings). Never ends.
async fn daily_update_check(core: Core) {
    use raptr_core::integrations::release;
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        if core.settings().check_for_updates
            && let Ok(http) = release::http()
            && let Ok(latest) = release::latest(&http).await
            && raptr_core::protocol::is_newer(&latest.version, env!("CARGO_PKG_VERSION"))
        {
            eprintln!(
                "Raptr {} is out (this is {}). Update with `raptr update`.",
                latest.version,
                env!("CARGO_PKG_VERSION")
            );
        }
        tokio::time::sleep(Duration::from_secs(24 * 60 * 60)).await;
    }
}

/// Nobody else reads the engine's events here: log state changes, drop the rest.
async fn log_events(events: async_channel::Receiver<Event>) {
    while let Ok(event) = events.recv().await {
        if let Event::StateChanged { id, state, error } = event {
            match error {
                Some(error) => eprintln!("{id}: {} ({error})", state.label()),
                None => eprintln!("{id}: {}", state.label()),
            }
        }
    }
    // The engine is gone; wait for the signal anyway.
    std::future::pending::<()>().await;
}

/// Ctrl-C, or SIGTERM on Unix (service managers, `kill`).
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let Ok(mut term) = signal(SignalKind::terminate()) else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

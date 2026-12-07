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
    core.block_on(async move {
        tokio::select! {
            _ = shutdown_signal() => {}
            _ = log_events(events) => {}
        }
    });
    eprintln!("Stopping…");
    drop(control);
    core.shutdown(SHUTDOWN);
    raptr_core::crash::clean_exit();
    Ok(())
}

fn already_running(paths: &Paths) -> String {
    format!(
        "Raptr is already running for {} (the app, or another `raptr serve`). \
         Use `raptr status`, `start`, `stop` and `console` to drive it.",
        paths.root().display()
    )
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

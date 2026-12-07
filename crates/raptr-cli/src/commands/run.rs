//! `run`: start a server in this terminal and type into its console.

use std::io::BufRead;
use std::time::Duration;

use anyhow::{Context, Result};
use raptr_core::integrations::control;
use raptr_core::{Core, Event, LineSource, ServerState};

pub(crate) fn run(core: &Core, id: &str) -> Result<()> {
    core.server(id)
        .with_context(|| format!("no server called {id}; see `list`"))?;
    // While it runs, this process owns the servers, so it serves the control socket
    // (`raptr mcp` and `status`/`send`/`console` work against it).
    let _control = control::Server::start(core, None)
        .map_err(|e| eprintln!("{e}; other tools can't reach this server"))
        .ok();
    core.start(id)?;

    // Forward typed lines to the server. EOF (Ctrl-D) stops it.
    let input = core.clone();
    let input_id = id.to_string();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Err(e) = input.send_command(&input_id, &line) {
                eprintln!("{e}");
            }
        }
        let _ = input.stop(&input_id);
    });

    let events = core.events();
    let stopper = core.clone();
    let stop_id = id.to_string();
    core.block_on(async move {
        tokio::spawn(async move {
            while tokio::signal::ctrl_c().await.is_ok() {
                let _ = stopper.stop(&stop_id);
            }
        });
        while let Ok(event) = events.recv().await {
            match event {
                Event::Console { line, .. } => match line.source {
                    LineSource::Raptr => println!("\x1b[2m[raptr]\x1b[0m {}", line.text),
                    _ => println!("{}", line.text),
                },
                Event::StateChanged { state, error, .. } => {
                    if matches!(state, ServerState::Offline | ServerState::Crashed) {
                        if let Some(error) = error {
                            eprintln!("{error}");
                        }
                        return;
                    }
                }
                _ => {}
            }
        }
    });
    core.shutdown(Duration::from_secs(1));
    Ok(())
}

pub(crate) fn print_console(core: &Core) {
    let events = core.events();
    while let Ok(event) = events.try_recv() {
        if let Event::Console { line, .. } = event {
            println!("{}", line.text);
        }
    }
}

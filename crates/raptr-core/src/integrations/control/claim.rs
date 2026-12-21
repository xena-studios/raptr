//! Becoming the data folder's owner, or a client of whoever is (the desktop app's start).
//!
//! The app takes the folder over from a guest engine (decision 0012), but the guest's app
//! may start a guest again in the moment between the old one letting go and the app
//! owning the folder (Marble did, in packaged QA). Rather than stop there, [`claim`] asks
//! the new guest to hand over too, and after [`HANDOFFS`] of those, or when the owner
//! isn't a guest, settles for being a client of whoever owns the folder.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::Core;
use crate::storage::paths::Paths;

use super::{Client, ControlError, Hook, Server, StartError};

/// How many times a guest is asked to hand over before the app settles for being its
/// client: one for the guest that was there, one for a guest its app started again.
pub const HANDOFFS: u32 = 2;
/// How long the folder may be held by an engine that doesn't answer (one starting or
/// going away) before giving up.
const SILENT_OWNER: Duration = Duration::from_secs(15);

/// What became of claiming the data folder.
pub enum Claim {
    /// This process owns it, and serves its control endpoint.
    Owner(Server),
    /// Another engine owns it and stays: this process is its client. Its `hello`.
    Client(Value),
}

impl std::fmt::Debug for Claim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Claim::Owner(_) => f.write_str("Owner"),
            Claim::Client(hello) => write!(f, "Client({hello})"),
        }
    }
}

/// Owns the data folder when it can: takes it over from a guest engine (more than once
/// when its app starts another), and otherwise says who owns it. Fails with
/// [`StartError::AlreadyRunning`] only when an engine holds the folder but never answers.
pub fn claim(core: &Core, on_show: Option<Hook>) -> Result<Claim, StartError> {
    claim_with(core, on_show, Client::take_over_from_guest)
}

/// [`claim`], taking over from a guest with `take_over` (tests use it to start another
/// guest right after one lets go, as Marble did).
#[doc(hidden)]
pub fn claim_with(
    core: &Core,
    on_show: Option<Hook>,
    mut take_over: impl FnMut(&Paths) -> Result<Option<Vec<String>>, ControlError>,
) -> Result<Claim, StartError> {
    let mut handoffs = 0;
    let mut silent_since: Option<Instant> = None;
    loop {
        match Server::start(core, on_show.clone()) {
            Ok(server) => return Ok(Claim::Owner(server)),
            Err(StartError::AlreadyRunning) => {}
            Err(e) => return Err(e),
        }
        match Client::connect(core.paths()) {
            Ok(owner) if owner.hello["guest"].is_string() && handoffs < HANDOFFS => {
                drop(owner);
                handoffs += 1;
                silent_since = None;
                match take_over(core.paths()) {
                    Ok(Some(resume)) => tracing::info!(
                        "took the data folder over from a guest engine ({} server(s) to start \
                         again)",
                        resume.len()
                    ),
                    Ok(None) => {}
                    Err(e) => tracing::warn!("couldn't take over from the guest engine: {e}"),
                }
            }
            Ok(owner) => return Ok(Claim::Client(owner.hello)),
            // Held, but nobody answers: an owner on its way in or out.
            Err(_) => {
                let since = *silent_since.get_or_insert_with(Instant::now);
                if since.elapsed() > SILENT_OWNER {
                    return Err(StartError::AlreadyRunning);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

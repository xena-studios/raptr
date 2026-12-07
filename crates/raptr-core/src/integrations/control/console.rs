//! Console capture: the last lines of each server's console, numbered so a client
//! can ask for what's new (`console_tail`).

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::storage::paths::Paths;
use crate::{Event, LineSource, ServerState};

use super::methods::state_word;
use super::{CONSOLE_KEEP, MAX_CONSOLE_LINE};
use crate::protocol::{ConsoleLine, ConsoleLines};

/// Recent console lines per server, numbered so a client can ask for what's new.
#[derive(Default)]
pub(super) struct Consoles {
    pub(super) servers: Mutex<HashMap<String, Ring>>,
}

#[derive(Default)]
pub(super) struct Ring {
    /// The number the next line gets; lines start at 1.
    next: u64,
    pub(super) lines: VecDeque<(u64, &'static str, String)>,
}

impl Consoles {
    pub(super) fn push(&self, id: &str, source: &'static str, mut text: String) {
        if text.len() > MAX_CONSOLE_LINE {
            let mut cut = MAX_CONSOLE_LINE;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push('…');
        }
        let mut servers = self.servers.lock().unwrap();
        let ring = servers.entry(id.to_string()).or_default();
        ring.next = ring.next.max(1);
        ring.lines.push_back((ring.next, source, text));
        ring.next += 1;
        while ring.lines.len() > CONSOLE_KEEP {
            ring.lines.pop_front();
        }
    }

    /// The number of the newest line (0 when there are none).
    pub(super) fn cursor(&self, id: &str) -> u64 {
        let servers = self.servers.lock().unwrap();
        servers.get(id).map_or(0, |r| r.next.saturating_sub(1))
    }

    pub(super) fn tail(
        &self,
        paths: &Paths,
        id: &str,
        limit: usize,
        since: Option<u64>,
    ) -> ConsoleLines {
        let servers = self.servers.lock().unwrap();
        let empty = Ring::default();
        let ring = servers.get(id).unwrap_or(&empty);
        let cursor = ring.next.saturating_sub(1);
        let line = |(seq, source, text): &(u64, &'static str, String)| ConsoleLine {
            seq: *seq,
            source: (*source).to_string(),
            text: text.clone(),
        };
        match since {
            Some(since) => {
                let newer: Vec<&(u64, &'static str, String)> =
                    ring.lines.iter().filter(|l| l.0 > since).collect();
                let missed = ring
                    .lines
                    .front()
                    .map_or(0, |first| first.0.saturating_sub(since + 1));
                let more = newer.len() > limit;
                let page: Vec<ConsoleLine> = newer.into_iter().take(limit).map(line).collect();
                let next = page.last().map_or(since.min(cursor), |l| l.seq);
                ConsoleLines {
                    lines: page,
                    cursor: next,
                    more,
                    missed: Some(missed),
                    from: None,
                }
            }
            None => {
                if ring.lines.is_empty() {
                    // Nothing seen since Raptr opened: show the game's own log.
                    let log = log_tail(&paths.server(id), limit);
                    if !log.is_empty() {
                        return ConsoleLines {
                            lines: log
                                .into_iter()
                                .map(|text| ConsoleLine {
                                    seq: 0,
                                    source: "log".into(),
                                    text,
                                })
                                .collect(),
                            cursor,
                            more: false,
                            missed: None,
                            from: Some("logs/latest.log".into()),
                        };
                    }
                }
                let skip = ring.lines.len().saturating_sub(limit);
                ConsoleLines {
                    lines: ring.lines.iter().skip(skip).map(line).collect(),
                    cursor,
                    more: false,
                    missed: None,
                    from: None,
                }
            }
        }
    }
}

fn log_tail(folder: &Path, limit: usize) -> Vec<String> {
    let Ok(text) = std::fs::read(folder.join("logs").join("latest.log")) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(limit)..]
        .iter()
        .map(|l| l.to_string())
        .collect()
}

/// Feeds the core's events into [`Consoles`]: every console line (the server's and
/// Raptr's own) and every state change.
pub(super) fn console_tap(consoles: &Arc<Consoles>) -> crate::server::EventTap {
    let consoles = Arc::downgrade(consoles);
    Arc::new(move |event: &Event| {
        let Some(consoles) = consoles.upgrade() else {
            return;
        };
        match event {
            Event::Console { id, line } => {
                let source = match line.source {
                    LineSource::Raptr => "raptr",
                    _ => "server",
                };
                consoles.push(id, source, line.text.clone());
            }
            Event::ServerDeleted { id } => {
                consoles.servers.lock().unwrap().remove(id);
            }
            Event::StateChanged { id, state, error } => {
                let mut text = format!("[raptr] state: {}", state_word(*state));
                if matches!(state, ServerState::Crashed | ServerState::InstallFailed)
                    && let Some(error) = error
                {
                    text.push_str(&format!(" ({error})"));
                }
                consoles.push(id, "raptr", text);
            }
            _ => {}
        }
    })
}

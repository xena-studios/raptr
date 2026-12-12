//! Stopping a server after N minutes with nobody on, from the player counts the stats
//! loop reads every 10 seconds (Minecraft's pings, Steam's A2S query, console lines).

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::catalog::recipe::Recipe;
use crate::{Error, Result, ServerState};

use super::{Core, Inner, lock};

/// The choices the app offers, in minutes.
pub const STOP_WHEN_EMPTY_CHOICES: [u32; 5] = [5, 10, 15, 30, 60];

/// Whether Raptr can count a server's players: Minecraft Java and Bedrock servers,
/// Steam games that answer Valve's query, and games counted from their console.
pub(crate) fn reports_players(recipe: &Recipe) -> bool {
    recipe.game.starts_with("Minecraft: Java")
        || crate::minecraft::players::Edition::of(recipe)
            == Some(crate::minecraft::players::Edition::Bedrock)
        || recipe.console_players.is_some()
        || recipe
            .egg
            .as_ref()
            .is_some_and(|e| e.source_query.is_some())
}

/// One player-count sample: when the server became empty (kept, started or cleared)
/// and whether it's been empty for `limit`. An unknown count (the query failed)
/// changes nothing and never stops the server.
pub(crate) fn empty_step(
    since: Option<Instant>,
    online: Option<u32>,
    now: Instant,
    limit: Duration,
) -> (Option<Instant>, bool) {
    match online {
        Some(0) => {
            let since = since.unwrap_or(now);
            (Some(since), now.saturating_duration_since(since) >= limit)
        }
        Some(_) => (None, false),
        None => (since, false),
    }
}

impl Core {
    /// Whether Raptr can count this server's players, so "stop when empty" can work.
    pub fn reports_players(&self, id: &str) -> bool {
        self.inner
            .config(id)
            .ok()
            .and_then(|c| self.inner.recipe(&c.recipe))
            .is_some_and(|r| reports_players(&r))
    }

    /// Stop the server after `minutes` with no players (`None` turns it off). Applies
    /// right away, even while it runs.
    pub fn set_stop_when_empty(&self, id: &str, minutes: Option<u32>) -> Result<()> {
        let minutes = minutes.filter(|m| *m > 0);
        if minutes.is_some() && !self.reports_players(id) {
            return Err(Error::InvalidState(
                "Raptr can't count this server's players, so it can't tell when it's empty.".into(),
            ));
        }
        self.inner.modify_config(id, |config| {
            config.stop_when_empty_minutes = minutes;
            Ok(())
        })
    }

    /// How long until the server stops for being empty, while that countdown runs.
    pub fn stops_when_empty_in(&self, id: &str) -> Option<Duration> {
        let servers = lock(&self.inner.servers);
        let entry = servers.get(id)?;
        let limit = minutes(entry.config.stop_when_empty_minutes?);
        let since = entry.empty_since?;
        Some(limit.saturating_sub(since.elapsed()))
    }
}

fn minutes(m: u32) -> Duration {
    Duration::from_secs(u64::from(m) * 60)
}

impl Inner {
    /// How many players are online, when Raptr knows.
    pub(crate) fn player_count(&self, id: &str) -> Option<u32> {
        self.servers
            .lock()
            .unwrap()
            .get(id)
            .and_then(|e| e.players.as_ref())
            .map(|p| p.online)
    }

    /// Pretends the server has been empty since `at`. For tests.
    #[cfg(test)]
    pub(crate) fn set_empty_at(&self, id: &str, at: chrono::DateTime<chrono::Local>) {
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.empty_at = Some(at);
        }
    }

    /// Called after each round of player counts: moves every server's countdown on and
    /// stops the ones that have been empty long enough, and runs "when empty" schedules.
    pub(crate) fn check_empty_servers(self: &Arc<Self>) {
        let now = Instant::now();
        let mut due = Vec::new();
        let mut empty = Vec::new();
        for (id, entry) in lock(&self.servers).iter_mut() {
            // For "when empty" schedules: since when, by the clock. An unknown count
            // keeps it as it was.
            let online = entry.players.as_ref().map(|p| p.online);
            entry.empty_at = match (entry.state, online) {
                (ServerState::Running, Some(0)) => {
                    Some(entry.empty_at.unwrap_or_else(chrono::Local::now))
                }
                (ServerState::Running, None) => entry.empty_at,
                _ => None,
            };
            if let Some(since) = entry.empty_at
                && entry
                    .config
                    .schedules
                    .iter()
                    .any(|s| matches!(s.when, crate::schedules::When::Empty { .. }))
            {
                empty.push((id.clone(), since));
            }

            let limit = match entry.config.stop_when_empty_minutes {
                Some(m) if m > 0 && entry.state == ServerState::Running => m,
                _ => {
                    entry.empty_since = None;
                    continue;
                }
            };
            let (since, stop) = empty_step(entry.empty_since, online, now, minutes(limit));
            entry.empty_since = if stop { None } else { since };
            if stop {
                due.push((id.clone(), limit));
            }
        }
        for (id, since) in empty {
            crate::schedules::on_empty(self, &id, since);
        }
        for (id, limit) in due {
            self.say(
                &id,
                format!("Nobody has played for {limit} minutes, so the server is stopping."),
            );
            let stopped = crate::storage::activity::acting_as_sync(
                crate::storage::activity::Actor::Auto,
                || self.stop(&id),
            );
            match stopped {
                Ok(()) => self.note_power_detail(&id, format!("No players for {limit} minutes")),
                Err(e) => tracing::warn!("couldn't stop empty server {id}: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(15 * 60);

    /// Runs samples (seconds after start, players online) through the timer and
    /// returns when it said to stop.
    fn stops_at(samples: &[(u64, Option<u32>)]) -> Option<u64> {
        let start = Instant::now();
        let mut since = None;
        for &(at, online) in samples {
            let (next, stop) = empty_step(since, online, start + Duration::from_secs(at), LIMIT);
            if stop {
                return Some(at);
            }
            since = next;
        }
        None
    }

    #[test]
    fn stops_once_empty_for_the_whole_limit() {
        assert_eq!(
            stops_at(&[(0, Some(0)), (899, Some(0)), (900, Some(0))]),
            Some(900)
        );
        // Counting starts at the first empty sample, not at start.
        assert_eq!(
            stops_at(&[(0, Some(2)), (300, Some(0)), (1100, Some(0))]),
            None
        );
        assert_eq!(stops_at(&[(300, Some(0)), (1200, Some(0))]), Some(1200));
    }

    #[test]
    fn someone_joining_resets_the_countdown() {
        let samples = [
            (0, Some(0)),
            (800, Some(1)),
            (810, Some(0)),
            (1500, Some(0)),
        ];
        assert_eq!(stops_at(&samples), None);
        assert_eq!(
            stops_at(&[
                (0, Some(0)),
                (800, Some(1)),
                (810, Some(0)),
                (1710, Some(0))
            ]),
            Some(1710)
        );
    }

    #[test]
    fn unknown_counts_neither_reset_nor_stop() {
        // The query failing keeps the countdown but never stops the server by itself.
        assert_eq!(stops_at(&[(0, Some(0)), (1000, None)]), None);
        assert_eq!(
            stops_at(&[(0, Some(0)), (1000, None), (1010, Some(0))]),
            Some(1010)
        );
        // A server that never reports players never stops.
        assert_eq!(stops_at(&[(0, None), (5000, None)]), None);
    }
}

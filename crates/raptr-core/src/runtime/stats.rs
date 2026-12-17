//! CPU and memory of running servers, sampled every two seconds. A native server's
//! numbers include every process it started; a Docker server's come from Docker.
//! The supervisor clears a server's stats when it exits. The same loop keeps the
//! computer awake while servers run and stops servers that have been empty too long.
//! While no server runs it sleeps until one starts, so an idle Raptr doesn't wake up.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::model::Stats;
use crate::server::Inner;

const INTERVAL: Duration = Duration::from_secs(2);
/// Every this many samples, every process on the computer is read, to find processes
/// the servers started since. In between, only the ones already known are.
const FULL_EVERY: u64 = 5;

pub(crate) async fn run(inner: Arc<Inner>) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let mut system = System::new();
    let mut tick: u64 = 0;
    // Each process's children, from the last full read.
    let mut children: HashMap<Pid, Vec<Pid>> = HashMap::new();
    // The servers' processes and everything they started, as last known.
    let mut tracked: Vec<Pid> = Vec::new();
    loop {
        if !inner.any_running() {
            inner.awake.update(false);
            // A state change since the check left a permit, so this can't miss a start.
            inner.stats_wake.notified().await;
            continue;
        }
        tokio::time::sleep(INTERVAL).await;
        tick += 1;
        inner.awake.update(inner.any_running());
        // Player counts every 10 seconds, for running Minecraft (Java and Bedrock) and Steam servers
        // (each day's most is kept for the activity summary).
        if tick.is_multiple_of(5) {
            for (id, port) in inner.minecraft_ports() {
                let players = crate::minecraft::ping::ping("127.0.0.1", port)
                    .await
                    .ok()
                    .map(|p| crate::model::Players {
                        online: p.online,
                        max: p.max,
                        names: p.names,
                    });
                if inner.is_running(&id) {
                    if let Some(p) = &players {
                        crate::storage::activity::note_players(&inner.paths, &id, p.online);
                    }
                    inner.set_players(&id, players);
                }
            }
            // Minecraft Bedrock, with its server-list ping.
            for (id, port) in inner.bedrock_ports() {
                let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
                let players = crate::integrations::network::bedrock_answers(
                    addr,
                    std::time::Duration::from_secs(2),
                )
                .await
                .and_then(|a| crate::integrations::network::bedrock_players(&a))
                .map(|(online, max)| crate::model::Players {
                    online,
                    max,
                    // Bedrock's ping has no names: keep the ones its console gave.
                    names: inner
                        .server_players(&id)
                        .map(|p| p.names)
                        .unwrap_or_default(),
                });
                if inner.is_running(&id) {
                    if let Some(p) = &players {
                        crate::storage::activity::note_players(&inner.paths, &id, p.online);
                    }
                    inner.set_players(&id, players);
                }
            }
            // Steam games, with Valve's A2S query (and who's on when anyone is).
            for (id, port) in inner.source_query_ports() {
                let mut players = crate::runtime::steam::query_players("127.0.0.1", port)
                    .await
                    .ok()
                    .map(|(online, max)| crate::model::Players {
                        online,
                        max,
                        names: Vec::new(),
                    });
                if let Some(p) = players.as_mut().filter(|p| p.online > 0) {
                    p.names = crate::runtime::steam::query_player_names("127.0.0.1", port)
                        .await
                        .unwrap_or_default();
                }
                if inner.is_running(&id) {
                    if let Some(p) = &players {
                        crate::storage::activity::note_players(&inner.paths, &id, p.online);
                    }
                    inner.set_players(&id, players);
                }
            }
            inner.check_empty_servers();
        }

        for (id, docker, name) in inner.running_containers() {
            if let Some(stats) = crate::runtime::docker::stats(&docker, &name).await
                && inner.is_running(&id)
            {
                inner.set_stats(&id, Some(stats));
            }
        }

        let running = inner.running_pids();
        if running.is_empty() {
            continue;
        }
        let roots: Vec<Pid> = running.iter().map(|(_, pid)| Pid::from_u32(*pid)).collect();
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
        if needs_full_refresh(tick, &roots, &tracked) {
            system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
            children.clear();
            for (pid, process) in system.processes() {
                if let Some(parent) = process.parent() {
                    children.entry(parent).or_default().push(*pid);
                }
            }
        } else {
            system.refresh_processes_specifics(ProcessesToUpdate::Some(&tracked), true, kind);
        }
        tracked.clear();
        for (id, pid) in running {
            let mut stats = Stats {
                cpu_percent: 0.0,
                memory_bytes: 0,
            };
            for pid in tree(Pid::from_u32(pid), &children) {
                tracked.push(pid);
                if let Some(process) = system.process(pid) {
                    stats.cpu_percent += process.cpu_usage() / cores;
                    stats.memory_bytes += process.memory();
                }
            }
            stats.cpu_percent = stats.cpu_percent.min(100.0);
            // It may have stopped while we sampled; don't bring back stale numbers.
            if inner.is_running(&id) {
                inner.set_stats(&id, Some(stats));
            }
        }
    }
}

/// `root` and every process under it, each once. Parent ids can loop: on Windows a
/// process keeps the id of a parent that has exited, and that id can be reused by one of
/// its own descendants, so a walk that didn't remember where it had been would go round
/// for ever (and run out of memory).
fn tree(root: Pid, children: &HashMap<Pid, Vec<Pid>>) -> Vec<Pid> {
    let mut seen = std::collections::HashSet::from([root]);
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(pid) = stack.pop() {
        out.push(pid);
        if let Some(kids) = children.get(&pid) {
            stack.extend(kids.iter().filter(|k| seen.insert(**k)));
        }
    }
    out
}

/// Whether this sample reads every process: every [`FULL_EVERY`]th one, and whenever
/// a server's process isn't known yet (it just started).
fn needs_full_refresh(tick: u64, roots: &[Pid], tracked: &[Pid]) -> bool {
    tick.is_multiple_of(FULL_EVERY) || roots.iter().any(|r| !tracked.contains(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_tree_with_a_loop_in_it_is_walked_once() {
        let p = Pid::from_u32;
        // 10 → 11 → 12 → 10 (a reused id), and 11 → 13.
        let children = HashMap::from([
            (p(10), vec![p(11)]),
            (p(11), vec![p(12), p(13)]),
            (p(12), vec![p(10)]),
        ]);
        let mut all = tree(p(10), &children);
        all.sort();
        assert_eq!(all, [p(10), p(11), p(12), p(13)]);
        assert_eq!(tree(p(99), &children), [p(99)]);
    }

    #[test]
    fn reads_everything_only_every_fifth_sample_or_for_a_new_server() {
        let (a, b) = (Pid::from_u32(10), Pid::from_u32(20));
        let known = [a, Pid::from_u32(11)];
        assert!(!needs_full_refresh(1, &[a], &known));
        assert!(!needs_full_refresh(4, &[a], &known));
        assert!(needs_full_refresh(5, &[a], &known));
        assert!(needs_full_refresh(1, &[a, b], &known));
        assert!(needs_full_refresh(1, &[a], &[]));
    }
}

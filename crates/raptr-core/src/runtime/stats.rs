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

pub(crate) async fn run(inner: Arc<Inner>) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let mut system = System::new();
    let mut tick: u64 = 0;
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
        // Player counts every 10 seconds, for running Minecraft Java and Steam servers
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
            // Steam games, with Valve's A2S query.
            for (id, port) in inner.source_query_ports() {
                let players = crate::runtime::steam::query_players("127.0.0.1", port)
                    .await
                    .ok()
                    .map(|(online, max)| crate::model::Players {
                        online,
                        max,
                        names: Vec::new(),
                    });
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
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        let mut children: HashMap<Pid, Vec<Pid>> = HashMap::new();
        for (pid, process) in system.processes() {
            if let Some(parent) = process.parent() {
                children.entry(parent).or_default().push(*pid);
            }
        }
        for (id, pid) in running {
            let mut stats = Stats {
                cpu_percent: 0.0,
                memory_bytes: 0,
            };
            let mut stack = vec![Pid::from_u32(pid)];
            while let Some(pid) = stack.pop() {
                if let Some(process) = system.process(pid) {
                    stats.cpu_percent += process.cpu_usage() / cores;
                    stats.memory_bytes += process.memory();
                }
                if let Some(kids) = children.get(&pid) {
                    stack.extend(kids);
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

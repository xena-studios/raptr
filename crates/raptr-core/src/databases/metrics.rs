//! A host's numbers: its state and uptime, CPU and memory (the container engine's), what
//! its volume takes and the free space on the disk it's on, connections against the
//! engine's limit, and each database's size.
//!
//! Cheap at idle: nothing is sampled unless someone looks. `db_host_metrics` marks a
//! host watched for a minute (the app asks again while its page is open); while any host
//! is watched, one loop per data folder samples the running ones every few seconds and
//! sends [`Event::DbHostStats`]. Apart from that, the alive check (every half minute)
//! calls [`check`], which reads the disk and connections of running hosts once a minute
//! for `alerts`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use bollard::Docker;

use super::{DbEngine, DbHost, HostState, engines, host};
use crate::runtime::docker;
use crate::runtime::docker::db::{self, Input, Output};
use crate::server::Inner;
use crate::{Event, Result};

/// How often a watched, running host is sampled.
const SAMPLE_EVERY: Duration = Duration::from_secs(5);
/// How long one `watch` lasts.
const WATCH_FOR: Duration = Duration::from_secs(60);
/// How often what the volume takes (`du`) and the databases' sizes are read again: they
/// walk the data, so not every sample.
const VOLUME_EVERY: Duration = Duration::from_secs(60);
/// How often the alert check reads a running host (when no sample is fresher).
pub(crate) const CHECK_EVERY: Duration = Duration::from_secs(60);
/// The most one command in the container may take here.
const PROBE_LIMIT: Duration = Duration::from_secs(10);

/// The disk a host's volume is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    pub total: u64,
    pub free: u64,
}

impl Disk {
    /// How full it is, 0 to 1.
    pub fn used_share(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        1.0 - self.free as f64 / self.total as f64
    }
}

/// Open connections and the most the engine takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Connections {
    pub current: u32,
    pub max: u32,
}

/// How a host is doing. Numbers that couldn't be read are `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct HostMetrics {
    pub state: HostState,
    /// RFC 3339, while it runs.
    pub started_at: Option<String>,
    /// Share of the whole computer's CPU, 0 to 100.
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub memory_limit_bytes: u64,
    pub volume_bytes: Option<u64>,
    pub disk: Option<Disk>,
    pub connections: Option<Connections>,
    /// Each database's size, as last read.
    pub databases: Vec<(String, u64)>,
    /// RFC 3339.
    pub at: String,
}

// Reading what the engine says ----------------------------------------------------------

/// Asks for open connections and the most the engine takes: `name<TAB>number` lines
/// (Valkey: its `INFO clients` report; MongoDB: `serverStatus`'s connections).
pub fn connections_sql(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb => {
            "SELECT 'connected', VARIABLE_VALUE FROM information_schema.GLOBAL_STATUS \
             WHERE VARIABLE_NAME = 'THREADS_CONNECTED';\nSELECT 'max', @@max_connections;\n"
        }
        // MySQL keeps its status in performance_schema (there even while it's off).
        DbEngine::Mysql => {
            "SELECT 'connected', VARIABLE_VALUE FROM performance_schema.global_status \
             WHERE VARIABLE_NAME = 'Threads_connected';\nSELECT 'max', @@max_connections;\n"
        }
        DbEngine::Postgres => {
            "SELECT 'connected' || E'\\t' || count(*) FROM pg_stat_activity \
             WHERE backend_type = 'client backend';\n\
             SELECT 'max' || E'\\t' || current_setting('max_connections');\n"
        }
        DbEngine::Valkey => "INFO clients\n",
        // Its own count (Raptr's check is one), and what it has room for.
        DbEngine::Mongodb => {
            "const c = db.serverStatus().connections;\n\
             print(\"connected\\t\" + c.current);\n\
             print(\"max\\t\" + (c.current + c.available));\n"
        }
    }
}

/// Reads [`connections_sql`]'s output. Raptr's own check is one of the connections it
/// counts, so it's left out.
pub fn parse_connections(engine: DbEngine, output: &str) -> Option<Connections> {
    let (connected, max) = match engine {
        DbEngine::Valkey => ("connected_clients", "maxclients"),
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres | DbEngine::Mongodb => {
            ("connected", "max")
        }
    };
    let value = |key: &str| {
        output.lines().find_map(|line| {
            let (k, v) = line.split_once(['\t', ':'])?;
            (k.trim() == key).then(|| v.trim().parse::<u32>().ok())?
        })
    };
    Some(Connections {
        current: value(connected)?.saturating_sub(1),
        max: value(max)?,
    })
}

/// The command for the disk the data folder is on: POSIX `df`, in KB.
fn df_command(data_dir: &str) -> Vec<String> {
    vec!["df".into(), "-Pk".into(), data_dir.into()]
}

/// Reads `df -Pk`: the line after the header is `filesystem blocks used available …`.
pub fn parse_df(output: &str) -> Option<Disk> {
    // A long filesystem name may push the numbers onto a line of their own.
    let numbers: Vec<u64> = output
        .lines()
        .skip(1)
        .flat_map(str::split_whitespace)
        .filter_map(|f| f.parse().ok())
        .collect();
    let [total, _used, free, ..] = numbers[..] else {
        return None;
    };
    Some(Disk {
        total: total * 1024,
        free: free * 1024,
    })
}

/// Reads `du -sk`: `<KB><TAB><path>`.
pub fn parse_du(output: &str) -> Option<u64> {
    let first = output.split_whitespace().next()?;
    first.parse::<u64>().ok().map(|kb| kb * 1024)
}

async fn run(docker: &Docker, name: &str, cmd: &[String]) -> Option<String> {
    let out = db::exec_within(PROBE_LIMIT, docker, name, cmd, Input::None, Output::Keep)
        .await
        .ok()?;
    out.ok().then(|| out.stdout_text())
}

/// The disk the running host's data is on.
pub(crate) async fn disk(docker: &Docker, name: &str, engine: DbEngine) -> Option<Disk> {
    let data_dir = engines::spec(engine).data_dir;
    parse_df(&run(docker, name, &df_command(data_dir)).await?)
}

/// What the running host's data takes.
async fn volume_size(docker: &Docker, name: &str, engine: DbEngine) -> Option<u64> {
    let data_dir = engines::spec(engine).data_dir;
    let cmd = vec!["du".into(), "-sk".into(), data_dir.into()];
    parse_du(&run(docker, name, &cmd).await?)
}

/// Open connections and the most the running host takes. `None` for a Valkey host with
/// no database yet (no user to ask as).
pub(crate) async fn connections(inner: &Inner, h: &DbHost) -> Option<Connections> {
    let sql = connections_sql(h.engine);
    let output = tokio::time::timeout(PROBE_LIMIT, host::admin_sql(inner, h, sql, &[]))
        .await
        .ok()?
        .ok()?;
    parse_connections(h.engine, &output)
}

/// When the container started (RFC 3339), while it runs.
async fn started_at(docker: &Docker, name: &str) -> Option<String> {
    let state = docker.inspect_container(name, None).await.ok()?.state?;
    if !state.running.unwrap_or(false) {
        return None;
    }
    state.started_at.filter(|s| !s.starts_with("0001-"))
}

// What was last seen, and who's watching -------------------------------------------------

#[derive(Default)]
struct Seen {
    /// The newest sample, and when it was taken.
    latest: Option<(Instant, Arc<HostMetrics>)>,
    /// What the volume took, when it was read, and which volume it was (a major move
    /// gives the host another).
    volume: Option<(Instant, String, Option<u64>)>,
    /// Watched until then.
    watched_until: Option<Instant>,
}

#[derive(Default)]
struct Registry {
    /// By container name, so per data folder.
    hosts: HashMap<String, Seen>,
    /// Data folders (by scope) whose sampling loop runs.
    loops: Vec<String>,
}

static SEEN: Mutex<Option<Registry>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Registry) -> T) -> T {
    let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Registry::default))
}

/// The newest sample of a host, if it's fresher than `within`.
pub(crate) fn latest(inner: &Inner, id: &str, within: Duration) -> Option<Arc<HostMetrics>> {
    let key = host::docker_name(&inner.paths, id);
    with(|r| {
        let (at, m) = r.hosts.get(&key)?.latest.as_ref()?;
        (at.elapsed() <= within).then(|| m.clone())
    })
}

/// Forgets a deleted host.
pub(crate) fn forget(inner: &Inner, id: &str) {
    let key = host::docker_name(&inner.paths, id);
    with(|r| r.hosts.remove(&key));
}

/// Someone is looking at `id`: sample it every few seconds for the next minute.
pub(crate) fn watch(inner: &Arc<Inner>, id: &str) {
    let key = host::docker_name(&inner.paths, id);
    let scope = host::scope(&inner.paths);
    let start = with(|r| {
        r.hosts.entry(key).or_default().watched_until = Some(Instant::now() + WATCH_FOR);
        if r.loops.contains(&scope) {
            false
        } else {
            r.loops.push(scope.clone());
            true
        }
    });
    if start {
        inner.rt.spawn(sample_loop(Arc::downgrade(inner), scope));
    }
}

/// The hosts of this data folder someone is watching. When there are none, the loop is
/// marked stopped in the same step, so a `watch` coming in meanwhile starts a new one.
fn watched_or_stop(inner: &Inner, scope: &str) -> Vec<String> {
    let hosts: Vec<String> = inner
        .dbs
        .snapshot()
        .hosts
        .iter()
        .map(|h| h.id.clone())
        .collect();
    with(|r| {
        let now = Instant::now();
        let ids: Vec<String> = hosts
            .into_iter()
            .filter(|id| {
                r.hosts
                    .get(&host::docker_name(&inner.paths, id))
                    .and_then(|s| s.watched_until)
                    .is_some_and(|until| until > now)
            })
            .collect();
        if ids.is_empty() {
            r.loops.retain(|s| s != scope);
        }
        ids
    })
}

async fn sample_loop(inner: Weak<Inner>, scope: String) {
    loop {
        {
            let Some(inner) = inner.upgrade() else {
                with(|r| r.loops.retain(|s| *s != scope));
                return;
            };
            let ids = watched_or_stop(&inner, &scope);
            if ids.is_empty() {
                return;
            }
            for id in ids {
                if inner.dbs.live(&id).state != HostState::Running {
                    continue;
                }
                if let Ok(m) = sample(&inner, &id).await
                    && m.state == HostState::Running
                {
                    inner.emit(Event::DbHostStats { id, metrics: m });
                }
            }
        }
        tokio::time::sleep(SAMPLE_EVERY).await;
    }
}

// Sampling --------------------------------------------------------------------------

/// Reads everything about `id` now (what the volume takes at most once a minute), and
/// keeps it as the newest sample.
pub(crate) async fn sample(inner: &Arc<Inner>, id: &str) -> Result<Arc<HostMetrics>> {
    let h = host::host(inner, id)?;
    let state = inner.dbs.live(id).state;
    let key = host::docker_name(&inner.paths, id);
    let mut m = HostMetrics {
        state,
        started_at: None,
        cpu_percent: None,
        memory_bytes: None,
        memory_limit_bytes: u64::from(h.memory_mb) * 1024 * 1024,
        volume_bytes: None,
        disk: None,
        connections: None,
        databases: Vec::new(),
        at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    let volume_name = host::volume_of(&inner.paths, &h);
    let volume = with(|r| {
        r.hosts
            .get(&key)
            .and_then(|s| s.volume.clone())
            .filter(|(_, name, _)| *name == volume_name)
    });
    m.volume_bytes = volume.as_ref().and_then(|(_, _, v)| *v);
    if state == HostState::Running
        && let Ok(docker) = docker::connect().await
    {
        let (stats, started, disk, connections) = tokio::join!(
            docker::stats(&docker, &key),
            started_at(&docker, &key),
            disk(&docker, &key, h.engine),
            connections(inner, &h),
        );
        m.cpu_percent = stats.map(|s| s.cpu_percent);
        m.memory_bytes = stats.map(|s| s.memory_bytes);
        m.started_at = started;
        m.disk = disk;
        m.connections = connections;
        if volume.is_none_or(|(at, _, _)| at.elapsed() >= VOLUME_EVERY) {
            m.volume_bytes = volume_size(&docker, &key, h.engine).await;
            with(|r| {
                r.hosts.entry(key.clone()).or_default().volume =
                    Some((Instant::now(), volume_name.clone(), m.volume_bytes));
            });
            let _ = host::refresh_sizes(inner, id).await;
        }
    }
    // Once read, a database the engine left out holds nothing yet (MariaDB lists only
    // databases with tables).
    if let Some(sizes) = host::sizes(&inner.paths, id) {
        m.databases = inner
            .dbs
            .snapshot()
            .databases
            .iter()
            .filter(|d| d.host == id)
            .map(|d| (d.name.clone(), sizes.get(&d.name).copied().unwrap_or(0)))
            .collect();
    }
    let m = Arc::new(m);
    with(|r| r.hosts.entry(key).or_default().latest = Some((Instant::now(), m.clone())));
    Ok(m)
}

/// A host's numbers for `db_host_metrics`: the newest sample when it's fresh, else
/// read now. Marks the host watched.
pub(crate) async fn current(inner: &Arc<Inner>, id: &str) -> Result<Arc<HostMetrics>> {
    host::host(inner, id)?;
    watch(inner, id);
    let state = inner.dbs.live(id).state;
    if let Some(m) = latest(inner, id, SAMPLE_EVERY * 2).filter(|m| m.state == state) {
        return Ok(m);
    }
    sample(inner, id).await
}

/// The alert check, from the alive check: each running host's disk and connections
/// (from a sample under a minute old when there is one), once a minute, to `alerts`.
pub(crate) async fn check(inner: &Arc<Inner>) {
    static LAST: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    let hosts = inner.dbs.snapshot().hosts;
    let mut docker = None;
    for h in hosts {
        if inner.dbs.live(&h.id).state != HostState::Running {
            continue;
        }
        let key = host::docker_name(&inner.paths, &h.id);
        let due = {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            let last = last.get_or_insert_with(HashMap::new);
            let due = last
                .get(&key)
                .is_none_or(|t| t.elapsed() + Duration::from_secs(1) >= CHECK_EVERY);
            if due {
                last.insert(key.clone(), Instant::now());
            }
            due
        };
        if !due {
            continue;
        }
        let (disk, connections) = match latest(inner, &h.id, CHECK_EVERY) {
            Some(m) => (m.disk, m.connections),
            None => {
                if docker.is_none() {
                    docker = docker::connect().await.ok();
                }
                let Some(d) = &docker else { return };
                tokio::join!(disk(d, &key, h.engine), connections(inner, &h))
            }
        };
        super::alerts::observe(inner, &h, disk, connections);
    }
}

impl crate::Core {
    /// How a host is doing (see the module's notes). Asking marks it watched for a
    /// minute: [`Event::DbHostStats`] follow every few seconds while it runs.
    pub fn db_host_metrics(
        &self,
        id: &str,
    ) -> impl std::future::Future<Output = Result<Arc<HostMetrics>>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { current(&inner, &id).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mariadb_connections() {
        let out = "connected\t4\nmax\t102\n";
        assert_eq!(
            parse_connections(DbEngine::Mariadb, out),
            Some(Connections {
                current: 3,
                max: 102
            })
        );
        assert_eq!(parse_connections(DbEngine::Mariadb, "max\t102\n"), None);
        assert_eq!(parse_connections(DbEngine::Mariadb, ""), None);
    }

    #[test]
    fn postgres_connections() {
        let out = "connected\t1\nmax\t102\n";
        assert_eq!(
            parse_connections(DbEngine::Postgres, out),
            Some(Connections {
                current: 0,
                max: 102
            })
        );
    }

    #[test]
    fn mongodb_connections() {
        assert_eq!(
            parse_connections(DbEngine::Mongodb, "connected\t4\nmax\t102\n"),
            Some(Connections {
                current: 3,
                max: 102
            })
        );
        assert!(connections_sql(DbEngine::Mongodb).contains("serverStatus()"));
    }

    #[test]
    fn valkey_connections() {
        let out = "# Clients\r\nconnected_clients:3\r\ncluster_connections:0\r\nmaxclients:10000\r\n\
                   client_recent_max_input_buffer:0\r\nblocked_clients:0\r\n";
        assert_eq!(
            parse_connections(DbEngine::Valkey, out),
            Some(Connections {
                current: 2,
                max: 10000
            })
        );
        // `connected_clients` isn't `connected`.
        assert_eq!(parse_connections(DbEngine::Valkey, "maxclients:5\n"), None);
    }

    #[test]
    fn disk_and_volume() {
        let df = "Filesystem     1024-blocks     Used Available Capacity Mounted on\n\
                  /dev/vdb1        102400000 92160000  10240000      90% /var/lib/mysql\n";
        let disk = parse_df(df).unwrap();
        assert_eq!(disk.total, 102_400_000 * 1024);
        assert_eq!(disk.free, 10_240_000 * 1024);
        assert!((disk.used_share() - 0.9).abs() < 1e-9);
        // A long name on a line of its own.
        let wrapped = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                       overlay-with-a-very-long-name\n   2000 500 1500 25% /data\n";
        assert_eq!(
            parse_df(wrapped),
            Some(Disk {
                total: 2000 * 1024,
                free: 1500 * 1024
            })
        );
        assert_eq!(parse_df("Filesystem\n"), None);
        assert_eq!(parse_du("4204\t/var/lib/mysql\n"), Some(4204 * 1024));
        assert_eq!(parse_du("du: cannot read\n"), None);
    }
}

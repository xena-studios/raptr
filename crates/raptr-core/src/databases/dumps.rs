//! A host's backups: dumps taken in its container, stored in Raptr's backup store under
//! the id `db-<host>` (same chunking as servers'), daily while it runs (keep 7), and
//! before every restore and delete. A deleted host's final backup, and safety dumps
//! ("Before restore", "Before deleting …"), are kept 30 days.
//!
//! What a backup holds is the engine's (`engines::dump_parts`): MariaDB one
//! `dump.sql.gz` of the host's databases (never the engine's own), with routines,
//! triggers and events; PostgreSQL a `<database>.pgdump` per database; Valkey its
//! `dump.rdb`. A host with no databases yet has an `empty.txt`. Restoring puts them back
//! as `engines::restore_kind` says, and gives each database's user its saved password
//! again (users live in the engine's own tables, which dumps leave out).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::{DbHost, engines, host, secrets};
use crate::protocol::Retention;
use crate::runtime::docker;
use crate::runtime::docker::db::{self, Input, Output};
use crate::server::Inner;
use crate::storage::backup::{self, BackupInfo};
use crate::storage::paths::Paths;
use crate::{Error, Event, Result};

/// What a backup of a host with no databases holds.
const EMPTY_FILE: &str = "empty.txt";
/// Automatic dumps kept per host.
const KEEP_AUTOMATIC: u32 = 7;
/// How often the schedule looks, and how old the newest automatic dump may get.
const TICK: Duration = Duration::from_secs(60 * 60);
const EVERY: chrono::TimeDelta = chrono::TimeDelta::hours(24);
/// How often running hosts are checked on (one that stopped by itself is noticed).
const ALIVE_EVERY: Duration = Duration::from_secs(30);
/// How long a deleted host's backups, and safety dumps ("Before restore"), are kept.
const KEEP_DELETED: chrono::TimeDelta = chrono::TimeDelta::days(30);

/// Where a host's backups are kept in the backup store.
/// `_db-<host>`: server ids are only letters, digits and `-`, so this never names a
/// server's backups.
pub fn backup_id(host: &str) -> String {
    format!("_db-{host}")
}

/// The key a database's password is saved under.
pub(crate) fn password_key(database: &str) -> String {
    format!("db:{database}")
}

fn temp_dir(paths: &Paths, host: &str) -> PathBuf {
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    paths
        .temp()
        .join(format!("db-{host}-{}", hex::encode(bytes)))
}

/// Takes a dump of the running `host` into the backup store. The caller holds the host's
/// lock and has started it.
pub(crate) async fn dump(
    inner: &Arc<Inner>,
    host: &DbHost,
    automatic: bool,
    label: Option<String>,
) -> Result<BackupInfo> {
    let paths = inner.paths.clone();
    let dir = temp_dir(&paths, &host.id);
    let result = dump_into(inner, host, &dir, automatic, label).await;
    let _ = std::fs::remove_dir_all(&dir);
    inner.emit(Event::DatabasesChanged);
    result.map_err(|e| Error::Other(format!("The backup of {} failed: {e}", host.name)))
}

async fn dump_into(
    inner: &Arc<Inner>,
    host: &DbHost,
    dir: &std::path::Path,
    automatic: bool,
    label: Option<String>,
) -> Result<BackupInfo> {
    std::fs::create_dir_all(dir).map_err(Error::io("create folder", dir))?;
    let databases: Vec<String> = inner
        .dbs
        .snapshot()
        .databases
        .iter()
        .filter(|d| d.host == host.id)
        .map(|d| d.name.clone())
        .collect();
    let users = host::file_users(inner, host)?;
    let auth = users.first().map(|(u, p)| (u.as_str(), p.as_str()));
    let parts = if databases.is_empty() {
        Vec::new()
    } else {
        engines::dump_parts(host.engine, &databases, auth)
    };
    if parts.is_empty() {
        let file = dir.join(EMPTY_FILE);
        let text = format!("{}: no databases yet.\n", host.name);
        std::fs::write(&file, text).map_err(Error::io("write", &file))?;
    }
    if !parts.is_empty() {
        let docker = docker::connect().await?;
        let name = host::docker_name(&inner.paths, &host.id);
        for part in &parts {
            dump_part(&docker, &name, part, &dir.join(&part.file)).await?;
        }
    }

    let (paths, id, source) = (inner.paths.clone(), backup_id(&host.id), dir.to_path_buf());
    let info = tokio::task::spawn_blocking(move || {
        let info = backup::snapshot_folder(&paths, &id, &source, automatic, label)?;
        if automatic {
            let keep = Retention {
                last: KEEP_AUTOMATIC,
                daily: 0,
                weekly: 0,
                monthly: 0,
            };
            backup::prune(&paths, &id, &keep);
        }
        Ok::<_, Error>(info)
    })
    .await
    .map_err(|e| Error::Other(format!("the backup task failed: {e}")))??;
    let _ = host::refresh_sizes(inner, &host.id).await;
    Ok(info)
}

/// Runs one of a dump's commands in the container into `file`.
async fn dump_part(
    docker: &bollard::Docker,
    container: &str,
    part: &engines::DumpPart,
    file: &std::path::Path,
) -> Result<()> {
    let out = std::fs::File::create(file).map_err(Error::io("create", file))?;
    let input = match &part.input {
        Some(text) => Input::Bytes(text.as_bytes()),
        None => Input::None,
    };
    let hide: Vec<&str> = part.input.iter().map(|t| t.trim()).collect();
    let failed = |stderr: &str| Error::Other(host::hidden(stderr, &hide));
    let mut buffered = std::io::BufWriter::new(out);
    if part.gzip {
        let mut gz = GzEncoder::new(&mut buffered, Compression::default());
        let done = db::exec(docker, container, &part.cmd, input, Output::Writer(&mut gz)).await?;
        if !done.ok() {
            return Err(failed(&done.stderr));
        }
        gz.finish().map_err(Error::io("write", file))?;
    } else {
        let done = db::exec(
            docker,
            container,
            &part.cmd,
            input,
            Output::Writer(&mut buffered),
        )
        .await?;
        if !done.ok() {
            return Err(failed(&done.stderr));
        }
    }
    buffered
        .into_inner()
        .map_err(|e| e.into_error())
        .and_then(|f| f.sync_all())
        .map_err(Error::io("write", file))
}

/// Puts a dump back, with every server using the host stopped: what's there now is dumped
/// first ("Before restore"). A host whose data is gone gets a new volume first (never over
/// one that's there), then the dump.
pub(crate) async fn restore(inner: &Arc<Inner>, id: &str, backup_name: &str) -> Result<()> {
    if !backup::list(&inner.paths, &backup_id(id))
        .iter()
        .any(|b| b.name == backup_name)
    {
        return Err(Error::InvalidState(format!(
            "{backup_name} isn't one of this host's backups."
        )));
    }
    let lock = inner.dbs.host_lock(id);
    let one = lock.lock().await;
    host::require_stopped(
        &host::running_of(inner, &host::servers_of(inner, id)),
        "restore the backup",
    )?;
    let before = host::host(inner, id)?;
    // A host whose data is gone gets a new volume, but only where none is.
    let setup = if before.data_gone {
        host::Setup::Fresh
    } else {
        host::Setup::Normal
    };
    host::start_with(inner, id, &|_| {}, setup).await?;
    let host = host::host(inner, id)?;
    // Unless it was just set up empty (a new mark), what's there now is kept first.
    if host.volume_mark == before.volume_mark {
        dump(inner, &host, false, Some("Before restore".into())).await?;
    }
    let dir = temp_dir(&inner.paths, id);
    let result = load(inner, &host, backup_name, &dir).await;
    let _ = std::fs::remove_dir_all(&dir);
    let _ = host::refresh_sizes(inner, id).await;
    drop(one);
    host::release(inner, id);
    inner.emit(Event::DatabasesChanged);
    result.map_err(|e| Error::Other(format!("Restoring {} failed: {e}", host.name)))
}

async fn load(
    inner: &Arc<Inner>,
    host: &DbHost,
    backup_name: &str,
    dir: &std::path::Path,
) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(Error::io("create folder", dir))?;
    let (paths, id, name, into) = (
        inner.paths.clone(),
        backup_id(&host.id),
        backup_name.to_string(),
        dir.to_path_buf(),
    );
    tokio::task::spawn_blocking(move || backup::restore_all(&paths, &id, &name, &into, &[]))
        .await
        .map_err(|e| Error::Other(format!("the restore task failed: {e}")))??;
    let docker = docker::connect().await?;
    let name = host::docker_name(&inner.paths, &host.id);
    match engines::restore_kind(host.engine) {
        engines::Restore::Script => {
            let file = dir.join(engines::MARIADB_DUMP_FILE);
            if file.exists() {
                let reader =
                    GzDecoder::new(std::fs::File::open(&file).map_err(Error::io("open", &file))?);
                let cmd = engines::admin_command(host.engine);
                run_restore(&docker, &name, &cmd, Box::new(reader)).await?;
            }
            restore_users(inner, host).await
        }
        engines::Restore::EachDatabase => {
            // Its users first: the dump gives its tables to them.
            restore_users(inner, host).await?;
            for d in databases_of(inner, &host.id) {
                let file = dir.join(engines::pg_dump_file(&d.name));
                if !file.exists() {
                    continue;
                }
                let password = secrets::require(&inner.paths, &password_key(&d.id))?;
                let mut sql = engines::drop_for_restore_sql(host.engine, &d.name);
                sql.push_str(
                    &engines::create_sql(host.engine, &d.name, &d.user, &password)
                        .unwrap_or_default(),
                );
                host::admin_sql(inner, host, &sql, &[&password]).await?;
                let reader = std::fs::File::open(&file).map_err(Error::io("open", &file))?;
                let cmd = engines::restore_command(host.engine, &d.name);
                run_restore(&docker, &name, &cmd, Box::new(reader)).await?;
            }
            Ok(())
        }
        engines::Restore::DataFile(data_file) => {
            let file = dir.join(data_file);
            if !file.exists() {
                return Ok(());
            }
            let bytes = std::fs::read(&file).map_err(Error::io("read", &file))?;
            let users = host::file_users(inner, host)?;
            host::restart_with(inner, host, &users, &[(data_file, &bytes)]).await
        }
    }
}

/// Runs `cmd` in the container with a dump on its stdin.
async fn run_restore(
    docker: &bollard::Docker,
    container: &str,
    cmd: &[String],
    reader: Box<dyn std::io::Read + Send>,
) -> Result<()> {
    let done = db::exec(docker, container, cmd, Input::Reader(reader), Output::Keep).await?;
    if done.ok() {
        Ok(())
    } else {
        Err(Error::Other(done.stderr))
    }
}

fn databases_of(inner: &Inner, host: &str) -> Vec<super::Database> {
    inner
        .dbs
        .snapshot()
        .databases
        .iter()
        .filter(|d| d.host == host)
        .cloned()
        .collect()
}

/// Each database of `host` and its user, with its saved password: after a restore, and
/// into a host set up afresh. (Valkey's users are in the file it reads at every start.)
async fn restore_users(inner: &Arc<Inner>, host: &DbHost) -> Result<()> {
    for d in databases_of(inner, &host.id) {
        let Some(password) = secrets::get(&inner.paths, &password_key(&d.id))? else {
            continue;
        };
        let Some(sql) = engines::create_sql(host.engine, &d.name, &d.user, &password) else {
            continue;
        };
        host::admin_sql(inner, host, &sql, &[&password]).await?;
    }
    Ok(())
}

// The schedule -----------------------------------------------------------------------

/// Data folders whose schedule runs (one per data folder, for this process).
static SCHEDULED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Starts the hourly look at hosts' dumps, once per data folder: a running host whose
/// newest automatic dump is a day old gets a new one, and deleted hosts' backups go after
/// 30 days.
pub(crate) fn ensure_schedule(inner: &Arc<Inner>) {
    {
        let mut started = SCHEDULED.lock().unwrap_or_else(|e| e.into_inner());
        let root = inner.paths.root().to_path_buf();
        if started.contains(&root) {
            return;
        }
        started.push(root);
    }
    let weak = Arc::downgrade(inner);
    inner.rt.spawn(schedule(weak));
}

async fn schedule(inner: Weak<Inner>) {
    match inner.upgrade() {
        Some(inner) => host::reconcile(&inner).await,
        None => return,
    }
    let mut last_tick: Option<std::time::Instant> = None;
    loop {
        {
            let Some(inner) = inner.upgrade() else {
                break;
            };
            host::check_alive(&inner).await;
            if last_tick.is_none_or(|t| t.elapsed() >= TICK) {
                last_tick = Some(std::time::Instant::now());
                tick(&inner).await;
            }
        }
        tokio::time::sleep(ALIVE_EVERY).await;
    }
}

async fn tick(inner: &Arc<Inner>) {
    let state = inner.dbs.snapshot();
    let Ok(docker) = docker::connect().await else {
        return;
    };
    for h in &state.hosts {
        // What the engine says, not what Raptr last saw: "keep running" hosts too.
        let name = host::docker_name(&inner.paths, &h.id);
        if !docker::is_running(&docker, &name).await {
            continue;
        }
        let newest = backup::list(&inner.paths, &backup_id(&h.id))
            .into_iter()
            .filter(|b| b.automatic)
            .map(|b| b.created)
            .max();
        if newest.is_some_and(|t| chrono::Local::now() - t < EVERY) {
            continue;
        }
        let lock = inner.dbs.host_lock(&h.id);
        let _one = lock.lock().await;
        if !docker::is_running(&docker, &name).await {
            continue;
        }
        if let Err(e) = dump(inner, h, true, None).await {
            tracing::warn!("{e}");
        }
    }
    let paths = inner.paths.clone();
    let hosts: Vec<String> = state.hosts.iter().map(|h| h.id.clone()).collect();
    let _ = tokio::task::spawn_blocking(move || prune_deleted(&paths, &hosts)).await;
}

/// Deletes, after 30 days, the backups of hosts that are gone and the safety dumps
/// ("Before restore", "Before deleting …") of those that aren't.
fn prune_deleted(paths: &Paths, hosts: &[String]) {
    let Ok(entries) = std::fs::read_dir(paths.root().join("backups")) else {
        return;
    };
    for entry in entries.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        let Some(host) = id.strip_prefix("_db-") else {
            continue;
        };
        let deleted = !hosts.iter().any(|h| h == host);
        let safety = |b: &BackupInfo| {
            !b.automatic && b.label.as_deref().is_some_and(|l| l.starts_with("Before "))
        };
        for old in backup::list(paths, &id)
            .iter()
            .filter(|b| chrono::Local::now() - b.created > KEEP_DELETED)
            .filter(|b| deleted || safety(b))
        {
            if let Err(e) = backup::delete(paths, &id, &old.name) {
                tracing::warn!("couldn't delete an old database backup: {e}");
            }
        }
        if deleted && backup::list(paths, &id).is_empty() {
            let _ = std::fs::remove_dir_all(paths.backups(&id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleted_hosts_backups_go_after_30_days() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let source = dir.path().join("src");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join(EMPTY_FILE), b"x").unwrap();
        for host in ["kept", "gone"] {
            backup::snapshot_folder(&paths, &backup_id(host), &source, false, None).unwrap();
        }
        let safety = Some("Before restore".to_string());
        backup::snapshot_folder(&paths, &backup_id("kept"), &source, false, safety).unwrap();
        // A game server called "DB Tools" (id `db-tools`): never a host's backups.
        backup::snapshot_folder(&paths, "db-tools", &source, false, None).unwrap();
        // Recent: kept either way.
        prune_deleted(&paths, &["kept".to_string()]);
        assert_eq!(backup::list(&paths, "_db-gone").len(), 1);
        // Age the deleted host's backup.
        assert_eq!(backup::list(&paths, "_db-kept").len(), 2);
        // Age every backup.
        for id in ["_db-gone", "_db-kept"] {
            let snapshots = paths.backups(id).join("snapshots");
            for file in std::fs::read_dir(&snapshots).unwrap() {
                let file = file.unwrap().path();
                let text = std::fs::read_to_string(&file).unwrap();
                let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
                let old = chrono::Local::now() - chrono::TimeDelta::days(31);
                json["created"] = serde_json::Value::String(old.to_rfc3339());
                std::fs::write(&file, json.to_string()).unwrap();
            }
        }
        prune_deleted(&paths, &["kept".to_string()]);
        assert!(backup::list(&paths, "_db-gone").is_empty());
        assert!(!paths.backups("_db-gone").exists());
        // A host's own backups stay; its old safety dump goes.
        let kept = backup::list(&paths, "_db-kept");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].label, None);
        assert_eq!(backup::list(&paths, "db-tools").len(), 1);
    }
}

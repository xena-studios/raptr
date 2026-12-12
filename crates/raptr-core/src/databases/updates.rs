//! Updating a host (decision 0010, "Updates"):
//!
//! - **Patch updates** (11.4.13 → 11.4.14), offered like server builds: a dump ("Before
//!   update to 11.4.14", kept), stop, the container made again on the new image with the
//!   same volume (MariaDB upgrades its own files, `MARIADB_AUTO_UPGRADE`), start, wait
//!   until it answers and check it (MariaDB `mariadb-check` of every table, PostgreSQL a
//!   query in each database, Valkey `PING` and `DBSIZE`, MongoDB `validate` of every
//!   collection and its feature compatibility version: a patch keeps it, and a major
//!   move sets the new version up on a new volume, which starts with its own). Otherwise back to the old image,
//!   and when the new version changed the volume (or the old one doesn't check clean on
//!   it), the dump goes back in. Like a major move, it needs every linked server
//!   stopped: what they wrote during it would be lost if the dump goes back in.
//! - **Major moves** (11.4 → 11.8, 17 → 18, 8.1 → 9.1), asked for one by one, with every
//!   linked server stopped: a dump, a new volume, the new version set up on it, the dump
//!   and the users with their passwords put in, a check, and only then is the new volume
//!   the host's. The old volume (and image) is kept 7 days for "Go back"; anything that
//!   fails on the way leaves the host on its old volume, untouched. A move cut short by
//!   Raptr closing is undone at the next launch.
//! - **Go back**: a dump of what's there now ("Before going back to 11.4", kept), then the
//!   old volume and image again, with the users and read-only users as they are now.
//!   What was written since the move is in that dump only.
//!
//! Each step is reported in the host's update progress (`progress`), shown on its page.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::versions::{self, Release, Target};
use super::{DbEngine, DbHost, Previous, dumps, engines, host};
use crate::runtime::docker;
use crate::runtime::docker::db::{self, Input, Output};
use crate::server::Inner;
use crate::storage::activity::{self, Kind};
use crate::{Error, Event, Result};

/// How long the old volume is kept after a major move.
pub const KEEP_OLD: chrono::TimeDelta = chrono::TimeDelta::days(7);
/// The longest a check may take (every table of a big MariaDB host).
const CHECK_LIMIT: Duration = Duration::from_secs(30 * 60);

/// How an update is going, or how it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    Running,
    Done,
    /// It didn't work, and the host is back as it was.
    RolledBack,
    /// It didn't work, and going back didn't either: see the message.
    Failed,
}

/// A host's latest update since launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// "11.4.13" (or the line, when the table doesn't have its image).
    pub from: String,
    pub to: String,
    pub major: bool,
    pub state: UpdateState,
    /// What it did, oldest first: "Backing up MariaDB", "Starting 11.4.14", ….
    pub steps: Vec<String>,
    /// What it's doing right now in more detail (a download's progress).
    pub detail: Option<String>,
    /// How it ended, in a sentence.
    pub message: Option<String>,
}

/// Each data folder's hosts' latest updates, by container name.
static PROGRESS: Mutex<Option<HashMap<String, Progress>>> = Mutex::new(None);

/// The host's latest update since launch, if any.
pub(crate) fn progress(inner: &Inner, id: &str) -> Option<Progress> {
    PROGRESS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&host::docker_name(&inner.paths, id))
        .cloned()
}

fn change(inner: &Inner, id: &str, f: impl FnOnce(&mut Progress)) {
    {
        let mut all = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = all
            .get_or_insert_with(HashMap::new)
            .get_mut(&host::docker_name(&inner.paths, id))
        {
            f(p);
        }
    }
    inner.emit(Event::DatabasesChanged);
}

fn step(inner: &Inner, id: &str, text: String) {
    tracing::info!("database host {id}: {text}");
    change(inner, id, |p| {
        p.steps.push(text);
        p.detail = None;
    });
}

/// Data folders whose next check fails (tests: to see an update roll back).
static FAIL_NEXT_CHECK: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Makes the next check after an update in this data folder fail, to test rolling back.
#[doc(hidden)]
pub fn fail_next_check(paths: &crate::storage::paths::Paths) {
    FAIL_NEXT_CHECK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(paths.root().to_path_buf());
}

fn take_failure(inner: &Inner) -> bool {
    let mut all = FAIL_NEXT_CHECK.lock().unwrap_or_else(|e| e.into_inner());
    let before = all.len();
    let root = inner.paths.root();
    if let Some(i) = all.iter().position(|p| p == root) {
        all.remove(i);
    }
    all.len() != before
}

/// "11.4.14", or "11.4" when the table doesn't have the host's image.
pub fn running_version(h: &DbHost) -> String {
    versions::find(h.engine, &host::image_of(h))
        .map_or_else(|| h.version.clone(), |(_, r)| r.version.clone())
}

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

fn rfc3339(t: chrono::DateTime<chrono::Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn quiet(line: String) {
    tracing::debug!("{line}");
}

/// What a host may move to, for the app: [`versions::updates`] for its line and image.
pub fn options(h: &DbHost) -> versions::Updates {
    versions::updates(h.engine, &h.version, &host::image_of(h))
}

// Starting one ------------------------------------------------------------------------

/// Checks that `id` can go to `to` (a line or release; none: its patch update) and starts
/// doing it in the background. What it's going to, and whether it's a major move.
pub(crate) fn start(inner: &Arc<Inner>, id: &str, to: Option<&str>) -> Result<Progress> {
    let h = host::host(inner, id)?;
    if h.data_gone {
        return Err(Error::InvalidState(format!(
            "{}'s data is gone: restore a backup before updating it.",
            h.name
        )));
    }
    if h.volume_mark.is_none() {
        return Err(Error::InvalidState(format!(
            "{} isn't set up yet. Start it once first.",
            h.name
        )));
    }
    if progress(inner, id).is_some_and(|p| p.state == UpdateState::Running) {
        return Err(Error::InvalidState(format!(
            "{} is updating already.",
            h.name
        )));
    }
    let target = versions::target(h.engine, &h.version, &host::image_of(&h), to)
        .map_err(Error::InvalidState)?;
    match &target {
        Target::Major(line, _) => check_can_move(inner, &h, &line.line)?,
        Target::Patch(r) => check_can_patch(inner, &h, &r.version)?,
    }
    let (to, is_major) = match target {
        Target::Patch(r) => (r.version.clone(), false),
        Target::Major(_, r) => (r.version.clone(), true),
    };
    let started = Progress {
        from: running_version(&h),
        to,
        major: is_major,
        state: UpdateState::Running,
        steps: Vec::new(),
        detail: None,
        message: None,
    };
    PROGRESS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(host::docker_name(&inner.paths, id), started.clone());
    inner.emit(Event::DatabasesChanged);

    let (inner, id) = (inner.clone(), id.to_string());
    inner.rt.clone().spawn(activity::keep_actor(async move {
        let lock = inner.dbs.host_lock(&id);
        let one = lock.lock().await;
        let result = match target {
            Target::Patch(r) => patch(&inner, &id, r).await,
            Target::Major(l, r) => major(&inner, &id, &l.line, r).await,
        };
        let _ = host::refresh_sizes(&inner, &id).await;
        drop(one);
        host::release(&inner, &id);
        let (state, message) = match result {
            Ok(message) => (UpdateState::Done, message),
            Err(Undo::RolledBack(m)) => (UpdateState::RolledBack, m),
            Err(Undo::Failed(m)) => (UpdateState::Failed, m),
        };
        tracing::info!("database host {id}: {message}");
        log_linked(&inner, &id, &message);
        change(&inner, &id, |p| {
            p.state = state;
            p.detail = None;
            p.message = Some(message);
        });
    }));
    Ok(started)
}

/// A patch update needs every linked server stopped too: what they'd write while it runs
/// would be lost if it rolls back to the backup from before it.
fn check_can_patch(inner: &Inner, h: &DbHost, version: &str) -> Result<()> {
    host::require_stopped(
        &host::running_of(inner, &host::servers_of(inner, &h.id)),
        &format!("update it to {} {version}", h.engine.name()),
    )
}

/// A major move needs every linked server stopped, and no old volume still kept.
fn check_can_move(inner: &Inner, h: &DbHost, line: &str) -> Result<()> {
    host::require_stopped(
        &host::running_of(inner, &host::servers_of(inner, &h.id)),
        &format!("move it to {} {line}", h.engine.name()),
    )?;
    if let Some(p) = &h.previous {
        return Err(Error::InvalidState(format!(
            "{} still keeps its {} volume for Go back (until {}). Go back first, or move it \
             after that.",
            h.name,
            p.version,
            day(&p.until)
        )));
    }
    Ok(())
}

/// "19 December" from RFC 3339.
fn day(rfc3339: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .map(|t| t.with_timezone(&chrono::Local).format("%-d %B").to_string())
        .unwrap_or_else(|_| rfc3339.to_string())
}

/// Logs the outcome to each server linked to one of the host's databases.
fn log_linked(inner: &Inner, id: &str, text: &str) {
    for server in host::servers_of(inner, id) {
        inner.log(
            &server,
            activity::Event::new(Kind::Settings, text.to_string())
                .event("database_update")
                .subject(id),
        );
    }
}

/// How an update that didn't work ended.
enum Undo {
    /// Back as it was before.
    RolledBack(String),
    /// Not even that: what to do now.
    Failed(String),
}

fn say_for<'a>(inner: &'a Inner, id: &'a str) -> impl Fn(String) + Send + Sync + 'a {
    move |line: String| {
        tracing::debug!("{line}");
        change(inner, id, |p| p.detail = Some(line));
    }
}

// Patch updates ------------------------------------------------------------------------

async fn patch(inner: &Arc<Inner>, id: &str, to: &Release) -> std::result::Result<String, Undo> {
    let before = host::host(inner, id).map_err(|e| Undo::Failed(e.to_string()))?;
    let name = before.name.clone();
    let say = say_for(inner, id);
    let old_image = host::image_of(&before);
    let from = running_version(&before);

    // Nothing has changed until the old image is replaced.
    let not_started = |e: Error| Undo::RolledBack(format!("{name} wasn't updated: {e}"));
    // Servers may have started since it was asked for.
    check_can_patch(inner, &before, &to.version).map_err(not_started)?;
    step(inner, id, format!("Backing up {name}"));
    host::start_locked(inner, id, &say)
        .await
        .map_err(not_started)?;
    let backup = dumps::dump(
        inner,
        &before,
        false,
        Some(format!("Before update to {}", to.version)),
    )
    .await
    .map_err(not_started)?;
    step(inner, id, format!("Stopping {from}"));
    host::stop_locked(inner, id).await.map_err(not_started)?;
    set_image(inner, id, &to.image).map_err(not_started)?;

    step(inner, id, format!("Starting {}", to.version));
    let tried = async {
        host::start_with(inner, id, &say, host::Setup::Normal).await?;
        step(inner, id, format!("Checking {}", to.version));
        check(inner, id).await
    }
    .await;
    let problem = match tried {
        Ok(summary) => {
            step(inner, id, format!("Updated to {}: {summary}", to.version));
            return Ok(format!("{name} updated from {from} to {}.", to.version));
        }
        Err(e) => e.to_string(),
    };

    // Back to the old image, on the same volume.
    step(inner, id, format!("{problem} Going back to {from}"));
    let _ = host::stop_locked(inner, id).await;
    let changed = changes_files(before.engine) && new_version_ran(inner, id).await;
    set_image(inner, id, &old_image).map_err(|e| Undo::Failed(e.to_string()))?;
    let stuck = |e: Error| {
        Undo::Failed(format!(
            "{name} didn't update ({problem}), and {from} didn't start again on its data: {e} \
             Restore the backup \"Before update to {}\" from its page.",
            to.version
        ))
    };
    host::start_with(inner, id, &say, host::Setup::Normal)
        .await
        .map_err(stuck)?;
    let clean = !changed && check(inner, id).await.is_ok();
    if !clean {
        step(
            inner,
            id,
            "Putting back the backup from before the update".into(),
        );
        let h = host::host(inner, id).map_err(stuck)?;
        dumps::load_backup(inner, &h, &backup.name)
            .await
            .map_err(stuck)?;
        check(inner, id).await.map_err(stuck)?;
    }
    Err(Undo::RolledBack(format!(
        "{name} didn't update to {} ({problem}), so it's back on {from}{}.",
        to.version,
        if clean {
            ""
        } else {
            ", with its data from just before"
        }
    )))
}

fn set_image(inner: &Inner, id: &str, image: &str) -> Result<()> {
    inner.dbs.modify(&inner.paths, |s| {
        if let Some(h) = s.hosts.iter_mut().find(|h| h.id == id) {
            h.image = image.to_string();
        }
        Ok(())
    })?;
    inner.emit(Event::DatabasesChanged);
    Ok(())
}

/// Whether a newer patch release may rewrite the engine's files as it starts: MariaDB
/// upgrades its system tables (`MARIADB_AUTO_UPGRADE`). PostgreSQL's and Valkey's patch
/// releases leave them as they are.
fn changes_files(engine: DbEngine) -> bool {
    engine == DbEngine::Mariadb
}

/// Whether the host's container, made on the new image, ever started (and so had its
/// volume). Unsure counts as yes.
async fn new_version_ran(inner: &Inner, id: &str) -> bool {
    let Ok(docker) = docker::connect().await else {
        return true;
    };
    let name = host::docker_name(&inner.paths, id);
    match docker.inspect_container(&name, None).await {
        Ok(c) => c
            .state
            .and_then(|s| s.started_at)
            .is_none_or(|t| !t.starts_with("0001-")),
        // Gone: it was never made.
        Err(_) => false,
    }
}

// Checking ------------------------------------------------------------------------------

/// Checks the running host's databases: "3 tables checked", or what's wrong.
pub(crate) async fn check(inner: &Inner, id: &str) -> Result<String> {
    let h = host::host(inner, id)?;
    if take_failure(inner) {
        return Err(Error::Other("The check failed (as a test asked).".into()));
    }
    let databases: Vec<String> = inner
        .dbs
        .snapshot()
        .databases
        .iter()
        .filter(|d| d.host == id)
        .map(|d| d.name.clone())
        .collect();
    let failed = |what: String| Error::Other(format!("{} didn't check clean: {what}.", h.name));
    let output = match h.engine {
        DbEngine::Mariadb if !databases.is_empty() => {
            let docker = docker::connect().await?;
            let name = host::docker_name(&inner.paths, id);
            let out = db::exec_within(
                CHECK_LIMIT,
                &docker,
                &name,
                &engines::mariadb_check_command(&databases),
                Input::None,
                Output::Keep,
            )
            .await?;
            let text = out.stdout_text();
            if !out.ok() {
                return Err(failed(out.stderr.trim().to_string()));
            }
            text
        }
        // A Valkey host with no database has no user to ask: it answered when it started.
        DbEngine::Valkey if databases.is_empty() => return Ok("it answers".into()),
        _ => {
            let sql = engines::check_sql(h.engine, &databases);
            host::admin_sql(inner, &h, &sql, &[])
                .await
                .map_err(|e| failed(e.to_string()))?
        }
    };
    if let Some(problem) = engines::check_problem(h.engine, &databases, &output) {
        return Err(failed(problem));
    }
    // Its data is the version it runs: a patch never changes it, and a major move's new
    // volume starts at the new one (data that says otherwise didn't go across right).
    if h.engine == DbEngine::Mongodb
        && let Some(fcv) = engines::mongo_fcv(&output)
        && fcv != h.version
    {
        return Err(failed(format!(
            "its feature compatibility version is {fcv}, not {}",
            h.version
        )));
    }
    Ok(match h.engine {
        DbEngine::Mariadb => {
            let tables = output
                .lines()
                .filter(|l| l.trim_end().ends_with("OK"))
                .count();
            let s = if tables == 1 { "" } else { "s" };
            format!("{tables} table{s} check clean")
        }
        DbEngine::Postgres if databases.len() == 1 => "its database answers".into(),
        DbEngine::Postgres => format!("{} databases answer", databases.len()),
        DbEngine::Valkey => {
            let keys = output.lines().last().unwrap_or("0").trim().to_string();
            let s = if keys == "1" { "" } else { "s" };
            format!("it answers, with {keys} key{s}")
        }
        DbEngine::Mongodb => {
            let collections: u64 = output
                .lines()
                .filter_map(|l| {
                    l.trim()
                        .strip_prefix("db\t")?
                        .rsplit('\t')
                        .next()?
                        .parse::<u64>()
                        .ok()
                })
                .sum();
            let s = if collections == 1 { "" } else { "s" };
            format!("{collections} collection{s} check clean")
        }
    })
}

// Major moves ---------------------------------------------------------------------------

/// The new volume of a move to `line`: `raptr-db-<scope>-<host>-<line>-<random>`.
fn new_volume(inner: &Inner, id: &str, line: &str) -> String {
    let mut bytes = [0u8; 3];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    format!(
        "{}-{line}-{}",
        host::docker_name(&inner.paths, id),
        hex::encode(bytes)
    )
}

async fn major(
    inner: &Arc<Inner>,
    id: &str,
    line: &str,
    to: &Release,
) -> std::result::Result<String, Undo> {
    let before = host::host(inner, id).map_err(|e| Undo::Failed(e.to_string()))?;
    let name = before.name.clone();
    let say = say_for(inner, id);
    let from = running_version(&before);
    let not_started = |e: Error| Undo::RolledBack(format!("{name} wasn't moved: {e}"));
    // Servers may have started since it was asked for.
    check_can_move(inner, &before, line).map_err(not_started)?;

    step(inner, id, format!("Backing up {name}"));
    host::start_locked(inner, id, &say)
        .await
        .map_err(not_started)?;
    let backup = dumps::dump(
        inner,
        &before,
        false,
        Some(format!("Before moving to {}", to.version)),
    )
    .await
    .map_err(not_started)?;
    step(inner, id, format!("Stopping {from}"));
    host::stop_locked(inner, id).await.map_err(not_started)?;

    // The host now points at a new, empty volume; its old one is remembered (and left
    // alone) until the move is done.
    let volume = new_volume(inner, id, line);
    let previous = Previous {
        version: before.version.clone(),
        image: host::image_of(&before),
        volume: before.volume.clone(),
        volume_mark: before.volume_mark.clone(),
        until: rfc3339(now() + KEEP_OLD),
        done: false,
    };
    inner
        .dbs
        .modify(&inner.paths, |s| {
            if let Some(h) = s.hosts.iter_mut().find(|h| h.id == id) {
                h.previous = Some(previous.clone());
                h.version = line.to_string();
                h.image = to.image.clone();
                h.volume = Some(volume.clone());
                h.volume_mark = None;
                h.setup_mark = None;
            }
            Ok(())
        })
        .map_err(not_started)?;
    inner.emit(Event::DatabasesChanged);

    step(
        inner,
        id,
        format!("Setting up {} on a new volume", to.version),
    );
    let tried = async {
        host::start_with(inner, id, &say, host::Setup::Normal).await?;
        let h = host::host(inner, id)?;
        step(inner, id, "Putting the databases and their users in".into());
        dumps::load_backup(inner, &h, &backup.name).await?;
        step(inner, id, format!("Checking {}", to.version));
        check(inner, id).await
    }
    .await;
    match tried {
        Ok(summary) => {
            let until = rfc3339(now() + KEEP_OLD);
            inner
                .dbs
                .modify(&inner.paths, |s| {
                    if let Some(p) = s
                        .hosts
                        .iter_mut()
                        .find(|h| h.id == id)
                        .and_then(|h| h.previous.as_mut())
                    {
                        p.done = true;
                        p.until = until.clone();
                    }
                    Ok(())
                })
                .map_err(|e| Undo::Failed(e.to_string()))?;
            step(inner, id, format!("Moved to {}: {summary}", to.version));
            Ok(format!(
                "{name} moved from {from} to {}. Its {from} data is kept until {} for Go back.",
                to.version,
                day(&until)
            ))
        }
        Err(e) => {
            step(inner, id, format!("{e} Going back to {from}"));
            let back = async {
                undo_move(inner, id).await?;
                host::start_with(inner, id, &say, host::Setup::Normal).await
            }
            .await;
            match back {
                Ok(()) => Err(Undo::RolledBack(format!(
                    "{name} didn't move to {} ({e}), so it's on {from} as before, with its data \
                     as it was.",
                    to.version
                ))),
                Err(again) => Err(Undo::Failed(format!(
                    "{name} didn't move to {} ({e}), and {from} didn't start again: {again} Its \
                     data is in the backup \"Before moving to {}\".",
                    to.version, to.version
                ))),
            }
        }
    }
}

/// Puts a host whose move didn't finish back on its old volume and image (stopped), and
/// removes the new volume, which never was its data.
async fn undo_move(inner: &Inner, id: &str) -> Result<()> {
    let h = host::host(inner, id)?;
    let Some(p) = h.previous.clone() else {
        return Ok(());
    };
    let docker = docker::connect().await?;
    let name = host::docker_name(&inner.paths, id);
    let new = host::volume_of(&inner.paths, &h);
    let old = p.volume.clone().unwrap_or_else(|| name.clone());
    docker::remove(&docker, &name).await;
    inner.dbs.modify(&inner.paths, |s| {
        if let Some(h) = s.hosts.iter_mut().find(|h| h.id == id) {
            h.version = p.version.clone();
            h.image = p.image.clone();
            h.volume = p.volume.clone();
            h.volume_mark = p.volume_mark.clone();
            h.setup_mark = None;
            h.previous = None;
        }
        Ok(())
    })?;
    inner.emit(Event::DatabasesChanged);
    if new != old {
        db::remove_volume(&docker, &new).await?;
    }
    Ok(())
}

/// At launch: a move Raptr closed during is undone (the host goes back to its old
/// volume, which was never changed).
pub(crate) async fn finish_cut_short(inner: &Arc<Inner>) {
    let cut_short: Vec<String> = inner
        .dbs
        .snapshot()
        .hosts
        .iter()
        .filter(|h| h.previous.as_ref().is_some_and(|p| !p.done))
        .map(|h| h.id.clone())
        .collect();
    for id in cut_short {
        let lock = inner.dbs.host_lock(&id);
        let _one = lock.lock().await;
        match undo_move(inner, &id).await {
            Ok(()) => tracing::info!("database host {id}: a move cut short was undone"),
            Err(e) => tracing::warn!("database host {id}: couldn't undo a move cut short: {e}"),
        }
    }
}

// Go back -------------------------------------------------------------------------------

/// Back to the version and volume from before a major move: what's there now is backed
/// up first ("Before going back to 11.4", kept), then the newer volume is removed. If the
/// newer version can't be backed up (it doesn't start), its volume is kept instead.
pub(crate) async fn go_back(inner: &Arc<Inner>, id: &str) -> Result<String> {
    let lock = inner.dbs.host_lock(id);
    let one = lock.lock().await;
    let result = go_back_locked(inner, id).await;
    let _ = host::refresh_sizes(inner, id).await;
    drop(one);
    host::release(inner, id);
    inner.emit(Event::DatabasesChanged);
    if let Ok(message) = &result {
        log_linked(inner, id, message);
    }
    result
}

async fn go_back_locked(inner: &Arc<Inner>, id: &str) -> Result<String> {
    let h = host::host(inner, id)?;
    let Some(p) = h.previous.clone().filter(|p| p.done) else {
        return Err(Error::InvalidState(format!(
            "{} has no older version to go back to.",
            h.name
        )));
    };
    host::require_stopped(
        &host::running_of(inner, &host::servers_of(inner, id)),
        &format!("go back to {} {}", h.engine.name(), p.version),
    )?;
    let from = running_version(&h);
    let backed_up = match host::start_locked(inner, id, &quiet).await {
        Ok(()) => {
            let label = format!("Before going back to {}", p.version);
            dumps::dump(inner, &h, false, Some(label)).await.is_ok()
        }
        Err(_) => false,
    };
    host::stop_locked(inner, id).await?;
    let docker = docker::connect().await?;
    let name = host::docker_name(&inner.paths, id);
    let newer = host::volume_of(&inner.paths, &h);
    docker::remove(&docker, &name).await;
    inner.dbs.modify(&inner.paths, |s| {
        if let Some(h) = s.hosts.iter_mut().find(|h| h.id == id) {
            h.version = p.version.clone();
            h.image = p.image.clone();
            h.volume = p.volume.clone();
            h.volume_mark = p.volume_mark.clone();
            h.setup_mark = None;
            h.data_gone = false;
            h.previous = None;
        }
        Ok(())
    })?;
    inner.emit(Event::DatabasesChanged);
    host::start_locked(inner, id, &quiet).await?;
    let h_back = host::host(inner, id)?;
    // Users and read-only users made or given new passwords since the move, as they are
    // now (the older data has them as they were).
    if let Err(e) = dumps::restore_users(inner, &h_back).await {
        tracing::warn!("database host {id}: couldn't bring its users back after going back: {e}");
    }
    let back = running_version(&h_back);
    let old = p.volume.unwrap_or_else(|| name.clone());
    if backed_up && newer != old {
        db::remove_volume(&docker, &newer).await?;
        Ok(format!(
            "{} is back on {back}. What was written on {from} is in the backup \"Before going \
             back to {}\".",
            h.name, p.version
        ))
    } else {
        Ok(format!(
            "{} is back on {back}. {from} didn't start to be backed up, so its volume {newer} \
             is kept: remove it (docker volume rm {newer}) when you don't need it.",
            h.name
        ))
    }
}

// Old volumes ---------------------------------------------------------------------------

/// Removes old volumes kept for "Go back" once their 7 days are over (never the volume a
/// host uses).
pub(crate) async fn prune_old_volumes(inner: &Arc<Inner>) {
    let due: Vec<String> = inner
        .dbs
        .snapshot()
        .hosts
        .iter()
        .filter(|h| h.previous.as_ref().is_some_and(expired))
        .map(|h| h.id.clone())
        .collect();
    if due.is_empty() {
        return;
    }
    let Ok(docker) = docker::connect().await else {
        return;
    };
    for id in due {
        let lock = inner.dbs.host_lock(&id);
        let _one = lock.lock().await;
        let Ok(h) = host::host(inner, &id) else {
            continue;
        };
        let Some(p) = h.previous.clone().filter(expired) else {
            continue;
        };
        let old = p
            .volume
            .clone()
            .unwrap_or_else(|| host::docker_name(&inner.paths, &id));
        if old != host::volume_of(&inner.paths, &h)
            && let Err(e) = db::remove_volume(&docker, &old).await
        {
            tracing::warn!("couldn't remove {id}'s old volume: {e}");
            continue;
        }
        let _ = inner.dbs.modify(&inner.paths, |s| {
            if let Some(h) = s.hosts.iter_mut().find(|h| h.id == id) {
                h.previous = None;
            }
            Ok(())
        });
        tracing::info!("database host {id}: removed its {} volume", p.version);
        inner.emit(Event::DatabasesChanged);
    }
}

/// A finished move's old volume whose 7 days are over.
pub(crate) fn expired(p: &Previous) -> bool {
    p.done
        && chrono::DateTime::parse_from_rfc3339(&p.until)
            .is_ok_and(|t| t.with_timezone(&chrono::Utc) < now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn previous(done: bool, days: i64) -> Previous {
        Previous {
            version: "11.4".into(),
            image: "mariadb:11.4.14@sha256:x".into(),
            volume: None,
            volume_mark: Some("m".into()),
            until: rfc3339(now() + chrono::TimeDelta::days(days)),
            done,
        }
    }

    #[test]
    fn old_volumes_go_after_their_days() {
        assert!(!expired(&previous(true, 3)));
        assert!(expired(&previous(true, -1)));
        // A move under way keeps it, however long.
        assert!(!expired(&previous(false, -1)));
        let mut odd = previous(true, -1);
        odd.until = "someday".into();
        assert!(!expired(&odd));
    }

    /// A core with server `s` linked to `mariadb/s_luckperms` in a MariaDB host on
    /// `release`, set up, with `change` made to it.
    fn core_on(
        release: &str,
        change: impl FnOnce(&mut DbHost),
    ) -> (tempfile::TempDir, crate::Core) {
        let (dir, core) = super::super::plugins::tests::core_with_link(&[]);
        let (_, r) = versions::pick(DbEngine::Mariadb, Some(release)).unwrap();
        let mut h = DbHost {
            image: r.image.clone(),
            volume_mark: Some("mark".into()),
            ..DbHost::test()
        };
        change(&mut h);
        core.inner
            .dbs
            .modify(&core.inner.paths, |s| {
                s.hosts.push(h);
                s.databases.push(super::super::Database {
                    id: "mariadb/s_luckperms".into(),
                    host: "mariadb".into(),
                    name: "s_luckperms".into(),
                    user: "s_luckperms".into(),
                    created: String::new(),
                });
                Ok(())
            })
            .unwrap();
        (dir, core)
    }

    fn refused(core: &crate::Core, to: Option<&str>) -> String {
        start(&core.inner, "mariadb", to).unwrap_err().to_string()
    }

    #[test]
    fn what_an_update_refuses() {
        let (_d, core) = core_on("11.4.14", |_| {});
        assert!(refused(&core, None).contains("up to date"));
        assert!(refused(&core, Some("11.4.13")).contains("already runs"));
        assert!(refused(&core, Some("12.9")).contains("hasn't tested"));
        // Nothing was started.
        assert!(progress(&core.inner, "mariadb").is_none());

        let (_d, core) = core_on("11.4.13", |h| h.data_gone = true);
        assert!(refused(&core, None).contains("data is gone"));
        let (_d, core) = core_on("11.4.13", |h| h.volume_mark = None);
        assert!(refused(&core, None).contains("isn't set up"));
        // A patch update, like a major move, with a linked server running.
        let (_d, core) = core_on("11.4.13", |_| {});
        core.inner.set_state("s", crate::ServerState::Running, None);
        let e = refused(&core, None);
        assert!(e.starts_with("Stop "), "{e}");
        assert!(e.ends_with("then update it to MariaDB 11.4.14."), "{e}");
        assert!(refused(&core, Some("11.8")).contains("then move it to MariaDB 11.8"));
        assert!(progress(&core.inner, "mariadb").is_none());

        // A major move while the old volume of the last one is kept.
        let (_d, core) = core_on("11.4.14", |h| {
            h.previous = Some(Previous {
                version: "11.4".into(),
                image: "x".into(),
                volume: None,
                volume_mark: None,
                until: "2026-12-19T00:00:00Z".into(),
                done: true,
            });
        });
        assert!(refused(&core, Some("11.8")).contains("Go back first"));
        // Going back needs a finished move (one under way is undone at launch instead).
        let (_d, core) = core_on("11.8.9", |h| {
            h.version = "11.8".into();
            h.previous = Some(Previous {
                version: "11.4".into(),
                image: "x".into(),
                volume: None,
                volume_mark: None,
                until: "2026-12-19T00:00:00Z".into(),
                done: false,
            });
        });
        let e = core.block_on(core.db_host_go_back("mariadb")).unwrap_err();
        assert!(e.to_string().contains("no older version"), "{e}");
        assert!(core.db_host_updates("mariadb").unwrap().go_back.is_none());
    }

    #[test]
    fn what_a_host_is_offered() {
        let (_d, core) = core_on("11.4.13", |_| {});
        let u = core.db_host_updates("mariadb").unwrap();
        assert_eq!(u.running, "11.4.13");
        assert_eq!(u.patch.as_deref(), Some("11.4.14"));
        assert_eq!(u.majors, vec!["11.8".to_string()]);
        assert_eq!(u.go_back, None);
        let (_d, core) = core_on("11.4.14", |_| {});
        let u = core.db_host_updates("mariadb").unwrap();
        assert_eq!((u.running.as_str(), u.patch), ("11.4.14", None));
        let e = core
            .block_on(core.db_host_go_back("mariadb"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("no older version"), "{e}");
    }

    #[test]
    fn days_read_plainly() {
        let d = day("2026-12-19T12:00:00Z");
        assert!(d.contains("December"), "{d}");
        assert_eq!(day("x"), "x");
    }

    #[test]
    fn a_failing_check_is_asked_for_once_per_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::storage::paths::Paths::at(dir.path().to_path_buf());
        fail_next_check(&paths);
        let mut all = FAIL_NEXT_CHECK.lock().unwrap();
        assert!(all.contains(&paths.root().to_path_buf()));
        all.retain(|p| p != paths.root());
    }
}

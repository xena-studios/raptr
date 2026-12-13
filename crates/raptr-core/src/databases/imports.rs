//! Import and export: a `.sql` / `.sql.gz` file run into a database, or a database saved
//! to a `.sql.gz` file, as background jobs with progress and cancel ([`super::jobs`]).
//! MariaDB, MySQL and PostgreSQL (plain SQL, as `pg_dump` writes it without owners).
//! MongoDB's file is a mongodump archive (put into the database whatever database it was
//! dumped from) or a collection's documents as JSON, exported as a `.archive.gz`.
//! Valkey's data isn't SQL: its file is a snapshot (`.rdb`, what `BGSAVE` writes),
//! exported as its user (`valkey-cli --rdb`, as `nobody`), and imported in place of all
//! its data: its first bytes must say it's one (`REDIS`/`VALKEY` and a version), Valkey's
//! own check (`valkey-check-rdb`, as `nobody`) must read it through, and the host
//! restarts on it, after a dump that's put back if it doesn't come up.
//!
//! An import runs as the database's own user (never the admin), the file streamed over
//! the client's stdin, by a client running as `nobody` (which can't read the admin's
//! sign-in files, so a client command in the file finds nothing); the user's password
//! goes in a file only `nobody` can read, made for the job and removed after. The host is dumped first, the servers using the database
//! must be stopped, and if the file fails or the job is cancelled the database is put
//! back from that dump. An export holds that database alone: no other database, no
//! users or passwords.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::dumps::{self, DumpSource, password_key};
use super::jobs::Job;
use super::{Database, DbEngine, DbHost, engines, host, secrets};
use crate::protocol::{DatabaseJobKind, DatabaseJobState};
use crate::runtime::docker;
use crate::runtime::docker::db::{self, Input, Output};
use crate::server::Inner;
use crate::storage::activity::{self, Kind};
use crate::{Error, Event, Result};

/// How often a running job looks whether it was cancelled.
const LOOK_EVERY: Duration = Duration::from_millis(200);

fn quiet(line: String) {
    tracing::debug!("{line}");
}

fn database(inner: &Inner, id: &str) -> Result<Database> {
    inner
        .dbs
        .snapshot()
        .database(id)
        .cloned()
        .ok_or_else(|| Error::InvalidState(format!("There's no database {id}.")))
}

fn users_of(inner: &Inner, id: &str) -> Vec<String> {
    inner
        .dbs
        .snapshot()
        .servers_of(id)
        .iter()
        .map(|l| l.server.clone())
        .collect()
}

fn log_linked(inner: &Inner, id: &str, event: &str, subject: &str, text: &str) {
    for l in inner.dbs.snapshot().servers_of(id) {
        inner.log(
            &l.server,
            activity::Event::new(Kind::Settings, text.to_string())
                .event(event)
                .subject(subject),
        );
    }
}

/// A file to import into a database of `engine`: absolute, there, and named as the
/// engine's files are (`.sql`, `.sql.gz` or `.gz`; Valkey's `.rdb`, which must start as
/// a snapshot does). Whether it's gzipped is told by its first bytes.
pub(crate) fn checked_import_file(file: &str, engine: DbEngine) -> Result<(PathBuf, u64, bool)> {
    let path = PathBuf::from(file.trim());
    if !path.is_absolute() {
        return Err(Error::InvalidState(
            "Give the file's full path (starting at the top of the disk).".into(),
        ));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !engines::import_extensions(engine)
        .iter()
        .any(|e| name.ends_with(e))
    {
        return Err(Error::InvalidState(if engines::has_sql_files(engine) {
            "Choose a .sql or .sql.gz file to import.".into()
        } else {
            format!(
                "Choose a {} file to import (a snapshot, as Valkey and Redis save them).",
                engines::import_extensions(engine).join(" or ")
            )
        }));
    }
    let meta = std::fs::metadata(&path)
        .map_err(|_| Error::InvalidState(format!("There's no file at {}.", path.display())))?;
    if !meta.is_file() {
        return Err(Error::InvalidState(format!(
            "{} isn't a file.",
            path.display()
        )));
    }
    let mut head = Vec::new();
    std::fs::File::open(&path)
        .and_then(|f| f.take(engines::SNAPSHOT_HEAD as u64).read_to_end(&mut head))
        .map_err(Error::io("read", &path))?;
    let gzipped = head.starts_with(&[0x1f, 0x8b]);
    match engine {
        // MongoDB's files are told apart by their names ([`checked_mongo_import_file`]).
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres | DbEngine::Mongodb => {}
        DbEngine::Valkey => {
            if !engines::is_valkey_snapshot(&head) {
                return Err(Error::InvalidState(format!(
                    "{} isn't a Valkey or Redis snapshot (it doesn't start with REDIS or \
                     VALKEY and a version).",
                    path.display()
                )));
            }
        }
    }
    Ok((path, meta.len(), gzipped))
}

/// What a MongoDB import file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MongoFile {
    /// A mongodump archive.
    Archive,
    /// A collection's documents as extended JSON, named after it (`players.json`).
    Json { collection: String },
}

/// A file to import into a MongoDB database: absolute, there, and `.archive`,
/// `.archive.gz`, `.json` or `.json.gz` (`.gz` for an archive). Whether it's gzipped is
/// told by its first bytes.
pub(crate) fn checked_mongo_import_file(file: &str) -> Result<(PathBuf, u64, bool, MongoFile)> {
    let path = PathBuf::from(file.trim());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let gz = strip_suffix_ignoring_case(&name, ".gz");
    let stem = gz.unwrap_or(&name);
    let json = strip_suffix_ignoring_case(stem, ".json");
    let kind = if strip_suffix_ignoring_case(stem, ".archive").is_some()
        || (gz.is_some() && json.is_none())
    {
        MongoFile::Archive
    } else if let Some(base) = json {
        // The collection keeps the name's own case (and letters).
        let collection = super::browse::documents::checked_collection(base)?;
        MongoFile::Json { collection }
    } else {
        return Err(Error::InvalidState(
            "Choose a mongodump archive (.archive or .archive.gz) or a collection's documents (.json or .json.gz) to import."
                .into(),
        ));
    };
    if !path.is_absolute() {
        return Err(Error::InvalidState(
            "Give the file's full path (starting at the top of the disk).".into(),
        ));
    }
    let meta = std::fs::metadata(&path)
        .map_err(|_| Error::InvalidState(format!("There's no file at {}.", path.display())))?;
    if !meta.is_file() {
        return Err(Error::InvalidState(format!(
            "{} isn't a file.",
            path.display()
        )));
    }
    let mut magic = [0u8; 2];
    let gzipped = std::fs::File::open(&path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == [0x1f, 0x8b];
    Ok((path, meta.len(), gzipped, kind))
}

/// `name` without `suffix` (ASCII, matched in any case) at its end. Cut on the name
/// itself, never on a lowercase copy (which can be longer or shorter: `K`, `İ`).
fn strip_suffix_ignoring_case<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let at = name.len().checked_sub(suffix.len())?;
    (name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(suffix)).then(|| &name[..at])
}

/// Whether a JSON file is an array of documents (its first character that isn't space is
/// `[`), not one per line.
fn json_array(path: &Path, gzipped: bool) -> Result<bool> {
    let file = std::fs::File::open(path).map_err(Error::io("open", path))?;
    let mut input: Box<dyn Read> = if gzipped {
        Box::new(GzDecoder::new(BufReader::new(file)))
    } else {
        Box::new(BufReader::new(file))
    };
    let mut buf = [0u8; 4096];
    loop {
        let n = input.read(&mut buf).map_err(Error::io("read", path))?;
        if n == 0 {
            return Ok(false);
        }
        if let Some(b) = buf[..n].iter().find(|b| !b.is_ascii_whitespace()) {
            // A byte order mark, then the text.
            return Ok(*b == b'[' || buf[..n].starts_with(b"\xef\xbb\xbf["));
        }
    }
}

/// Where an export goes: `<name>-<date><ext>` in a folder (with " (2)" when that's
/// taken), or a new file ending in `ext` (`.sql.gz`, Valkey's `.rdb`). Never over
/// something that's there.
pub(crate) fn export_target(database: &str, to: &str, stamp: &str, ext: &str) -> Result<PathBuf> {
    let to = PathBuf::from(to.trim());
    if !to.is_absolute() {
        return Err(Error::InvalidState(
            "Give a full path (starting at the top of the disk) to save it to.".into(),
        ));
    }
    if to.is_dir() {
        let pick = |n: u32| {
            if n == 1 {
                to.join(format!("{database}-{stamp}{ext}"))
            } else {
                to.join(format!("{database}-{stamp} ({n}){ext}"))
            }
        };
        return Ok((1..)
            .map(pick)
            .find(|p| std::fs::symlink_metadata(p).is_err())
            .expect("some name is free"));
    }
    if std::fs::symlink_metadata(&to).is_ok() {
        return Err(Error::InvalidState(format!(
            "There's already a file at {}. Choose another name.",
            to.display()
        )));
    }
    if !to.to_string_lossy().to_lowercase().ends_with(ext) {
        return Err(Error::InvalidState(format!(
            "An export is a {ext} file: end its name with {ext}."
        )));
    }
    if !to.parent().is_some_and(Path::is_dir) {
        return Err(Error::InvalidState(format!(
            "There's no folder {}.",
            to.parent().unwrap_or(&to).display()
        )));
    }
    Ok(to)
}

/// Counts the bytes read from a file into the job's progress, and stops when it's
/// cancelled.
struct Counted<R> {
    inner: R,
    job: Job,
    done: u64,
    shown: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.job.cancelled() {
            return Err(std::io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        self.done += n as u64;
        if self.done - self.shown >= 256 * 1024 || n == 0 {
            self.shown = self.done;
            let done = self.done;
            self.job.update(|j| j.done = done);
        }
        Ok(n)
    }
}

/// Counts the bytes written to the export's file into the job's progress.
struct CountedWriter<W> {
    inner: W,
    job: Job,
    done: u64,
    shown: u64,
}

impl<W: Write> Write for CountedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.done += n as u64;
        if self.done - self.shown >= 256 * 1024 {
            self.shown = self.done;
            let done = self.done;
            self.job.update(|j| j.done = done);
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Runs `cmd` in the host until it ends, or until the job is cancelled (`None`).
async fn run_until_cancelled(
    job: &Job,
    run: impl std::future::Future<Output = Result<db::ExecOutput>>,
) -> Option<Result<db::ExecOutput>> {
    tokio::pin!(run);
    loop {
        tokio::select! {
            out = &mut run => return Some(out),
            _ = tokio::time::sleep(LOOK_EVERY) => {
                if job.cancelled() {
                    return None;
                }
            }
        }
    }
}

// Import --------------------------------------------------------------------------------

/// Starts importing `file` into the database `id`. Its job's number.
pub(crate) fn start_import(inner: &Arc<Inner>, id: &str, file: &str) -> Result<u64> {
    let d = database(inner, id)?;
    let engine = host::host(inner, &d.host)?.engine;
    let (path, total, gzipped, mongo) = if engine == super::DbEngine::Mongodb {
        let (path, total, gzipped, kind) = checked_mongo_import_file(file)?;
        (path, total, gzipped, Some(kind))
    } else {
        let (path, total, gzipped) = checked_import_file(file, engine)?;
        (path, total, gzipped, None)
    };
    host::require_stopped(
        &host::running_of(inner, &users_of(inner, id)),
        "import into it",
    )?;
    let job = Job::start(id, DatabaseJobKind::Import, &path.to_string_lossy())?.told_to(inner);
    job.update(|j| j.total = Some(total));
    let (task_inner, number) = (inner.clone(), job.job);
    inner.rt.spawn(async move {
        let inner = task_inner;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (state, note) = import(&inner, &d, &path, gzipped, mongo.as_ref(), &job).await;
        let text = match state {
            DatabaseJobState::Done => format!("Imported {file_name} into the database {}", d.name),
            DatabaseJobState::Cancelled => {
                format!(
                    "Import of {file_name} into the database {} cancelled",
                    d.name
                )
            }
            _ => format!("Import of {file_name} into the database {} failed", d.name),
        };
        log_linked(&inner, &d.id, "database_import", &d.name, &text);
        job.finish(state, note);
        inner.emit(Event::DatabasesChanged);
    });
    inner.emit(Event::DatabasesChanged);
    Ok(number)
}

/// The import, start to end: how it ended, and what to say about it.
async fn import(
    inner: &Arc<Inner>,
    d: &Database,
    path: &Path,
    gzipped: bool,
    mongo: Option<&MongoFile>,
    job: &Job,
) -> (DatabaseJobState, Option<String>) {
    let lock = inner.dbs.host_lock(&d.host);
    let guard = lock.lock().await;
    let ended = import_locked(inner, d, path, gzipped, mongo, job).await;
    let _ = host::refresh_sizes(inner, &d.host).await;
    drop(guard);
    host::release(inner, &d.host);
    ended
}

async fn import_locked(
    inner: &Arc<Inner>,
    d: &Database,
    path: &Path,
    gzipped: bool,
    mongo: Option<&MongoFile>,
    job: &Job,
) -> (DatabaseJobState, Option<String>) {
    let failed = |e: Error| (DatabaseJobState::Failed, Some(e.to_string()));
    // Again, now no server can start in between.
    if let Err(e) = host::require_stopped(
        &host::running_of(inner, &users_of(inner, &d.id)),
        "import into it",
    ) {
        return failed(e);
    }
    job.step("Starting its host…");
    if let Err(e) = host::start_locked(inner, &d.host, &quiet).await {
        return failed(e);
    }
    let h = match host::host(inner, &d.host) {
        Ok(h) => h,
        Err(e) => return failed(e),
    };
    job.step("Backing up first…");
    let safety = match dumps::dump(
        inner,
        &h,
        false,
        Some(format!("Before importing into {}", d.name)),
    )
    .await
    {
        Ok(b) => b,
        Err(e) => return failed(e),
    };
    if job.cancelled() {
        return (DatabaseJobState::Cancelled, None);
    }
    job.step("Importing…");
    let ran = run_import(inner, &h, d, path, gzipped, mongo, job).await;
    let (state, why) = match ran {
        Ok(()) => return (DatabaseJobState::Done, None),
        Err(_) if job.cancelled() => (DatabaseJobState::Cancelled, None),
        Err(e) => (DatabaseJobState::Failed, Some(e.to_string())),
    };
    // Anything the file did is undone.
    job.step("Putting it back as it was…");
    let from = DumpSource::Host {
        backup: safety.name.clone(),
    };
    let back = dumps::put_back(inner, &h, d, &from).await;
    let note = match (why, back) {
        (None, Ok(())) => "The database is as it was before.".to_string(),
        (Some(why), Ok(())) => format!(
            "{}. The database is as it was before.",
            why.trim_end_matches('.')
        ),
        (why, Err(e)) => format!(
            "{}Putting the database back as it was failed too ({}). Restore the backup \
             \"Before importing into {}\" from its host's backups.",
            why.map(|w| format!("{}. ", w.trim_end_matches('.')))
                .unwrap_or_default(),
            e.to_string().trim_end_matches('.'),
            d.name
        ),
    };
    (state, Some(note))
}

/// Puts the file into the database: SQL run as its user, MongoDB's archive or JSON put in
/// by its tools as its user, or Valkey's snapshot in place of its data. An error when it
/// failed or was cancelled.
async fn run_import(
    inner: &Arc<Inner>,
    h: &DbHost,
    d: &Database,
    path: &Path,
    gzipped: bool,
    mongo: Option<&MongoFile>,
    job: &Job,
) -> Result<()> {
    match h.engine {
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres => {
            run_sql_import(inner, h, d, path, gzipped, None, job).await
        }
        DbEngine::Mongodb => {
            let kind = mongo.cloned().unwrap_or(MongoFile::Archive);
            run_sql_import(inner, h, d, path, gzipped, Some(&kind), job).await
        }
        DbEngine::Valkey => run_snapshot_import(inner, h, path, job).await,
    }
}

/// Valkey: the snapshot read through by Valkey's own check (as `nobody`), then put in
/// place of the host's data, which it restarts on. The caller holds the host's lock and
/// has dumped it.
async fn run_snapshot_import(inner: &Arc<Inner>, h: &DbHost, path: &Path, job: &Job) -> Result<()> {
    // Read once: what's checked is exactly what's loaded, whatever happens to the file
    // meanwhile. At most the host's memory (and a byte more, to tell it's bigger).
    let room = u64::from(h.memory_mb) * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(room + 1).read_to_end(&mut bytes))
        .map_err(Error::io("read", path))?;
    if bytes.len() as u64 > room {
        return Err(Error::InvalidState(format!(
            "The snapshot is bigger than {} has memory for ({} MB). Give it more memory in its \
             settings first.",
            h.name, h.memory_mb
        )));
    }
    if !engines::is_valkey_snapshot(&bytes) {
        return Err(Error::InvalidState(format!(
            "{} isn't a Valkey or Redis snapshot any more.",
            path.display()
        )));
    }
    let docker = docker::connect().await?;
    let name = host::docker_name(&inner.paths, &h.id);
    let counted = Counted {
        inner: std::io::Cursor::new(bytes.as_slice()),
        job: job.clone(),
        done: 0,
        shown: 0,
    };
    let (cmd, mut sink) = (engines::check_snapshot_command(), std::io::sink());
    let check = db::exec_as(
        &docker,
        &name,
        Some(engines::UNPRIVILEGED_USER),
        &cmd,
        Input::Reader(Box::new(counted)),
        Output::Writer(&mut sink),
    );
    match run_until_cancelled(job, check).await {
        Some(Ok(out)) if out.ok() => {}
        Some(Ok(out)) => {
            let why = out
                .stderr
                .lines()
                .find(|l| l.contains("ERROR") || l.contains("error"))
                .or(out.stderr.lines().last())
                .unwrap_or("it can't be read")
                .trim()
                .to_string();
            return Err(Error::InvalidState(format!(
                "Valkey can't load that snapshot ({why}), so nothing was changed"
            )));
        }
        Some(Err(e)) => return Err(e),
        None => return Err(Error::Other("cancelled".into())),
    }
    job.step("Loading it…");
    let users = host::file_users(inner, h)?;
    // Loaded in place of its append-only file at the start.
    let files = [
        (engines::VALKEY_DUMP_FILE, bytes.as_slice()),
        (engines::VALKEY_LOAD_MARK, &[][..]),
    ];
    host::restart_with(inner, h, &users, &files).await
}

/// Streams the file into the database as its user (MongoDB's with `mongorestore`, or
/// `mongoimport` for a collection's JSON). An error when it failed or was cancelled (then
/// every connection of the user is ended).
async fn run_sql_import(
    inner: &Arc<Inner>,
    h: &DbHost,
    d: &Database,
    path: &Path,
    gzipped: bool,
    mongo: Option<&MongoFile>,
    job: &Job,
) -> Result<()> {
    let password = secrets::require(&inner.paths, &password_key(&d.id))?;
    let docker = docker::connect().await?;
    let name = host::docker_name(&inner.paths, &h.id);
    let options = engines::user_options(h.engine, &d.user, &password);
    let options_file = engines::user_options_file(h.engine, &d.user);
    // The file runs as `nobody`, which can't read the admin's sign-in files: its sign-in
    // file goes in a folder of its own (made by it, so only it can read it).
    let nobody = Some(engines::UNPRIVILEGED_USER);
    let made = db::exec_as(
        &docker,
        &name,
        nobody,
        &engines::job_folder_command(&options_file),
        Input::Bytes(options.as_bytes()),
        Output::Keep,
    )
    .await?;
    let folder = made.stdout_text();
    if !made.ok() || !folder.starts_with("/tmp/raptr-job.") {
        return Err(Error::Other(format!(
            "couldn't get the import ready: {}",
            made.stderr
        )));
    }
    let result = async {
        let file = std::fs::File::open(path).map_err(Error::io("open", path))?;
        let counted = Counted {
            inner: file,
            job: job.clone(),
            done: 0,
            shown: 0,
        };
        let input: Box<dyn Read + Send> = if gzipped {
            Box::new(BufReader::new(GzDecoder::new(BufReader::new(counted))))
        } else {
            Box::new(BufReader::new(counted))
        };
        let options_path = format!("{folder}/{options_file}");
        let cmd = match mongo {
            Some(MongoFile::Json { collection }) => engines::mongo_json_import_command(
                &d.name,
                collection,
                &d.user,
                &options_path,
                json_array(path, gzipped)?,
            ),
            _ => engines::import_command(h.engine, &d.name, &d.user, &options_path),
        };
        let mut sink = std::io::sink();
        let run = db::exec_as(
            &docker,
            &name,
            nobody,
            &cmd,
            Input::Reader(input),
            Output::Writer(&mut sink),
        );
        match run_until_cancelled(job, run).await {
            Some(Ok(out)) if out.ok() => Ok(()),
            Some(Ok(out)) => Err(Error::Other(host::hidden(&out.stderr, &[&password]))),
            Some(Err(e)) => Err(e),
            None => {
                // Whatever it was running stops now.
                let kill = engines::kill_user_sql(h.engine, &d.user);
                let killed = host::admin_sql(inner, h, &kill, &[]).await;
                // MySQL's printed the KILLs to run.
                if let (DbEngine::Mysql, Ok(kills)) = (h.engine, &killed)
                    && !kills.trim().is_empty()
                {
                    host::admin_kills(inner, h, kills).await;
                }
                Err(Error::Other("cancelled".into()))
            }
        }
    }
    .await;
    let rm = vec!["rm".to_string(), "-rf".to_string(), folder];
    let _ = db::exec_as(&docker, &name, nobody, &rm, Input::None, Output::Keep).await;
    result
}

// Export --------------------------------------------------------------------------------

/// Starts exporting the database `id` to `to` (a folder or a new `.sql.gz` file). Its
/// job's number.
pub(crate) fn start_export(inner: &Arc<Inner>, id: &str, to: &str) -> Result<u64> {
    let d = database(inner, id)?;
    let engine = host::host(inner, &d.host)?.engine;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let dest = export_target(&d.name, to, &stamp, engines::export_extension(engine))?;
    let job = Job::start(id, DatabaseJobKind::Export, &dest.to_string_lossy())?.told_to(inner);
    let (task_inner, number) = (inner.clone(), job.job);
    inner.rt.spawn(async move {
        let inner = task_inner;
        let lock = inner.dbs.host_lock(&d.host);
        let guard = lock.lock().await;
        let ended = export(&inner, &d, &dest, &job).await;
        drop(guard);
        host::release(&inner, &d.host);
        let (state, note) = match ended {
            Ok(()) => (DatabaseJobState::Done, None),
            Err(_) if job.cancelled() => (DatabaseJobState::Cancelled, None),
            Err(e) => (DatabaseJobState::Failed, Some(e.to_string())),
        };
        job.finish(state, note);
        inner.emit(Event::DatabasesChanged);
    });
    inner.emit(Event::DatabasesChanged);
    Ok(number)
}

/// Writes `<dest>.part`, then moves it to `dest`; nothing is left behind otherwise.
async fn export(inner: &Arc<Inner>, d: &Database, dest: &Path, job: &Job) -> Result<()> {
    job.step("Starting its host…");
    host::start_locked(inner, &d.host, &quiet).await?;
    let h = host::host(inner, &d.host)?;
    job.step("Exporting…");
    let part = PathBuf::from(format!("{}.part", dest.display()));
    let result = export_to(inner, &h, d, &part, job).await;
    match result {
        Ok(()) => std::fs::rename(&part, dest).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            Error::io("move", dest)(e)
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

async fn export_to(
    inner: &Arc<Inner>,
    h: &DbHost,
    d: &Database,
    part: &Path,
    job: &Job,
) -> Result<()> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(part)
        .map_err(Error::io("create", part))?;
    let counted = CountedWriter {
        inner: std::io::BufWriter::new(file),
        job: job.clone(),
        done: 0,
        shown: 0,
    };
    let docker = docker::connect().await?;
    let name = host::docker_name(&inner.paths, &h.id);
    // Valkey's runs as its user (from `nobody`), signed in with its password on stdin.
    let users = host::file_users(inner, h)?;
    let auth = users.first().map(|(u, p)| (u.as_str(), p.as_str()));
    let run = engines::export_run(h.engine, &d.name, auth);
    let hide: Vec<&str> = run.input.iter().map(|t| t.trim()).collect();
    let user = run.unprivileged.then_some(engines::UNPRIVILEGED_USER);
    let input = || match &run.input {
        Some(text) => Input::Bytes(text.as_bytes()),
        None => Input::None,
    };
    let check = |ran: Option<Result<db::ExecOutput>>| match ran {
        Some(Ok(out)) if out.ok() => Ok(()),
        Some(Ok(out)) => Err(Error::Other(host::hidden(&out.stderr, &hide))),
        Some(Err(e)) => Err(e),
        None => Err(Error::Other("cancelled".into())),
    };
    let counted = if engines::export_gzipped(h.engine) {
        let mut gz = GzEncoder::new(counted, Compression::default());
        let ran = {
            let out = db::exec_as(
                &docker,
                &name,
                user,
                &run.cmd,
                input(),
                Output::Writer(&mut gz),
            );
            run_until_cancelled(job, out).await
        };
        check(ran)?;
        gz.finish().map_err(Error::io("write", part))?
    } else {
        let mut counted = counted;
        let ran = {
            let out = db::exec_as(
                &docker,
                &name,
                user,
                &run.cmd,
                input(),
                Output::Writer(&mut counted),
            );
            run_until_cancelled(job, out).await
        };
        check(ran)?;
        counted
    };
    let done = counted.done;
    job.update(|j| j.done = done);
    counted
        .inner
        .into_inner()
        .map_err(|e| e.into_error())
        .and_then(|f| f.sync_all())
        .map_err(Error::io("write", part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_files_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("a.sql");
        std::fs::write(&plain, "SELECT 1;").unwrap();
        let gz = dir.path().join("b.sql.gz");
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"SELECT 1;").unwrap();
        std::fs::write(&gz, enc.finish().unwrap()).unwrap();
        let other = dir.path().join("c.zip");
        std::fs::write(&other, "x").unwrap();

        let m = DbEngine::Mariadb;
        let (_, size, gzipped) = checked_import_file(&plain.to_string_lossy(), m).unwrap();
        assert_eq!((size, gzipped), (9, false));
        assert!(checked_import_file(&gz.to_string_lossy(), m).unwrap().2);
        assert!(checked_import_file(&other.to_string_lossy(), m).is_err());
        assert!(checked_import_file("a.sql", m).is_err());
        let missing = dir.path().join("missing.sql");
        assert!(checked_import_file(&missing.to_string_lossy(), m).is_err());

        // Valkey's: .rdb files that start as a snapshot does.
        let v = DbEngine::Valkey;
        let rdb = dir.path().join("cache.rdb");
        std::fs::write(&rdb, b"REDIS0011\xfa\x09redis-ver").unwrap();
        assert!(!checked_import_file(&rdb.to_string_lossy(), v).unwrap().2);
        assert!(checked_import_file(&plain.to_string_lossy(), v).is_err());
        assert!(checked_import_file(&rdb.to_string_lossy(), m).is_err());
        let fake = dir.path().join("fake.rdb");
        std::fs::write(&fake, "SELECT 1;").unwrap();
        let e = checked_import_file(&fake.to_string_lossy(), v).unwrap_err();
        assert!(
            e.to_string().contains("isn't a Valkey or Redis snapshot"),
            "{e}"
        );
    }

    #[test]
    fn mongodb_import_files_are_archives_or_a_collections_json() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, body: &[u8]| {
            let p = dir.path().join(name);
            std::fs::write(&p, body).unwrap();
            p.to_string_lossy().into_owned()
        };
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"\x6d\xe2\x99\x81").unwrap();
        let gz = enc.finish().unwrap();
        let (_, _, gzipped, kind) =
            checked_mongo_import_file(&file("shop.archive.gz", &gz)).unwrap();
        assert!(gzipped && kind == MongoFile::Archive);
        let (_, _, gzipped, kind) =
            checked_mongo_import_file(&file("shop.archive", b"\x6d\xe2\x99\x81")).unwrap();
        assert!(!gzipped && kind == MongoFile::Archive);
        let players = file("Players.json", b"  [{\"_id\": 1}]");
        let (path, _, gzipped, kind) = checked_mongo_import_file(&players).unwrap();
        assert_eq!(
            kind,
            MongoFile::Json {
                collection: "Players".into()
            }
        );
        assert!(json_array(&path, gzipped).unwrap());
        let lines = file("bans.json", b"{\"_id\": 1}\n{\"_id\": 2}\n");
        assert!(!json_array(Path::new(&lines), false).unwrap());
        // Names whose lowercase is another length: cut on the name itself.
        for (named, collection) in [
            ("\u{212a}.json", "\u{212a}"),
            ("\u{130}x.json", "\u{130}x"),
            ("\u{130}x.JSON.GZ", "\u{130}x"),
            ("Players.Json", "Players"),
        ] {
            let (_, _, _, kind) = checked_mongo_import_file(&file(named, b"[]")).unwrap();
            assert_eq!(
                kind,
                MongoFile::Json {
                    collection: collection.into()
                },
                "{named}"
            );
        }
        assert_eq!(strip_suffix_ignoring_case("é", ".json"), None);
        assert_eq!(strip_suffix_ignoring_case("a\u{130}", "\u{130}"), Some("a"));
        for bad in ["dump.sql", "system.users.json", "notes.txt"] {
            assert!(
                checked_mongo_import_file(&file(bad, b"x")).is_err(),
                "{bad}"
            );
        }
        assert!(checked_mongo_import_file("shop.archive").is_err());
        let folder = dir.path().to_string_lossy().into_owned();
        let out = export_target("shop", &folder, "2026-12-12_10-00-00", ".archive.gz").unwrap();
        assert_eq!(out, dir.path().join("shop-2026-12-12_10-00-00.archive.gz"));
        let wrong = dir.path().join("mine.sql.gz");
        assert!(export_target("shop", &wrong.to_string_lossy(), "x", ".archive.gz").is_err());
    }

    #[test]
    fn exports_never_replace_anything() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_string_lossy().into_owned();
        let ext = ".sql.gz";
        let first = export_target("lp", &folder, "2026-12-12_10-00-00", ext).unwrap();
        assert_eq!(first, dir.path().join("lp-2026-12-12_10-00-00.sql.gz"));
        std::fs::write(&first, "x").unwrap();
        let second = export_target("lp", &folder, "2026-12-12_10-00-00", ext).unwrap();
        assert_eq!(second, dir.path().join("lp-2026-12-12_10-00-00 (2).sql.gz"));
        // A file of its own name: new, and .sql.gz.
        let named = dir.path().join("mine.sql.gz");
        assert_eq!(
            export_target("lp", &named.to_string_lossy(), "x", ext).unwrap(),
            named
        );
        assert!(export_target("lp", &first.to_string_lossy(), "x", ext).is_err());
        let wrong = dir.path().join("mine.txt");
        assert!(export_target("lp", &wrong.to_string_lossy(), "x", ext).is_err());
        assert!(export_target("lp", "relative", "x", ext).is_err());
        let nowhere = dir.path().join("no/such/dir/x.sql.gz");
        assert!(export_target("lp", &nowhere.to_string_lossy(), "x", ext).is_err());
        // Valkey's are .rdb files.
        assert_eq!(
            export_target("cache", &folder, "s", ".rdb").unwrap(),
            dir.path().join("cache-s.rdb")
        );
        let rdb = dir.path().join("mine.rdb");
        assert!(export_target("cache", &rdb.to_string_lossy(), "s", ".rdb").is_ok());
        assert!(export_target("cache", &named.to_string_lossy(), "s", ".rdb").is_err());
    }
}

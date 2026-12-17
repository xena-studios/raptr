//! "Export server": the server's folder and its settings as one `.zip` that
//! [`Core::import_server`] takes on another computer (the settings go last, as
//! `raptr.toml`). Files are streamed into the zip one buffer at a time, so a server of
//! any size takes the same memory, and the zip is written beside its destination and
//! renamed into place when it's whole.
//!
//! A running server's files change while they're copied: a game that can pause saving
//! (Minecraft's `save-off` and `save-all flush`, its recipe's backup commands) keeps
//! running with saving paused, as for a backup; any other must be stopped first.

use std::fs::File;
use std::future::Future;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::storage::files::transfers::{self, TransferKind};
use crate::storage::{backup, store};
use crate::{Error, Result};

use super::{Core, Inner};

/// Folders a Minecraft Java server rebuilds by itself, left out of an export: the
/// vanilla jar Paper patches (`cache`), Fabric's remapped jars and Paper's remapped
/// plugins. Relative to the server's folder.
const MINECRAFT_CACHES: &[&str] = &["cache", ".fabric", "plugins/.paper-remapped"];

/// Kinds of file that are compressed already: stored as they are, which is as small
/// and much faster.
const PACKED: &[&str] = &[
    "jar", "zip", "gz", "tgz", "xz", "zst", "bz2", "7z", "rar", "mrpack", "png", "jpg", "jpeg",
    "webp", "ogg", "mp3", "mp4",
];

const STOP_FIRST: &str = "Stop the server before exporting it: its files change while it runs.";

/// Whether server `id` can be exported now, so a job that couldn't start isn't made.
fn check_exportable(inner: &Inner, id: &str) -> Result<()> {
    inner.check_not_busy(id)?;
    let state = inner.state(id)?;
    if !state.can_kill() {
        return Ok(());
    }
    let can_pause = state.accepts_commands()
        && inner.process(id).is_some()
        && inner
            .config(id)
            .ok()
            .and_then(|c| inner.recipe(&c.recipe))
            .is_some_and(|r| r.backup.is_some());
    if can_pause {
        Ok(())
    } else {
        Err(Error::InvalidState(STOP_FIRST.into()))
    }
}

/// How often progress is reported, at most.
const TICK: Duration = Duration::from_millis(250);

/// The name an export gets: the server's name, made safe for a file name.
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if clean.is_empty() {
        "server.zip".into()
    } else {
        format!("{clean}.zip")
    }
}

/// Whether `rel` (a path in the server's folder, with `/`) stays out of an export.
fn left_out(rel: &str, caches: &[&str]) -> bool {
    let top = rel.split('/').next().unwrap_or(rel);
    if !rel.contains('/') && backup::SKIP.contains(&top) {
        return true;
    }
    let name = rel.rsplit('/').next().unwrap_or(rel);
    // Minecraft's world lock, and half-written files of Raptr's own.
    if name == "session.lock" || name.ends_with(".raptr-upload") || name.ends_with(".part") {
        return true;
    }
    caches
        .iter()
        .any(|c| rel == *c || rel.strip_prefix(c).is_some_and(|r| r.starts_with('/')))
}

/// What an export has done so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// Writes the zip: `source`'s files (less what [`left_out`] says), then `settings` as
/// `raptr.toml`. Returns its size. Stops, leaving nothing, when `cancel` is set.
pub(crate) fn write_zip(
    source: &Path,
    dest: &Path,
    settings: &str,
    caches: &[&str],
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress, &str),
) -> Result<u64> {
    // What to copy and how much it is, first, so progress can say how far it's got.
    let mut entries = Vec::new();
    let mut total = 0u64;
    let mut walk = walkdir::WalkDir::new(source)
        .min_depth(1)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter();
    while let Some(entry) = walk.next() {
        let entry =
            entry.map_err(|e| Error::Other(format!("couldn't read the server's files: {e}")))?;
        let rel = entry
            .path()
            .strip_prefix(source)
            .expect("walkdir stays under source")
            .to_string_lossy()
            .replace('\\', "/");
        if left_out(&rel, caches) {
            if entry.file_type().is_dir() {
                walk.skip_current_dir();
            }
            continue;
        }
        let kind = entry.file_type();
        // Links are left out: they could point anywhere.
        if kind.is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
            entries.push((rel, entry.into_path(), false));
        } else if kind.is_dir() {
            entries.push((rel, entry.into_path(), true));
        }
    }

    let folder = dest.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(Error::io("create folder", folder))?;
    let part = folder.join(format!(
        ".{}.{}.part",
        dest.file_name().unwrap_or_default().to_string_lossy(),
        crate::storage::files::unique_suffix()
    ));
    let written = (|| -> Result<u64> {
        let file = File::create(&part).map_err(Error::io("create", &part))?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::with_capacity(1 << 20, file));
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        let stored = deflated.compression_method(zip::CompressionMethod::Stored);
        let zip_error =
            |e: zip::result::ZipError| Error::Other(format!("couldn't write the zip: {e}"));
        let mut buf = vec![0u8; 256 * 1024];
        let mut done = 0u64;
        let mut told = Instant::now();
        progress(Progress { done, total }, "");
        for (rel, path, dir) in &entries {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::InvalidState("Cancelled.".into()));
            }
            if *dir {
                zip.add_directory(format!("{rel}/"), deflated)
                    .map_err(zip_error)?;
                continue;
            }
            // A file the server removed since the list was made is simply left out.
            let mut f = match File::open(path) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::io("read", path)(e)),
            };
            let ext = rel.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
            let options = if ext.is_some_and(|e| PACKED.contains(&e.as_str())) {
                stored
            } else {
                deflated
            };
            // Start scripts and the Bedrock server stay runnable.
            #[cfg(unix)]
            let options = match f.metadata() {
                Ok(meta) => {
                    use std::os::unix::fs::PermissionsExt as _;
                    options.unix_permissions(meta.permissions().mode() & 0o777)
                }
                Err(_) => options,
            };
            zip.start_file(rel.as_str(), options).map_err(zip_error)?;
            loop {
                let n = f.read(&mut buf).map_err(Error::io("read", path))?;
                if n == 0 {
                    break;
                }
                zip.write_all(&buf[..n])
                    .map_err(Error::io("write", &part))?;
                done += n as u64;
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::InvalidState("Cancelled.".into()));
                }
                if told.elapsed() >= TICK {
                    told = Instant::now();
                    progress(
                        Progress {
                            done,
                            total: total.max(done),
                        },
                        rel,
                    );
                }
            }
        }
        // The settings last: an import reads the last `raptr.toml`.
        zip.start_file(store::CONFIG_FILE, deflated)
            .map_err(zip_error)?;
        zip.write_all(settings.as_bytes())
            .map_err(Error::io("write", &part))?;
        let mut out = zip.finish().map_err(zip_error)?;
        out.flush().map_err(Error::io("write", &part))?;
        let file = out
            .into_inner()
            .map_err(|e| Error::io("write", &part)(e.into_error()))?;
        file.sync_all().map_err(Error::io("write", &part))?;
        let size = file.metadata().map_err(Error::io("write", &part))?.len();
        progress(
            Progress {
                done: total.max(done),
                total: total.max(done),
            },
            "",
        );
        Ok(size)
    })();
    let size = match written {
        Ok(size) => size,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    std::fs::rename(&part, dest).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        Error::io("move", dest)(e)
    })?;
    Ok(size)
}

/// Exports server `id` to `dest`, reporting to `job` when there is one. Returns the
/// zip's size.
async fn export(
    inner: Arc<Inner>,
    id: String,
    dest: PathBuf,
    job: Option<transfers::Job>,
) -> Result<u64> {
    let config = inner.config(&id)?;
    let recipe = inner.recipe(&config.recipe);
    let state = inner.state(&id)?;
    let process = inner.process(&id).filter(|_| state.accepts_commands());
    let pause = recipe
        .as_ref()
        .and_then(|r| r.backup.clone())
        .filter(|_| process.is_some());
    if state.can_kill() && pause.is_none() {
        return Err(Error::InvalidState(STOP_FIRST.into()));
    }
    // A stopped server stays stopped while it's copied; a running one is held by the
    // busy state, so nothing else (an update, a restore) starts meanwhile.
    if state.can_kill() {
        inner.set_busy(&id, Some("Exporting…".into()))?;
    } else {
        inner.claim_stopped(&id, "Exporting…", STOP_FIRST)?;
    }
    let caches: &'static [&'static str] =
        if recipe.as_ref().is_some_and(super::tools::is_minecraft_java) {
            MINECRAFT_CACHES
        } else {
            &[]
        };
    if let (Some(process), Some(pause)) = (&process, &pause) {
        inner.say(
            &id,
            "Exporting: saving is paused while the files are copied.".into(),
        );
        let mut lines = process.lines.subscribe();
        for command in &pause.pause {
            let _ = process.stdin.send(command.clone());
        }
        if let Some(wait_for) = &pause.wait_for {
            let wait = async {
                while let Ok(line) = lines.recv().await {
                    if line.contains(wait_for.as_str()) {
                        break;
                    }
                }
            };
            if tokio::time::timeout(Duration::from_secs(30), wait)
                .await
                .is_err()
            {
                inner.say(
                    &id,
                    "The server didn't confirm it saved; exporting anyway.".into(),
                );
            }
        }
    }

    let result = async {
        let settings = store::to_text(&config)?;
        let source = inner.paths.server(&id);
        let target = dest.clone();
        let job2 = job.clone();
        tokio::task::spawn_blocking(move || {
            let never = AtomicBool::new(false);
            let cancel = job2.as_ref().map_or(&never, |j| j.cancel_flag());
            write_zip(
                &source,
                &target,
                &settings,
                caches,
                cancel,
                &|p, current| {
                    if let Some(job) = &job2 {
                        job.update(|t| {
                            t.done = p.done;
                            t.total = Some(p.total);
                            t.current = (!current.is_empty()).then(|| current.to_string());
                        });
                    }
                },
            )
        })
        .await
        .map_err(|e| Error::Other(format!("export task failed: {e}")))?
    }
    .await;

    if let (Some(process), Some(pause)) = (&process, &pause) {
        for command in &pause.resume {
            let _ = process.stdin.send(command.clone());
        }
    }
    let _ = inner.set_busy(&id, None);
    match &result {
        Ok(size) => {
            let size = backup::human_size(*size);
            inner.say(&id, format!("Exported the server ({size})."));
            inner.log(
                &id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Files,
                    format!("Exported the server ({size})"),
                )
                .event("exported"),
            );
        }
        Err(e) => inner.say(&id, format!("The export didn't finish: {e}")),
    }
    result
}

impl Core {
    /// Saves a server, settings and all, as one `.zip` another Raptr can import. A
    /// running Minecraft server keeps running with saving paused; any other running
    /// server must be stopped first. Returns the zip's size.
    pub fn export_server(
        &self,
        id: &str,
        dest: &Path,
    ) -> impl Future<Output = Result<u64>> + 'static {
        let (inner, id, dest) = (self.inner.clone(), id.to_string(), dest.to_path_buf());
        self.spawn(export(inner, id, dest, None))
    }

    /// [`Core::export_server`] in the background, as a transfer: follow it with
    /// [`Core::transfers`] (`done` and `total` in bytes), stop it with
    /// [`Core::cancel_transfer`]. `reference` is what the finished transfer's `path`
    /// says (where it went, or how to download it); a `staged` one that fails is
    /// removed with its folder. Returns its job.
    pub fn start_export(
        &self,
        id: &str,
        dest: PathBuf,
        reference: String,
        staged: bool,
    ) -> Result<u64> {
        let config = self.inner.config(id)?;
        check_exportable(&self.inner, id)?;
        let label = file_name(&config.name);
        let job = transfers::Job::start(id, TransferKind::Export, &label, "");
        let number = job.job;
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.runtime
            .spawn(crate::storage::activity::keep_actor(async move {
                match export(inner, id, dest.clone(), Some(job.clone())).await {
                    Ok(_) => {
                        job.update(|t| t.path = Some(reference));
                        job.finish(None);
                    }
                    Err(e) => {
                        // A staged export that failed is of no use to anyone.
                        if staged && let Some(folder) = dest.parent() {
                            let _ = std::fs::remove_dir_all(folder);
                        }
                        job.finish(Some(e.to_string()));
                    }
                }
            }));
        Ok(number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_for_a_file() {
        assert_eq!(file_name("Survival SMP"), "Survival SMP.zip");
        assert_eq!(file_name("a/b\\c:d"), "a-b-c-d.zip");
        assert_eq!(file_name("  .. "), "server.zip");
    }

    #[test]
    fn caches_and_raptrs_own_files_stay_out() {
        let caches = MINECRAFT_CACHES;
        for rel in [
            "raptr.toml",
            "raptr.pid",
            "cache",
            "cache/mojang_1.21.4.jar",
            ".fabric/remapped",
            "plugins/.paper-remapped/x.jar",
            "world/session.lock",
            "x.jar.part",
        ] {
            assert!(left_out(rel, caches), "{rel}");
        }
        for rel in [
            "world/level.dat",
            "plugins/x.jar",
            "cached.txt",
            "config/raptr.toml",
            "server.properties",
        ] {
            assert!(!left_out(rel, caches), "{rel}");
        }
        assert!(!left_out("cache/x", &[]), "only Minecraft's caches");
    }

    #[test]
    fn a_zip_streams_files_then_the_settings_and_can_be_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("server");
        std::fs::create_dir_all(source.join("world/region")).unwrap();
        std::fs::create_dir_all(source.join("cache")).unwrap();
        std::fs::create_dir_all(source.join("empty")).unwrap();
        std::fs::write(source.join("world/level.dat"), vec![7u8; 600_000]).unwrap();
        std::fs::write(source.join("server.jar"), b"jar").unwrap();
        std::fs::write(source.join("cache/big.jar"), b"cache").unwrap();
        std::fs::write(source.join("raptr.toml"), "not this one").unwrap();
        let dest = dir.path().join("out/smp.zip");
        let seen = std::sync::Mutex::new(Vec::new());
        let size = write_zip(
            &source,
            &dest,
            "id = \"smp\"\n",
            MINECRAFT_CACHES,
            &AtomicBool::new(false),
            &|p, _| seen.lock().unwrap().push(p),
        )
        .unwrap();
        assert_eq!(size, std::fs::metadata(&dest).unwrap().len());
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.last().unwrap().done, 600_003);
        assert_eq!(seen.last().unwrap().total, 600_003);

        let mut zip = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        assert!(names.contains(&"world/level.dat".to_string()), "{names:?}");
        assert!(names.contains(&"empty/".to_string()), "{names:?}");
        assert!(!names.iter().any(|n| n.starts_with("cache")), "{names:?}");
        assert_eq!(names.last().unwrap(), "raptr.toml", "settings last");
        assert_eq!(names.iter().filter(|n| *n == "raptr.toml").count(), 1);
        let mut settings = String::new();
        zip.by_name("raptr.toml")
            .unwrap()
            .read_to_string(&mut settings)
            .unwrap();
        assert_eq!(settings, "id = \"smp\"\n");
        assert_eq!(
            zip.by_name("server.jar").unwrap().compression(),
            zip::CompressionMethod::Stored
        );
        // Nothing half-written is left beside it.
        assert_eq!(
            std::fs::read_dir(dest.parent().unwrap()).unwrap().count(),
            1
        );

        // Cancelled: no zip, and nothing left over.
        let again = dir.path().join("out/again.zip");
        let err =
            write_zip(&source, &again, "", &[], &AtomicBool::new(true), &|_, _| {}).unwrap_err();
        assert!(err.to_string().contains("Cancelled"));
        assert!(!again.exists());
        assert_eq!(
            std::fs::read_dir(dest.parent().unwrap()).unwrap().count(),
            1
        );
    }
}

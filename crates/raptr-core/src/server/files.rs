//! A server's files, the trash, importing and exporting servers, and backups.

use std::future::Future;
use std::path::{Path, PathBuf};

use crate::storage::backup::{self, BackupInfo};
use crate::storage::files::{sftp, transfers};
use crate::storage::{files, store, trash};
use crate::{Error, Event, Result, ServerConfig, ServerState};

use super::{Core, Entry, blocking, lock};

impl Core {
    /// A folder in the server's files ("" is the top).
    pub fn list_files(&self, id: &str, rel: &str) -> Result<Vec<files::FileEntry>> {
        files::list(&self.inner.paths, id, rel)
    }

    /// A file as text (empty and marked binary if it isn't text) or as base64.
    pub fn read_file(&self, id: &str, rel: &str, as_base64: bool) -> Result<files::FileRead> {
        files::read(&self.inner.paths, id, rel, as_base64)
    }

    /// Saves a text file; with `expected_modified`, only if it hasn't changed since.
    /// Returns when it changed now.
    pub fn write_file(
        &self,
        id: &str,
        rel: &str,
        text: &str,
        expected_modified: Option<&str>,
    ) -> Result<Option<chrono::DateTime<chrono::Local>>> {
        files::write_unless_changed(&self.inner.paths, id, rel, text, expected_modified)
    }

    /// Copies files and folders out of the server into a folder on this computer.
    /// Returns where they went.
    pub fn export_files(
        &self,
        id: &str,
        rels: Vec<String>,
        dest: PathBuf,
    ) -> impl Future<Output = Result<Vec<PathBuf>>> + 'static {
        let (paths, id) = (self.inner.paths.clone(), id.to_string());
        self.spawn(blocking(move || files::export(&paths, &id, &rels, &dest)))
    }

    /// A server's transfers (downloads from links, SFTP imports), newest first.
    pub fn transfers(&self, id: &str) -> Vec<transfers::Transfer> {
        transfers::list(id)
    }

    /// Asks a running transfer to stop. False if it isn't running.
    pub fn cancel_transfer(&self, id: &str, job: u64) -> bool {
        transfers::cancel(id, job)
    }

    /// Starts downloading a file from a public http(s) address into a folder of the
    /// server's files, in the background. `name` defaults to the address's last part;
    /// a taken name gets "(2)". Follow it with [`Core::transfers`]. Returns its job.
    pub fn start_download(
        &self,
        id: &str,
        dir: &str,
        url: &str,
        name: Option<String>,
    ) -> Result<u64> {
        self.inner.config(id)?;
        let url = url.trim().to_string();
        // What can be checked without the network fails at once, not as a job.
        let parsed = files::check_download_url(&url)?;
        files::download_name(&parsed, name.as_deref())?;
        if !files::resolve(&self.inner.paths, id, dir)?.is_dir() {
            return Err(Error::InvalidState("Download into a folder.".into()));
        }
        let job = transfers::Job::start(id, transfers::TransferKind::Link, &url, dir);
        let number = job.job;
        let (inner, id, dir) = (self.inner.clone(), id.to_string(), dir.to_string());
        self.runtime
            .spawn(crate::storage::activity::keep_actor(async move {
                let progress = {
                    let job = job.clone();
                    move |p: files::UrlDownloadProgress| {
                        job.update(|t| {
                            t.done = p.done;
                            t.total = p.total;
                            t.current = Some(p.name);
                        })
                    }
                };
                let result = files::download_url(
                    std::time::Duration::from_secs(15),
                    &inner.paths,
                    &id,
                    &dir,
                    &url,
                    name.as_deref(),
                    job.cancel_flag(),
                    &progress,
                )
                .await;
                match result {
                    Ok(rel) => {
                        job.update(|t| t.path = Some(rel.clone()));
                        job.finish(None);
                        let host = parsed.host_str().unwrap_or_default();
                        inner.log(
                            &id,
                            crate::storage::activity::Event::new(
                                crate::storage::activity::Kind::Files,
                                format!("Downloaded {rel} from {host}"),
                            )
                            .event("download")
                            .subject(rel.as_str()),
                        );
                    }
                    Err(e) => job.finish(Some(e.to_string())),
                }
            }));
        Ok(number)
    }

    /// The key an SFTP server shows, to check with the person before connecting.
    pub fn sftp_host_key(
        &self,
        host: &str,
        port: u16,
        public_only: bool,
    ) -> impl Future<Output = Result<sftp::HostKey>> + 'static {
        let host = host.to_string();
        self.spawn(async move { sftp::host_key(&host, port, public_only).await })
    }

    /// Starts copying `remote_path` (a file or folder) from another computer over SFTP
    /// into a folder of the server's files, in the background. The server's key must
    /// match `fingerprint`; files already there are left alone. Returns its job.
    pub fn start_sftp_import(
        &self,
        id: &str,
        dir: &str,
        login: sftp::Login,
        remote_path: &str,
        fingerprint: &str,
    ) -> Result<u64> {
        self.inner.config(id)?;
        login.check()?;
        let remote_path = remote_path.trim().to_string();
        if remote_path.is_empty() {
            return Err(Error::InvalidState("Enter the path to copy from.".into()));
        }
        if fingerprint.trim().is_empty() {
            return Err(Error::InvalidState("Check the server's key first.".into()));
        }
        if !files::resolve(&self.inner.paths, id, dir)?.is_dir() {
            return Err(Error::InvalidState("Import into a folder.".into()));
        }
        let label = login.label(&remote_path);
        let job = transfers::Job::start(id, transfers::TransferKind::Sftp, &label, dir);
        let number = job.job;
        let (inner, id, dir, fingerprint) = (
            self.inner.clone(),
            id.to_string(),
            dir.to_string(),
            fingerprint.to_string(),
        );
        self.runtime
            .spawn(crate::storage::activity::keep_actor(async move {
                let result = sftp::import(
                    &inner.paths,
                    &id,
                    &dir,
                    &login,
                    &remote_path,
                    &fingerprint,
                    &job,
                )
                .await;
                match result {
                    Ok(done) => {
                        job.finish(None);
                        let host = login.host.trim();
                        let text = match done.files {
                            1 => format!("Imported 1 file from {host} over SFTP"),
                            n => format!("Imported {n} files from {host} over SFTP"),
                        };
                        inner.log(
                            &id,
                            crate::storage::activity::Event::new(
                                crate::storage::activity::Kind::Files,
                                text,
                            )
                            .event("import"),
                        );
                    }
                    Err(e) => job.finish(Some(e.to_string())),
                }
            }));
        Ok(number)
    }

    /// The real path of something in the server's folder (for "Show in Finder").
    pub fn file_path(&self, id: &str, rel: &str) -> Result<PathBuf> {
        files::resolve(&self.inner.paths, id, rel)
    }

    pub fn create_folder(&self, id: &str, dir: &str, name: &str) -> Result<String> {
        files::create_folder(&self.inner.paths, id, dir, name)
    }

    pub fn create_file(&self, id: &str, dir: &str, name: &str) -> Result<String> {
        files::create_file(&self.inner.paths, id, dir, name)
    }

    pub fn rename_file(&self, id: &str, rel: &str, new_name: &str) -> Result<String> {
        files::rename(&self.inner.paths, id, rel, new_name)
    }

    pub fn move_files(&self, id: &str, rels: &[String], dest_dir: &str) -> Result<usize> {
        files::move_into(&self.inner.paths, id, rels, dest_dir)
    }

    /// Moves files to the server's trash, where they stay for 7 days.
    pub fn trash_files(&self, id: &str, rels: &[String]) -> Result<Vec<trash::TrashEntry>> {
        let entries = trash::delete(&self.inner.paths, id, rels)?;
        let what = match entries.as_slice() {
            [one] => one.path.clone(),
            many => format!("{} items", many.len()),
        };
        let mut event = crate::storage::activity::Event::new(
            crate::storage::activity::Kind::Files,
            format!("Moved {what} to the trash"),
        )
        .event("delete");
        event = match entries.as_slice() {
            [one] => event.subject(one.path.as_str()),
            many => event.detail(
                many.iter()
                    .map(|e| e.path.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
        };
        self.inner.log(id, event);
        Ok(entries)
    }

    pub fn trash(&self, id: &str) -> Vec<trash::TrashEntry> {
        trash::list(&self.inner.paths, id)
    }

    pub fn restore_from_trash(&self, id: &str, entry: &str) -> Result<String> {
        let to = trash::restore(&self.inner.paths, id, entry)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Files,
                format!("Restored {to} from the trash"),
            )
            .event("restore_file")
            .subject(to.as_str()),
        );
        Ok(to)
    }

    pub fn purge_from_trash(&self, id: &str, entry: &str) -> Result<()> {
        trash::purge(&self.inner.paths, id, entry)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Files,
                "Deleted an item from the trash for good",
            )
            .event("purge"),
        );
        Ok(())
    }

    pub fn empty_trash(&self, id: &str) -> Result<()> {
        trash::empty(&self.inner.paths, id)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Files,
                "Emptied the trash",
            )
            .event("purge"),
        );
        Ok(())
    }

    /// Copies a file or folder beside itself ("name copy.ext").
    pub fn duplicate_file(
        &self,
        id: &str,
        rel: &str,
    ) -> impl Future<Output = Result<String>> + 'static {
        let (paths, id, rel) = (self.inner.paths.clone(), id.to_string(), rel.to_string());
        self.spawn(blocking(move || files::duplicate(&paths, &id, &rel)))
    }

    /// Packs items into an archive beside them.
    pub fn compress_files(
        &self,
        id: &str,
        dir: &str,
        names: Vec<String>,
        format: files::ArchiveFormat,
        name: Option<String>,
    ) -> impl Future<Output = Result<String>> + 'static {
        let (paths, id, dir) = (self.inner.paths.clone(), id.to_string(), dir.to_string());
        self.spawn(blocking(move || {
            files::compress(&paths, &id, &dir, &names, format, name.as_deref())
        }))
    }

    /// Unpacks an archive into its folder. Returns how many entries came out.
    pub fn extract_file(
        &self,
        id: &str,
        rel: &str,
    ) -> impl Future<Output = Result<usize>> + 'static {
        let (paths, id, rel) = (self.inner.paths.clone(), id.to_string(), rel.to_string());
        self.spawn(blocking(move || files::extract(&paths, &id, &rel)))
    }

    /// Copies files from this computer into the server's folder.
    pub fn import_files(
        &self,
        id: &str,
        dest_dir: &str,
        sources: Vec<PathBuf>,
    ) -> impl Future<Output = Result<Vec<String>>> + 'static {
        let (paths, id, dir) = (
            self.inner.paths.clone(),
            id.to_string(),
            dest_dir.to_string(),
        );
        self.spawn(blocking(move || files::import(&paths, &id, &dir, &sources)))
    }

    /// Copies a file or folder out of the server to `dest` on this computer.
    pub fn export_file(
        &self,
        id: &str,
        rel: &str,
        dest: PathBuf,
    ) -> impl Future<Output = Result<()>> + 'static {
        let source = files::resolve(&self.inner.paths, id, rel);
        self.spawn(blocking(move || files::copy_recursive(&source?, &dest)))
    }

    /// Saves a stopped server, settings and all, as one `.zip` another Raptr
    /// can import.
    pub fn export_server(
        &self,
        id: &str,
        dest: &Path,
    ) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        let dest = dest.to_path_buf();
        self.spawn(async move {
            if inner.state(&id)?.can_kill() {
                return Err(Error::InvalidState(
                    "Stop the server before exporting it.".into(),
                ));
            }
            let source = inner.paths.server(&id);
            let config = store::to_text(&inner.config(&id)?)?;
            tokio::task::spawn_blocking(move || {
                // The folder's files, and the settings (kept outside it) as `raptr.toml`.
                backup::zip_folder(&source, &dest, backup::SKIP)?;
                add_to_zip(&dest, store::CONFIG_FILE, config.as_bytes())
            })
            .await
            .map_err(|e| Error::Other(e.to_string()))?
        })
    }

    /// Adds a server from an exported `.zip`. Returns its id.
    pub fn import_server(&self, archive: &Path) -> impl Future<Output = Result<String>> + 'static {
        let inner = self.inner.clone();
        let archive = archive.to_path_buf();
        self.spawn(async move {
            inner.check_not_moving()?;
            // Its own folder: two imports at once never share one.
            let staging = inner.paths.temp().join(format!(
                "import-{}-{}",
                std::process::id(),
                files::unique_suffix()
            ));
            let unpacked = staging.clone();
            let config = tokio::task::spawn_blocking(move || -> Result<ServerConfig> {
                crate::runtime::java::extract_without_links(&archive, &unpacked)?;
                let text = exported_settings(&archive)
                    .or_else(|| std::fs::read_to_string(unpacked.join(store::CONFIG_FILE)).ok());
                // The settings live outside the folder: no copy of them stays in it, in
                // any case ("RAPTR.TOML" is the same file on most Macs and Windows).
                remove_settings_files(&unpacked);
                text.and_then(|t| toml::from_str::<ServerConfig>(&t).ok())
                    .ok_or_else(|| {
                        Error::InvalidState("That zip isn't a server exported from Raptr.".into())
                    })
            })
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
            let mut config = match config {
                Ok(config) => config,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&staging);
                    return Err(e);
                }
            };
            let recipe = inner.recipe(&config.recipe);
            let recipe_known = recipe.is_some();
            if let Err(e) = untrusted_import(&mut config, recipe.as_ref()) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(e);
            }
            config.id = store::unique_id(&inner.paths, &config.name);
            let folder = inner.paths.server(&config.id);
            std::fs::create_dir_all(inner.paths.servers())
                .map_err(Error::io("create folder", inner.paths.servers()))?;
            std::fs::rename(&staging, &folder).map_err(Error::io("move", &folder))?;
            store::save(&inner.paths, &config)?;
            let (state, error) = match (recipe_known, config.installed.is_some()) {
                (false, _) => (
                    ServerState::InstallFailed,
                    Some(format!(
                        "This server uses a recipe that isn't installed ({}).",
                        config.recipe
                    )),
                ),
                (true, false) => (
                    ServerState::InstallFailed,
                    Some("The install didn't finish. Try installing again.".into()),
                ),
                (true, true) => (ServerState::Offline, None),
            };
            let id = config.id.clone();
            lock(&inner.servers).insert(id.clone(), Entry::new(config, state, error));
            inner.emit(Event::ServersChanged);
            Ok(id)
        })
    }

    /// The server's backups, newest first.
    pub fn backups(&self, id: &str) -> Vec<BackupInfo> {
        backup::list(&self.inner.paths, id)
    }

    /// Backs the server up now. A running Minecraft server keeps running: saving is
    /// paused while the files are copied.
    pub fn create_backup(&self, id: &str) -> impl Future<Output = Result<BackupInfo>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move { backup::create(&inner, &id, false).await })
    }

    /// Replaces a stopped server's files with a backup's, and puts back the linked
    /// databases it holds. The current files are backed up first.
    pub fn restore_backup(
        &self,
        id: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        let name = name.to_string();
        self.spawn(async move { backup::restore(&inner, &id, &name, None).await.map(|_| ()) })
    }

    /// Deletes a backup and the data only it used. Runs off the caller's thread; waits
    /// its turn if a backup of this server is being made.
    pub fn delete_backup(
        &self,
        id: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let (id, name) = (id.to_string(), name.to_string());
        self.spawn(async move {
            inner.check_not_restoring(&id)?;
            let (paths, id2, name2) = (inner.paths.clone(), id.clone(), name.clone());
            blocking(move || backup::delete(&paths, &id2, &name2)).await?;
            inner.log(
                &id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Backup,
                    format!("Deleted the backup {name}"),
                )
                .event("backup_deleted")
                .subject(name.as_str()),
            );
            inner.emit(Event::BackupsChanged { id });
            Ok(())
        })
    }
}

/// A server exported elsewhere may have been made by anyone: nothing in its settings
/// runs by itself, opens it to the internet or adds to what starts the server, until
/// the user turns it on here. It runs in a container when its egg can; otherwise the
/// user is asked before its first start. Settings its egg refuses are refused.
pub(crate) fn untrusted_import(
    config: &mut ServerConfig,
    recipe: Option<&crate::catalog::recipe::Recipe>,
) -> Result<()> {
    config.autostart = false;
    config.upnp = false;
    config.schedules.clear();
    config.restart_at = None;
    config.domain = None;
    if let Some(link) = &mut config.blueprint {
        link.sync_before_start = false;
        link.sync_at_next_start = false;
    }
    if let Some(installed) = &mut config.installed {
        installed.jvm_flags.clear();
    }
    if let Some(java) = &mut config.java {
        java.flags.clear();
    }
    let Some(recipe) = recipe else {
        return Ok(());
    };
    if recipe.supports(crate::model::BackendKind::Docker) {
        config.backend = crate::model::BackendKind::Docker;
    } else if !recipe.supports(config.backend) {
        config.backend = recipe.backends[0];
    }
    config.ask_before_start = config.backend == crate::model::BackendKind::Native;
    config.values = recipe
        .check_values(&config.values)
        .map_err(|e| Error::InvalidState(format!("That server's settings don't fit: {e}")))?;
    Ok(())
}

/// Adds one file to a finished zip.
/// The settings an exported `.zip` holds: its last entry named exactly `raptr.toml`
/// (the export adds them after the folder's files). Read from the zip itself, so a
/// `RAPTR.TOML` the server wrote into its folder can't stand in for them on a disk
/// that doesn't tell the two apart.
fn exported_settings(archive: &Path) -> Option<String> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive).ok()?).ok()?;
    let index = (0..zip.len())
        .rev()
        .find(|&i| matches!(zip.name_for_index(i), Some(Ok(name)) if name == store::CONFIG_FILE))?;
    let mut text = String::new();
    zip.by_index(index)
        .ok()?
        .take(1024 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// Removes every file at the top of `folder` named like the settings, in any case.
fn remove_settings_files(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(store::is_config_name)
        {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

fn add_to_zip(zip_path: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(zip_path)
        .map_err(Error::io("open", zip_path))?;
    let mut zip = zip::ZipWriter::new_append(file).map_err(|e| Error::Other(e.to_string()))?;
    zip.start_file(name, zip::write::SimpleFileOptions::default())
        .map_err(|e| Error::Other(e.to_string()))?;
    zip.write_all(bytes).map_err(Error::io("write", zip_path))?;
    zip.finish().map_err(|e| Error::Other(e.to_string()))?;
    Ok(())
}

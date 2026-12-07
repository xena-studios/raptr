//! A server's files, the trash, importing and exporting servers, and backups.

use std::future::Future;
use std::path::{Path, PathBuf};

use crate::storage::backup::{self, BackupInfo};
use crate::storage::{files, store, trash};
use crate::{Error, Event, Result, ServerConfig, ServerState};

use super::{Core, Entry, blocking};

impl Core {
    /// A folder in the server's files ("" is the top).
    pub fn list_files(&self, id: &str, rel: &str) -> Result<Vec<files::FileEntry>> {
        files::list(&self.inner.paths, id, rel)
    }

    pub fn read_file(&self, id: &str, rel: &str) -> Result<String> {
        files::read_text(&self.inner.paths, id, rel)
    }

    pub fn write_file(&self, id: &str, rel: &str, text: &str) -> Result<()> {
        files::write_text(&self.inner.paths, id, rel, text)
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
        self.inner.record(
            id,
            crate::storage::activity::Kind::Files,
            format!("Moved {what} to the trash"),
        );
        Ok(entries)
    }

    pub fn trash(&self, id: &str) -> Vec<trash::TrashEntry> {
        trash::list(&self.inner.paths, id)
    }

    pub fn restore_from_trash(&self, id: &str, entry: &str) -> Result<String> {
        let to = trash::restore(&self.inner.paths, id, entry)?;
        self.inner.record(
            id,
            crate::storage::activity::Kind::Files,
            format!("Restored {to} from the trash"),
        );
        Ok(to)
    }

    pub fn purge_from_trash(&self, id: &str, entry: &str) -> Result<()> {
        trash::purge(&self.inner.paths, id, entry)?;
        self.inner.record(
            id,
            crate::storage::activity::Kind::Files,
            "Deleted an item from the trash for good",
        );
        Ok(())
    }

    pub fn empty_trash(&self, id: &str) -> Result<()> {
        trash::empty(&self.inner.paths, id)?;
        self.inner.record(
            id,
            crate::storage::activity::Kind::Files,
            "Emptied the trash",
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
            tokio::task::spawn_blocking(move || backup::zip_folder(&source, &dest, &["raptr.pid"]))
                .await
                .map_err(|e| Error::Other(e.to_string()))?
        })
    }

    /// Adds a server from an exported `.zip`. Returns its id.
    pub fn import_server(&self, archive: &Path) -> impl Future<Output = Result<String>> + 'static {
        let inner = self.inner.clone();
        let archive = archive.to_path_buf();
        self.spawn(async move {
            let staging = inner
                .paths
                .temp()
                .join(format!("import-{}", std::process::id()));
            let unpacked = staging.clone();
            let config = tokio::task::spawn_blocking(move || -> Result<ServerConfig> {
                crate::runtime::java::extract(&archive, &unpacked)?;
                store::load(&unpacked).map_err(|_| {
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
            let recipe_known = inner.recipe(&config.recipe).is_some();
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
            inner
                .servers
                .lock()
                .unwrap()
                .insert(id.clone(), Entry::new(config, state, error));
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

    /// Replaces a stopped server's files with a backup's. The current files are backed
    /// up first.
    pub fn restore_backup(
        &self,
        id: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        let name = name.to_string();
        self.spawn(async move { backup::restore(&inner, &id, &name).await })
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
            let (paths, id2, name2) = (inner.paths.clone(), id.clone(), name.clone());
            blocking(move || backup::delete(&paths, &id2, &name2)).await?;
            inner.record(
                &id,
                crate::storage::activity::Kind::Backup,
                format!("Deleted the backup {name}"),
            );
            inner.emit(Event::BackupsChanged { id });
            Ok(())
        })
    }
}

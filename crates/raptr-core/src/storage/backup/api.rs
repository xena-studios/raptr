//! The backup features as the app and the control API see them: backups here and at
//! destinations together, browsing and restoring (downloading first when needed), the
//! overview, settings, and destinations.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use chrono::{Local, TimeZone};

use super::remote::copy::{self, browse_path};
use super::remote::{destinations, sync};
use super::{
    BackupInfo, Manifest, checked_name, is_legacy, list, manifest_path, mtime_nanos, read_manifest,
    restore, retention, write_manifest,
};
use crate::protocol as p;
use crate::server::Inner;
use crate::{Error, Event, Result};

pub const LOCAL: &str = "local";

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Other(format!("a background task failed: {e}")))?
}

fn gone() -> Error {
    Error::InvalidState("That backup doesn't exist any more.".into())
}

/// A backup as the protocol shows it.
pub fn to_protocol(b: &BackupInfo, locations: Vec<String>) -> p::Backup {
    let databases = b
        .databases
        .iter()
        .map(|d| p::BackupDatabase {
            id: d.id.clone(),
            name: d.name.clone(),
            label: d.label.clone(),
            engine: match d.engine {
                crate::databases::DbEngine::Mariadb => p::DbEngine::Mariadb,
                crate::databases::DbEngine::Mysql => p::DbEngine::Mysql,
                crate::databases::DbEngine::Postgres => p::DbEngine::Postgres,
                crate::databases::DbEngine::Valkey => p::DbEngine::Valkey,
                crate::databases::DbEngine::Mongodb => p::DbEngine::Mongodb,
            },
            skipped: d.skipped.clone(),
        })
        .collect();
    p::Backup {
        databases,
        name: b.name.clone(),
        created: b.created.to_rfc3339(),
        size: b.size,
        automatic: b.automatic,
        added: b.new_bytes,
        label: b.label.clone(),
        locations,
        legacy: b.legacy,
    }
}

/// Every backup of a server, here and at destinations, newest first.
async fn everywhere(inner: &Arc<Inner>, id: &str) -> Vec<p::Backup> {
    let local = {
        let (paths, id) = (inner.paths.clone(), id.to_string());
        blocking(move || Ok(list(&paths, &id)))
            .await
            .unwrap_or_default()
    };
    let mut merged: Vec<(BackupInfo, Vec<String>)> = local
        .into_iter()
        .map(|b| (b, vec![LOCAL.to_string()]))
        .collect();
    for (dest, info) in copy::remote_backups(inner, id).await {
        match merged.iter_mut().find(|(b, _)| b.name == info.name) {
            Some((_, at)) => {
                if !at.contains(&dest) {
                    at.push(dest);
                }
            }
            None => merged.push((info, vec![dest])),
        }
    }
    merged.sort_by_key(|(b, _)| std::cmp::Reverse(b.created));
    merged
        .into_iter()
        .map(|(b, at)| to_protocol(&b, at))
        .collect()
}

/// Where a backup is: on this computer, and at which destinations.
async fn locate(inner: &Arc<Inner>, id: &str, name: &str) -> Result<(bool, Vec<String>)> {
    let found = everywhere(inner, id)
        .await
        .into_iter()
        .find(|b| b.name == name)
        .ok_or_else(gone)?;
    let local = found.locations.iter().any(|l| l == LOCAL);
    let remote = found.locations.into_iter().filter(|l| l != LOCAL).collect();
    Ok((local, remote))
}

fn is_local(inner: &Inner, id: &str, name: &str) -> bool {
    checked_name(name).is_ok()
        && if is_legacy(name) {
            inner.paths.backups(id).join(name).is_file()
        } else {
            manifest_path(&inner.paths, id, name).is_file()
        }
}

/// Makes sure a backup is on this computer (all of it), downloading it from `from` or
/// the first destination that has it.
pub(crate) async fn ensure_local(
    inner: &Arc<Inner>,
    id: &str,
    name: &str,
    from: Option<&str>,
) -> Result<()> {
    checked_name(name)?;
    let here = is_local(inner, id, name);
    let dest = match from {
        Some(LOCAL) if here => return Ok(()),
        Some(LOCAL) => {
            return Err(Error::InvalidState(
                "That backup isn't on this computer. Restore it from a destination instead.".into(),
            ));
        }
        Some(dest) => dest.to_string(),
        None if here => return Ok(()),
        None => locate(inner, id, name)
            .await?
            .1
            .into_iter()
            .next()
            .ok_or_else(gone)?,
    };
    let saved = destinations::find(&inner.paths, &dest)?;
    inner.say(id, format!("Downloading the backup from {}…", saved.name));
    let lock = copy::repo_lock(&inner.paths, id, &dest);
    let _lock = lock.lock().await;
    let repo = saved.repo(&inner.paths, id)?;
    let result = sync::download(&inner.paths, id, &repo, name, true).await;
    match &result {
        Ok(_) => inner.say(id, format!("Downloaded the backup from {}.", saved.name)),
        Err(e) => inner.say(id, format!("Downloading from {} failed: {e}", saved.name)),
    }
    inner.emit(Event::BackupsChanged { id: id.into() });
    result.map(|_| ())
}

/// A backup's manifest for browsing: the local one, or one fetched from a destination
/// (kept for next time).
async fn manifest_for_browsing(inner: &Arc<Inner>, id: &str, name: &str) -> Result<Manifest> {
    let (_, dests) = locate(inner, id, name).await?;
    let dest = dests.into_iter().next().ok_or_else(gone)?;
    let cached = browse_path(&inner.paths, id, &dest, name);
    if let Ok(manifest) = read_manifest(&cached) {
        return Ok(manifest);
    }
    let saved = destinations::find(&inner.paths, &dest)?;
    let repo = saved.repo(&inner.paths, id)?;
    let manifest = sync::download(&inner.paths, id, &repo, name, false).await?;
    if let Some(folder) = cached.parent()
        && std::fs::create_dir_all(folder).is_ok()
    {
        let _ = write_manifest(&cached, &manifest);
    }
    Ok(manifest)
}

/// A folder's direct children in a backup, with folder sizes summed, and whether the
/// server's copy of each file differs.
fn children(server: &Path, entries: Vec<super::BackupEntry>, folder: &str) -> Vec<p::BackupFile> {
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let mut out: BTreeMap<String, p::BackupFile> = BTreeMap::new();
    let mut sizes: BTreeMap<String, u64> = BTreeMap::new();
    for entry in &entries {
        let Some(rest) = entry.path.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let (top, deeper) = match rest.split_once('/') {
            Some((top, _)) => (top, true),
            None => (rest, false),
        };
        let path = format!("{prefix}{top}");
        if !entry.is_dir {
            *sizes.entry(path.clone()).or_default() += entry.size;
        }
        if deeper {
            continue;
        }
        let changed =
            (!entry.is_dir).then(
                || match std::fs::symlink_metadata(server.join(&entry.path)) {
                    Ok(meta) if meta.is_file() => {
                        meta.len() != entry.size
                            || entry.mtime.is_some_and(|t| mtime_nanos(&meta) != Some(t))
                    }
                    _ => true,
                },
            );
        out.insert(
            path.clone(),
            p::BackupFile {
                path,
                name: top.to_string(),
                is_dir: entry.is_dir,
                size: 0,
                changed,
            },
        );
    }
    let mut files: Vec<p::BackupFile> = out
        .into_values()
        .map(|mut f| {
            f.size = sizes.get(&f.path).copied().unwrap_or(0);
            f
        })
        .collect();
    // Folders first, then by name.
    files.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    files
}

/// Every N hours and when next, from the server's enabled backup-only schedules (see
/// [`crate::schedules::backup_every_hours`]): what the "every N hours" setting sets.
fn schedule_of(config: &crate::ServerConfig) -> (Option<u32>, Option<String>) {
    let now = Local::now().naive_local();
    let every = crate::schedules::backup_every_hours(&config.schedules);
    let next = config
        .schedules
        .iter()
        .filter(|s| s.enabled && s.is_backup())
        .filter_map(|s| s.next_run(now))
        .min()
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map(|t| t.to_rfc3339());
    (every, next)
}

async fn overview(inner: &Arc<Inner>, id: &str) -> Result<p::BackupsOverview> {
    let config = inner.config(id)?;
    let (local_bytes, local_free) = {
        let (paths, id) = (inner.paths.clone(), id.to_string());
        blocking(move || {
            let folder = paths.backups(&id);
            let disk = if folder.exists() {
                folder.clone()
            } else {
                paths.storage_root()
            };
            Ok((
                super::disk_usage(&paths, &id),
                crate::server::tools::free_space(&disk).unwrap_or(0),
            ))
        })
        .await?
    };
    let saved = destinations::load(&inner.paths);
    let copies = config
        .backups
        .copy_to
        .iter()
        .filter_map(|d| saved.iter().find(|s| &s.id == d))
        .map(|s| copy::status(inner, id, s))
        .collect();
    let (every_hours, next) = schedule_of(&config);
    Ok(p::BackupsOverview {
        local_bytes,
        local_free,
        keep: config.backups.keep,
        copies,
        every_hours,
        next,
        include_databases: config.backups.include_databases,
    })
}

/// The newest backup here that can be copied.
fn latest_copyable(inner: &Inner, id: &str) -> Option<String> {
    list(&inner.paths, id)
        .into_iter()
        .filter(|b| !b.legacy)
        .find(|b| {
            read_manifest(&manifest_path(&inner.paths, id, &b.name)).is_ok_and(|m| m.is_chunked())
        })
        .map(|b| b.name)
}

fn set_settings(inner: &Arc<Inner>, q: p::BackupSettingsSet) -> Result<()> {
    let saved = destinations::load(&inner.paths);
    let exists = |d: &str| saved.iter().any(|s| s.id == d);
    let added = inner.modify_config(&q.id, |config| {
        let mut added = Vec::new();
        if let Some(keep) = q.keep {
            if retention::keeps_nothing(&keep) {
                return Err(Error::InvalidState(
                    "Keep at least one automatic backup on this computer.".into(),
                ));
            }
            config.backups.keep = keep;
        }
        if let Some(copy_to) = q.copy_to {
            let mut unique: Vec<String> = Vec::new();
            for dest in copy_to {
                if !exists(&dest) {
                    return Err(Error::InvalidState(format!(
                        "There's no destination \"{dest}\". Add it first."
                    )));
                }
                if !unique.contains(&dest) {
                    unique.push(dest);
                }
            }
            added = unique
                .iter()
                .filter(|d| !config.backups.copy_to.contains(d))
                .cloned()
                .collect();
            config.backups.copy_to = unique;
        }
        if let Some(copy_keep) = q.copy_keep {
            for (dest, keep) in copy_keep {
                if !exists(&dest) {
                    return Err(Error::InvalidState(format!(
                        "There's no destination \"{dest}\"."
                    )));
                }
                if retention::keeps_nothing(&keep) {
                    return Err(Error::InvalidState(
                        "Keep at least one automatic backup at each destination.".into(),
                    ));
                }
                config.backups.copy_keep.insert(dest, keep);
            }
        }
        if let Some(include) = q.include_databases {
            config.backups.include_databases = include;
        }
        Ok(added)
    })?;
    // A destination just turned on gets the newest backup right away.
    if let Some(latest) = latest_copyable(inner, &q.id) {
        for dest in added {
            copy::spawn_copy(inner, &q.id, &dest, vec![latest.clone()], true);
        }
    }
    inner.emit(Event::BackupsChanged { id: q.id });
    Ok(())
}

async fn delete_from(
    inner: &Arc<Inner>,
    id: &str,
    name: &str,
    from: Option<Vec<String>>,
) -> Result<String> {
    checked_name(name)?;
    // Not while a restore may be reading it.
    inner.check_not_restoring(id)?;
    let (here, dests) = locate(inner, id, name).await?;
    let wanted: Vec<String> = match from {
        Some(places) if !places.is_empty() => places,
        _ => {
            let mut all = dests.clone();
            if here {
                all.insert(0, LOCAL.to_string());
            }
            all
        }
    };
    let mut done = Vec::new();
    let mut failed: Option<Error> = None;
    for place in &wanted {
        let result = if place == LOCAL {
            if !here {
                continue;
            }
            let (paths, id2, name2) = (inner.paths.clone(), id.to_string(), name.to_string());
            blocking(move || super::delete(&paths, &id2, &name2))
                .await
                .map(|()| "this computer".to_string())
        } else {
            if !dests.contains(place) {
                continue;
            }
            match destinations::find(&inner.paths, place) {
                Ok(saved) => copy::delete_at(inner, id, place, name)
                    .await
                    .map(|()| saved.name),
                Err(e) => Err(e),
            }
        };
        match result {
            Ok(where_) => done.push(where_),
            Err(e) => {
                failed.get_or_insert(e);
            }
        }
    }
    inner.emit(Event::BackupsChanged { id: id.into() });
    if let Some(e) = failed {
        return Err(e);
    }
    if done.is_empty() {
        return Err(Error::InvalidState(
            "That backup isn't in the places chosen.".into(),
        ));
    }
    let text = format!("Deleted the backup {name} from {}", done.join(" and "));
    inner.log(
        id,
        crate::storage::activity::Event::new(crate::storage::activity::Kind::Backup, text.clone())
            .event("backup_deleted")
            .subject(name),
    );
    Ok(format!("{text}."))
}

async fn delete_destination(inner: &Arc<Inner>, dest: &str, delete_backups: bool) -> Result<()> {
    let saved = destinations::find(&inner.paths, dest)?;
    // No server copies there any more.
    let servers: Vec<String> = inner.server_ids();
    for id in &servers {
        let Ok(config) = inner.config(id) else {
            continue;
        };
        let uses = |b: &crate::model::BackupSettings| {
            b.copy_to.iter().any(|d| d == dest) || b.copy_keep.contains_key(dest)
        };
        if uses(&config.backups) {
            inner.modify_config(id, |config| {
                config.backups.copy_to.retain(|d| d != dest);
                config.backups.copy_keep.remove(dest);
                Ok(())
            })?;
        }
    }
    if delete_backups {
        // Only this computer's: another computer sharing the destination keeps its own.
        let store = saved.store()?;
        let key = saved.key()?;
        let machine = super::remote::repo::machine_id(&inner.paths)?;
        for server in store.folders(&machine).await? {
            if !store
                .exists(&format!(
                    "{machine}/{server}/{}",
                    super::remote::repo::REPO_FILE
                ))
                .await?
            {
                continue;
            }
            let lock = copy::repo_lock(&inner.paths, &server, dest);
            let _lock = lock.lock().await;
            super::remote::repo::Repo::new(store.clone(), &machine, &server, key.clone())
                .delete_all()
                .await?;
        }
        // The password's key file stays while another computer's backups need it.
        let others = store
            .folders("")
            .await?
            .into_iter()
            .any(|f| f != machine && super::remote::repo::is_machine_id(&f));
        if !others {
            store.delete(super::remote::crypto::KEY_FILE).await?;
        }
    }
    destinations::update(&inner.paths, |all| {
        all.retain(|d| d.id != dest);
        Ok(())
    })?;
    for id in &servers {
        copy::forget(&inner.paths, id, dest);
        inner.emit(Event::BackupsChanged { id: id.clone() });
    }
    Ok(())
}

impl crate::Core {
    /// Every backup of the server, on this computer and at its destinations, newest
    /// first.
    pub fn backups_everywhere(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Vec<p::Backup>>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { Ok(everywhere(&inner, &id).await) })
    }

    /// Backs the server up now, with an optional note.
    pub fn create_backup_labeled(
        &self,
        id: &str,
        label: Option<String>,
    ) -> impl Future<Output = Result<BackupInfo>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { super::create_labeled(&inner, &id, false, label).await })
    }

    /// Restores a backup from this computer or a destination (downloading it first), with
    /// the linked databases it holds: `databases` (ids), or all when `None`. Returns the
    /// databases put back.
    pub fn restore_backup_from(
        &self,
        id: &str,
        name: &str,
        from: Option<String>,
        databases: Option<Vec<String>>,
    ) -> impl Future<Output = Result<Vec<String>>> + 'static {
        let (inner, id, name) = (self.inner.clone(), id.to_string(), name.to_string());
        self.spawn(async move {
            if inner.state(&id)?.can_kill() {
                return Err(Error::InvalidState(
                    "Stop the server before restoring a backup.".into(),
                ));
            }
            inner.check_no_leftover(&id)?;
            ensure_local(&inner, &id, &name, from.as_deref()).await?;
            restore(&inner, &id, &name, databases).await
        })
    }

    /// Deletes a backup from some places ("local", destination ids), or everywhere.
    /// Returns what happened, in a sentence.
    pub fn delete_backup_from(
        &self,
        id: &str,
        name: &str,
        from: Option<Vec<String>>,
    ) -> impl Future<Output = Result<String>> + 'static {
        let (inner, id, name) = (self.inner.clone(), id.to_string(), name.to_string());
        self.spawn(async move { delete_from(&inner, &id, &name, from).await })
    }

    /// Gives a backup a note (empty removes it), here and at its destinations.
    pub fn label_backup(
        &self,
        id: &str,
        name: &str,
        label: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id, name) = (self.inner.clone(), id.to_string(), name.to_string());
        let label = label.trim().chars().take(200).collect::<String>();
        self.spawn(async move {
            let (here, dests) = locate(&inner, &id, &name).await?;
            if here {
                let (paths, id2, name2, label2) =
                    (inner.paths.clone(), id.clone(), name.clone(), label.clone());
                blocking(move || super::set_label(&paths, &id2, &name2, &label2)).await?;
            } else if is_legacy(&name) {
                return Err(gone());
            }
            let label = (!label.is_empty()).then_some(label);
            let mut first_error = None;
            for dest in dests {
                if let Err(e) = copy::relabel_at(&inner, &id, &dest, &name, label.clone()).await {
                    // Here it's changed; a destination that can't be reached keeps the old one.
                    if here {
                        tracing::info!("couldn't change the note at {dest}: {e}");
                    } else {
                        first_error.get_or_insert(e);
                    }
                }
            }
            inner.emit(Event::BackupsChanged { id });
            first_error.map_or(Ok(()), Err)
        })
    }

    /// The files and folders directly in a folder of a backup ("" for the top).
    pub fn backup_files(
        &self,
        id: &str,
        name: &str,
        folder: Option<String>,
    ) -> impl Future<Output = Result<Vec<p::BackupFile>>> + 'static {
        let (inner, id, name) = (self.inner.clone(), id.to_string(), name.to_string());
        self.spawn(async move {
            checked_name(&name)?;
            let folder = folder.unwrap_or_default();
            let folder = folder.trim_matches('/');
            let folder = if folder.is_empty() || folder == "." {
                String::new()
            } else {
                super::restore::clean_entry_path(Path::new(folder)).ok_or_else(|| {
                    Error::InvalidState(format!("{folder} isn't a folder in this backup."))
                })?
            };
            let entries = if is_local(&inner, &id, &name) {
                let (paths, id2, name2) = (inner.paths.clone(), id.clone(), name.clone());
                blocking(move || super::entries(&paths, &id2, &name2)).await?
            } else {
                let manifest = manifest_for_browsing(&inner, &id, &name).await?;
                super::restore::manifest_entries(&inner.paths, &id, manifest)
            };
            if !folder.is_empty() && !entries.iter().any(|e| e.is_dir && e.path == folder) {
                return Err(Error::InvalidState(format!(
                    "{folder} isn't a folder in this backup."
                )));
            }
            let server = inner.paths.server(&id);
            blocking(move || Ok(children(&server, entries, &folder))).await
        })
    }

    /// Puts chosen files and folders back from a backup (downloading it first when
    /// it's only at a destination). The server must be stopped.
    pub fn restore_backup_files(
        &self,
        id: &str,
        name: &str,
        chosen: Vec<String>,
    ) -> impl Future<Output = Result<p::FilesRestored>> + 'static {
        let core = self.clone();
        let (inner, id, name) = (self.inner.clone(), id.to_string(), name.to_string());
        self.spawn(async move {
            if inner.state(&id)?.can_kill() {
                return Err(Error::InvalidState(
                    "Stop the server to restore files.".into(),
                ));
            }
            ensure_local(&inner, &id, &name, None).await?;
            let restored = core.restore_from_backup(&id, &name, chosen).await?;
            inner.emit(Event::BackupsChanged { id: id.clone() });
            Ok(p::FilesRestored {
                restored: restored as u32,
                message: match restored {
                    1 => "Restored 1 item. What was there before is in the trash.".into(),
                    n => format!("Restored {n} items. What was there before is in the trash."),
                },
            })
        })
    }

    /// Space, retention, schedule and copying, at a glance.
    pub fn backups_overview(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<p::BackupsOverview>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { overview(&inner, &id).await })
    }

    /// Changes which automatic backups are kept here and at destinations, and where
    /// backups are copied. Returns the overview.
    pub fn set_backup_options(
        &self,
        q: p::BackupSettingsSet,
    ) -> impl Future<Output = Result<p::BackupsOverview>> + 'static {
        let inner = self.inner.clone();
        self.spawn(async move {
            let id = q.id.clone();
            set_settings(&inner, q)?;
            overview(&inner, &id).await
        })
    }

    /// Copies a backup to a destination now, in the background.
    pub fn copy_backup(
        &self,
        id: &str,
        name: &str,
        to: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id, name, to) = (
            self.inner.clone(),
            id.to_string(),
            name.to_string(),
            to.to_string(),
        );
        self.spawn(async move {
            destinations::find(&inner.paths, &to)?;
            if !is_local(&inner, &id, &name) {
                if locate(&inner, &id, &name).await?.1.contains(&to) {
                    return Ok(());
                }
                return Err(Error::InvalidState(
                    "That backup isn't on this computer, so it can't be copied from here.".into(),
                ));
            }
            sync::copyable(&inner.paths, &id, &name).await?;
            copy::spawn_copy(&inner, &id, &to, vec![name], true);
            Ok(())
        })
    }

    /// The destinations, with the servers that copy to each.
    pub fn backup_destinations(&self) -> Vec<p::Destination> {
        let servers = self.servers();
        destinations::load(&self.inner.paths)
            .iter()
            .map(|d| {
                d.view(
                    servers
                        .iter()
                        .filter(|s| s.config.backups.copy_to.contains(&d.id))
                        .map(|s| s.config.id.clone())
                        .collect(),
                )
            })
            .collect()
    }

    /// Checks a destination works, without saving it.
    pub fn test_backup_destination(
        &self,
        input: p::DestinationInput,
    ) -> impl Future<Output = Result<p::DestinationTest>> + 'static {
        let paths = self.inner.paths.clone();
        self.spawn(async move { Ok(destinations::test(&paths, &input).await) })
    }

    /// Adds or changes a destination, after checking it works.
    pub fn save_backup_destination(
        &self,
        input: p::DestinationInput,
    ) -> impl Future<Output = Result<p::Destination>> + 'static {
        let core = self.clone();
        let paths = self.inner.paths.clone();
        self.spawn(async move {
            let saved = destinations::save(&paths, &input).await?;
            Ok(core
                .backup_destinations()
                .into_iter()
                .find(|d| d.id == saved.id)
                .unwrap_or_else(|| saved.view(Vec::new())))
        })
    }

    /// Removes a destination from Raptr (and every server), optionally deleting the
    /// backups there.
    pub fn delete_backup_destination(
        &self,
        id: &str,
        delete_backups: bool,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { delete_destination(&inner, &id, delete_backups).await })
    }
}

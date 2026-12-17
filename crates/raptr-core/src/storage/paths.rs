use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

use crate::{Error, Result};

/// Where Raptr keeps its files: the data folder.
///
/// - macOS: `~/Library/Application Support/Raptr`
/// - Windows: `%LOCALAPPDATA%\Xena Studios\Raptr` (`%LOCALAPPDATA%\Raptr` is where the
///   installer puts the app itself)
/// - Linux: `~/.local/share/raptr` (`$XDG_DATA_HOME/raptr`)
///
/// `RAPTR_HOME` puts it anywhere. Servers, their backups, the trash and `tmp/` can live
/// in another folder the person picks (Settings → Storage, see
/// [`crate::storage::location`]); settings, keys, secrets and logs always stay here.
/// `docs/ARCHITECTURE.md` lists everything in it.
#[derive(Debug, Clone)]
pub struct Paths {
    root: PathBuf,
    /// The folder servers are kept in when it isn't the data folder. Shared by every
    /// copy, so finishing a move switches them all at once.
    storage: Arc<RwLock<Option<PathBuf>>>,
}

/// Points the data folder somewhere else (tests, a second copy, a server).
pub const HOME_VAR: &str = "RAPTR_HOME";

/// The old default folder this process moved to the new one, if it did.
static MOVED_FROM: OnceLock<PathBuf> = OnceLock::new();

/// The old default folder moved to the new place at startup, the first time it's asked
/// (so it's logged once, after logging is set up).
pub fn take_moved_from() -> Option<&'static Path> {
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let from = MOVED_FROM.get()?;
    (!TOLD.swap(true, std::sync::atomic::Ordering::SeqCst)).then_some(from.as_path())
}

impl Paths {
    /// The platform's default data directory, or `RAPTR_HOME` if it's set.
    ///
    /// Builds before 0.1.0 used other default folders (`dev.raptr.Raptr` on macOS,
    /// Roaming `raptr\Raptr\data` on Windows): one of those is moved to the new place
    /// when the new one isn't there yet.
    pub fn default_location() -> Result<Self> {
        if let Some(home) = std::env::var_os(HOME_VAR).filter(|h| !h.is_empty()) {
            return Ok(Self::at(PathBuf::from(home)));
        }
        let root = default_root()?;
        match legacy_root().filter(|old| *old != root) {
            Some(old) => Ok(Self::at(move_legacy(&old, &root))),
            None => Ok(Self::at(root)),
        }
    }

    pub fn at(root: PathBuf) -> Self {
        let storage = crate::storage::location::configured(&root);
        Self::with_storage(root, storage)
    }

    fn with_storage(root: PathBuf, storage: Option<PathBuf>) -> Self {
        Self {
            root,
            storage: Arc::new(RwLock::new(storage)),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where servers, their backups, the trash and `tmp/` are: the data folder, or the
    /// folder picked in Settings → Storage.
    pub fn storage_root(&self) -> PathBuf {
        self.custom_storage().unwrap_or_else(|| self.root.clone())
    }

    /// The folder picked in Settings → Storage, when it isn't the data folder.
    pub fn custom_storage(&self) -> Option<PathBuf> {
        self.storage
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Switches where servers are kept (a finished move).
    pub(crate) fn set_storage(&self, storage: Option<PathBuf>) {
        *self.storage.write().unwrap_or_else(|e| e.into_inner()) = storage;
    }

    /// Makes the data folder if it isn't there yet: on Unix only this user may open it
    /// (it holds the control socket, secrets and every server's files). One that's
    /// already there but open to others is closed to them. Call it before anything
    /// writes in the folder, logs included.
    pub fn ensure_root(&self) -> Result<()> {
        if self.root.is_dir() {
            #[cfg(unix)]
            tighten(&self.root);
            return Ok(());
        }
        if let Some(parent) = self.root.parent() {
            std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
        }
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(&self.root) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(Error::io("create folder", &self.root)(e)),
        }
    }

    /// Whether the data folder is inside the user's own profile (Windows), where other
    /// users can't read it. `RAPTR_HOME` can put it anywhere.
    pub fn in_user_profile(&self) -> bool {
        match std::env::var_os("USERPROFILE").filter(|p| !p.is_empty()) {
            Some(profile) => self.root.starts_with(profile),
            None => true,
        }
    }

    pub fn servers(&self) -> PathBuf {
        self.storage_root().join("servers")
    }

    pub fn server(&self, id: &str) -> PathBuf {
        self.servers().join(id)
    }

    /// A server's settings: `raptr.toml` in its folder, so the folder is the whole
    /// server. A container sees it read-only, and Raptr's file tools won't change it.
    pub fn config(&self, id: &str) -> PathBuf {
        self.server(id).join(crate::storage::store::CONFIG_FILE)
    }

    /// A server's record of the settings that decide what runs on this computer (see
    /// [`crate::storage::store`]). Outside its folder, where the server can't reach it.
    pub fn server_record(&self, id: &str) -> PathBuf {
        self.root.join("records").join(format!("{id}.toml"))
    }

    /// Where one version kept servers' settings (`<id>.toml` each), outside their
    /// folders. They're moved back on load.
    pub fn old_configs(&self) -> PathBuf {
        self.root.join("configs")
    }

    pub fn java_runtimes(&self) -> PathBuf {
        self.root.join("runtimes").join("java")
    }

    pub fn java_runtime(&self, major: u32) -> PathBuf {
        self.java_runtimes().join(major.to_string())
    }

    /// Every server's backups (and database hosts' dumps, `_db-<host>`).
    pub fn backups_root(&self) -> PathBuf {
        self.storage_root().join("backups")
    }

    /// A server's backups. Kept outside the server's folder, so they survive deleting it.
    pub fn backups(&self, id: &str) -> PathBuf {
        self.backups_root().join(id)
    }

    /// Every server's trash (see [`crate::storage::trash`]).
    pub fn trash_root(&self) -> PathBuf {
        self.storage_root().join("trash")
    }

    /// Imported Pterodactyl eggs, kept as the original JSON.
    pub fn eggs(&self) -> PathBuf {
        self.root.join("eggs")
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// Downloads, unpacked imports and staged uploads on their way into a server: next
    /// to the servers, so they go in with a rename.
    pub fn temp(&self) -> PathBuf {
        self.storage_root().join("tmp")
    }

    /// Each linked server's sync state, secrets and undo copies.
    pub fn blueprint(&self, id: &str) -> PathBuf {
        self.root.join("blueprints").join(id)
    }

    /// Git repos fetched for blueprints, and their snapshots.
    pub fn repos(&self) -> PathBuf {
        self.root.join("repos")
    }

    /// Plugins downloaded for blueprints, by hash.
    pub fn blueprint_cache(&self) -> PathBuf {
        self.root.join("cache").join("blueprint")
    }
}

/// The default data folder on this OS.
fn default_root() -> Result<PathBuf> {
    let base = directories::BaseDirs::new()
        .ok_or_else(|| Error::Other("couldn't find your home folder".into()))?;
    #[cfg(target_os = "macos")]
    let root = base.data_dir().join("Raptr");
    // Local, not Roaming: servers are big, and they belong to this computer. Not
    // `%LOCALAPPDATA%\Raptr`: that's the app's own install folder (Tauri's per-user
    // installer), and data must never share a folder with the app.
    #[cfg(windows)]
    let root = base.data_local_dir().join("Xena Studios").join("Raptr");
    #[cfg(not(any(target_os = "macos", windows)))]
    let root = base.data_dir().join("raptr");
    Ok(root)
}

/// The default folder of builds before 0.1.0.
fn legacy_root() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "raptr", "Raptr").map(|d| d.data_dir().to_path_buf())
}

/// Moves an old default data folder to the new place, when the new one isn't there yet
/// and no Raptr runs on the old one. Returns the folder to use: the old one when it
/// can't be moved now (it's tried again at the next start).
fn move_legacy(old: &Path, new: &Path) -> PathBuf {
    if std::fs::symlink_metadata(new).is_ok() || !old.is_dir() {
        return new.to_path_buf();
    }
    // An older build still running there keeps it until it quits.
    if let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(old.join("owner.lock"))
    {
        match file.try_lock() {
            Ok(()) => drop(file),
            Err(std::fs::TryLockError::WouldBlock) => return old.to_path_buf(),
            Err(std::fs::TryLockError::Error(_)) => {}
        }
    }
    // Its database hosts' containers and volumes are named after the folder's path:
    // they keep their names.
    let scope = crate::databases::host::scope(&Paths::with_storage(old.to_path_buf(), None));
    if let Some(parent) = new.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        eprintln!(
            "Raptr couldn't move its data folder to {}: {e}",
            new.display()
        );
        return old.to_path_buf();
    }
    match std::fs::rename(old, new) {
        Ok(()) => {
            if let Err(e) = crate::storage::version::keep_scope(new, &scope) {
                eprintln!(
                    "Raptr moved its data folder but couldn't note its databases' names: {e}"
                );
            }
            let _ = MOVED_FROM.set(old.to_path_buf());
            new.to_path_buf()
        }
        Err(e) => {
            eprintln!(
                "Raptr couldn't move its data folder from {} to {}: {e}; it uses the old place for now",
                old.display(),
                new.display()
            );
            old.to_path_buf()
        }
    }
}

/// Closes a data folder that other users can open (made by an older build, or by hand).
/// One that isn't ours, or a symlink, is left alone.
#[cfg(unix)]
fn tighten(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return;
    };
    if meta.is_dir() && meta.permissions().mode() & 0o077 != 0 {
        // Fails (and is left) when it belongs to someone else.
        let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700));
    }
}

/// Makes `folder` readable by its owner only, or checks one already there is ours
/// (owned like `ours`, not a symlink, closed to others).
#[cfg(unix)]
pub(crate) fn private_folder(folder: &Path, ours: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let _ = std::fs::DirBuilder::new().mode(0o700).create(folder);
    let uid = std::fs::metadata(ours)
        .map_err(Error::io("open", ours))?
        .uid();
    let meta = std::fs::symlink_metadata(folder).map_err(Error::io("create folder", folder))?;
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
        return Err(Error::Other(format!(
            "{} isn't a private folder of yours; delete it and try again.",
            folder.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_new_data_folder_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().join("deep/raptr"));
        paths.ensure_root().unwrap();
        let mode = std::fs::metadata(paths.root())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        // Again: nothing to do.
        paths.ensure_root().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_data_folder_open_to_others_is_closed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("raptr");
        std::fs::create_dir(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        Paths::at(root.clone()).ensure_root().unwrap();
        let mode = std::fs::metadata(&root).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn the_default_folder_is_named_raptr() {
        let root = default_root().unwrap();
        let name = root.file_name().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(name, "raptr");
        #[cfg(windows)]
        {
            assert!(!root.to_string_lossy().contains("Roaming"));
            // Not the installer's folder for the app (`%LOCALAPPDATA%\<productName>`).
            let base = directories::BaseDirs::new().unwrap();
            assert_ne!(root, base.data_local_dir().join("Raptr"));
            assert!(root.starts_with(base.data_local_dir()));
        }
    }

    #[test]
    fn an_old_default_folder_moves_to_the_new_place() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new/Raptr"));
        std::fs::create_dir_all(old.join("servers/smp")).unwrap();
        std::fs::write(old.join("settings.toml"), "theme = \"dark\"\n").unwrap();
        let scope = crate::databases::host::scope(&Paths::at(old.clone()));
        assert_eq!(move_legacy(&old, &new), new);
        assert!(!old.exists());
        assert!(new.join("servers/smp").is_dir());
        // Its database containers keep their names.
        assert_eq!(
            crate::databases::host::scope(&Paths::at(new.clone())),
            scope
        );
        // Nothing happens once the new one is there.
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(move_legacy(&old, &new), new);
        assert!(old.exists());
    }

    #[test]
    fn servers_backups_trash_and_tmp_follow_the_storage_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().join("data"));
        let copy = paths.clone();
        assert_eq!(paths.server("a"), dir.path().join("data/servers/a"));
        paths.set_storage(Some(dir.path().join("drive")));
        assert_eq!(copy.server("a"), dir.path().join("drive/servers/a"));
        assert_eq!(copy.backups("a"), dir.path().join("drive/backups/a"));
        assert_eq!(copy.trash_root(), dir.path().join("drive/trash"));
        assert_eq!(copy.temp(), dir.path().join("drive/tmp"));
        // The rest stays in the data folder.
        assert_eq!(copy.logs(), dir.path().join("data/logs"));
        assert_eq!(copy.blueprint("a"), dir.path().join("data/blueprints/a"));
    }
}

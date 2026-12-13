use std::path::{Path, PathBuf};

use crate::{Error, Result};

/// Where Raptr keeps its files.
///
/// - macOS: `~/Library/Application Support/dev.raptr.Raptr`
/// - Windows: `%APPDATA%\raptr\Raptr\data`
/// - Linux: `~/.local/share/raptr` (`$XDG_DATA_HOME/raptr`)
#[derive(Debug, Clone)]
pub struct Paths {
    root: PathBuf,
}

/// Points the data folder somewhere else (tests, a second copy, a server).
pub const HOME_VAR: &str = "RAPTR_HOME";
impl Paths {
    /// The platform's default data directory, or `RAPTR_HOME` if it's set.
    pub fn default_location() -> Result<Self> {
        if let Some(home) = std::env::var_os(HOME_VAR).filter(|h| !h.is_empty()) {
            return Ok(Self::at(PathBuf::from(home)));
        }
        let dirs = directories::ProjectDirs::from("dev", "raptr", "Raptr")
            .ok_or_else(|| Error::Other("couldn't find your home folder".into()))?;
        Ok(Self::at(dirs.data_dir().to_path_buf()))
    }

    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn servers(&self) -> PathBuf {
        self.root.join("servers")
    }

    pub fn server(&self, id: &str) -> PathBuf {
        self.servers().join(id)
    }

    /// A server's settings: `raptr.toml` in its folder, so the folder is the whole
    /// server. A container sees it read-only, and Raptr's file tools won't change it.
    pub fn config(&self, id: &str) -> PathBuf {
        self.server(id).join(crate::storage::store::CONFIG_FILE)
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

    /// A server's backups. Kept outside the server's folder, so they survive deleting it.
    pub fn backups(&self, id: &str) -> PathBuf {
        self.root.join("backups").join(id)
    }

    /// Imported Pterodactyl eggs, kept as the original JSON.
    pub fn eggs(&self) -> PathBuf {
        self.root.join("eggs")
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn temp(&self) -> PathBuf {
        self.root.join("tmp")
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

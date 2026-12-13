//! Servers on disk: one folder each, with its settings in the folder's `raptr.toml`.

use std::path::Path;

use crate::storage::paths::Paths;
use crate::{Error, Result, ServerConfig};

/// A server's settings, in its folder (and in an exported server).
pub const CONFIG_FILE: &str = "raptr.toml";

pub fn load_all(paths: &Paths) -> Result<Vec<ServerConfig>> {
    Ok(load_all_or_broken(paths)?.0)
}

/// Servers whose settings can't be read: their ids, and why.
pub(crate) type Broken = Vec<(String, String)>;

/// Every saved server, and those whose settings can't be read.
pub(crate) fn load_all_or_broken(paths: &Paths) -> Result<(Vec<ServerConfig>, Broken)> {
    let dir = paths.servers();
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(Error::io("read", &dir)(e)),
    };
    let mut servers = Vec::new();
    let mut broken = Vec::new();
    for entry in entries.flatten() {
        let folder = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        if !is_plain_file(&paths.config(&id)) && !is_plain_file(&old_config(paths, &id)) {
            continue;
        }
        match load(paths, &id) {
            Ok(config) => servers.push(config),
            Err(e) => {
                tracing::warn!("can't read the settings in {}: {e}", folder.display());
                let why = match &e {
                    Error::Config { message, .. } => message.lines().next().unwrap_or("").into(),
                    e => e.to_string(),
                };
                broken.push((id, why));
            }
        }
    }
    // Settings kept outside the folders by one version are all back in them now.
    let _ = std::fs::remove_dir(paths.old_configs());
    servers.sort_by_key(|s| s.name.to_lowercase());
    Ok((servers, broken))
}

pub fn load(paths: &Paths, id: &str) -> Result<ServerConfig> {
    let path = paths.config(id);
    move_back_into_folder(paths, id, &path)?;
    let mut config = read(&path)?;
    config.id = id.to_string();
    // Older versions kept a daily restart and automatic backups as settings.
    if crate::schedules::migrate_legacy(&mut config)
        && let Err(e) = write(&path, &config)
    {
        tracing::warn!(
            "couldn't save {} after moving old settings: {e}",
            path.display()
        );
    }
    Ok(config)
}

/// Reads settings from a file, such as the `raptr.toml` in an exported server.
pub fn read(path: &Path) -> Result<ServerConfig> {
    let text = std::fs::read_to_string(path).map_err(Error::io("read", path))?;
    toml::from_str(&text).map_err(|e| Error::Config {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

/// Where one version kept a server's settings, outside its folder.
fn old_config(paths: &Paths, id: &str) -> std::path::PathBuf {
    paths.old_configs().join(format!("{id}.toml"))
}

/// One version kept a server's settings outside its folder. Moves them back to `path`
/// (replacing any copy there: the outside one is the one that was used).
fn move_back_into_folder(paths: &Paths, id: &str, path: &Path) -> Result<()> {
    let old = old_config(paths, id);
    if !is_plain_file(&old) {
        return Ok(());
    }
    let bytes = std::fs::read(&old).map_err(Error::io("read", &old))?;
    write_atomic(path, &bytes)?;
    if let Err(e) = std::fs::remove_file(&old) {
        tracing::warn!("couldn't remove {}: {e}", old.display());
    }
    Ok(())
}

/// A file that isn't a symlink.
fn is_plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

pub fn save(paths: &Paths, config: &ServerConfig) -> Result<()> {
    let folder = paths.server(&config.id);
    std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
    write(&paths.config(&config.id), config)
}

/// The settings as they're saved.
pub fn to_text(config: &ServerConfig) -> Result<String> {
    toml::to_string_pretty(config).map_err(|e| Error::Other(e.to_string()))
}

fn write(path: &Path, config: &ServerConfig) -> Result<()> {
    write_atomic(path, to_text(config)?.as_bytes())
}

/// Writes `bytes` to `path` through a uniquely named temporary file in the same folder,
/// synced to disk before it's renamed over `path`, so a crash, a power cut or a
/// parallel writer never leaves a half-written file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_mode(path, bytes, None)
}

/// [`write_atomic`] for a file only this user may read (it holds a secret).
pub(crate) fn write_atomic_private(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_mode(path, bytes, Some(0o600))
}

fn write_atomic_mode(path: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(name);
    // A new file only: never write through something already there (a symlink).
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if let Some(mode) = mode {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    // On disk before the rename, so a power cut can't leave an empty or partial file
    // under the real name.
    let written = options.open(&tmp).and_then(|mut file| {
        std::io::Write::write_all(&mut file, bytes)?;
        file.sync_all()
    });
    if let Err(e) = written {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&tmp);
        }
        return Err(Error::io("write", &tmp)(e));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::io("write", path)(e)
    })?;
    // And the rename itself (Unix; Windows can't open a folder this way).
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(dir) = std::fs::File::open(if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        })
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// A folder name for `name` that isn't taken yet: "My SMP" becomes `my-smp`, then `my-smp-2`.
pub fn unique_id(paths: &Paths, name: &str) -> String {
    let mut base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "server" } else { base };
    let base: String = base.chars().take(40).collect();
    let mut id = base.clone();
    let mut n = 2;
    while paths.server(&id).exists() || old_config(paths, &id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_writes_replace_and_leave_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.toml");
        write_atomic(&file, b"one").unwrap();
        write_atomic(&file, b"two").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn loading_moves_old_settings_into_schedules_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::create_dir_all(paths.server("smp")).unwrap();
        let file = paths.config("smp");
        let old = "name = \"SMP\"\nrecipe = \"paper\"\nrestart_at = \"04:00\"\n\
                   [backups]\nevery_hours = 6\nkeep = 10\n";
        std::fs::write(&file, old).unwrap();
        let first = load(&paths, "smp").unwrap();
        assert_eq!(first.schedules.len(), 2);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("restart_at") && !saved.contains("every_hours"));
        // Loading again changes nothing.
        assert_eq!(load(&paths, "smp").unwrap().schedules, first.schedules);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    }

    #[test]
    fn settings_kept_outside_the_folder_move_back() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let folder = paths.server("smp");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(paths.old_configs()).unwrap();
        std::fs::write(
            paths.old_configs().join("smp.toml"),
            "name = \"SMP\"\nrecipe = \"paper\"\n",
        )
        .unwrap();
        // A stale copy in the folder loses to the one that was used.
        std::fs::write(
            folder.join(CONFIG_FILE),
            "name = \"Old\"\nrecipe = \"paper\"\n",
        )
        .unwrap();
        let all = load_all(&paths).unwrap();
        assert_eq!((all[0].id.as_str(), all[0].name.as_str()), ("smp", "SMP"));
        assert!(folder.join(CONFIG_FILE).is_file());
        assert!(!paths.old_configs().exists());
    }

    #[test]
    fn ids_are_slugs_and_unique() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        assert_eq!(unique_id(&paths, "My  SMP!"), "my-smp");
        std::fs::create_dir_all(paths.server("my-smp")).unwrap();
        assert_eq!(unique_id(&paths, "My SMP"), "my-smp-2");
        assert_eq!(unique_id(&paths, "???"), "server");
    }
}

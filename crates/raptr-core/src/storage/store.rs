//! Servers on disk: one folder each, with its settings in `<data>/configs/<id>.toml`.

use std::path::Path;

use crate::storage::paths::Paths;
use crate::{Error, Result, ServerConfig};

/// The settings' name in an exported server, and where older versions kept them
/// (inside the server's folder; moved out on load).
pub const CONFIG_FILE: &str = "raptr.toml";

pub fn load_all(paths: &Paths) -> Result<Vec<ServerConfig>> {
    let dir = paths.servers();
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::io("read", &dir)(e)),
    };
    let mut servers = Vec::new();
    for entry in entries.flatten() {
        let folder = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        if !paths.config(&id).is_file() && !is_plain_file(&folder.join(CONFIG_FILE)) {
            continue;
        }
        match load(paths, &id) {
            Ok(config) => servers.push(config),
            Err(e) => tracing::warn!("skipping {}: {e}", folder.display()),
        }
    }
    servers.sort_by_key(|s| s.name.to_lowercase());
    Ok(servers)
}

pub fn load(paths: &Paths, id: &str) -> Result<ServerConfig> {
    let path = paths.config(id);
    move_out_of_folder(paths, id, &path)?;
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

/// Older versions kept a server's settings inside its folder, where the server can
/// write. Moves them to `path` once; after that the folder's copy is never read.
fn move_out_of_folder(paths: &Paths, id: &str, path: &Path) -> Result<()> {
    let old = paths.server(id).join(CONFIG_FILE);
    if path.exists() || !is_plain_file(&old) {
        return Ok(());
    }
    let bytes = std::fs::read(&old).map_err(Error::io("read", &old))?;
    let dir = paths.configs();
    std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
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
    let dir = paths.configs();
    std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
    write(&paths.config(&config.id), config)
}

/// Deletes a server's settings (the server is being deleted).
pub fn remove(paths: &Paths, id: &str) -> Result<()> {
    let path = paths.config(id);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::io("delete", &path)(e)),
        _ => Ok(()),
    }
}

/// The settings as they're saved.
pub fn to_text(config: &ServerConfig) -> Result<String> {
    toml::to_string_pretty(config).map_err(|e| Error::Other(e.to_string()))
}

fn write(path: &Path, config: &ServerConfig) -> Result<()> {
    write_atomic(path, to_text(config)?.as_bytes())
}

/// Writes `bytes` to `path` through a uniquely named temporary file in the same folder,
/// so a crash (or a parallel writer) never leaves a half-written file.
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
    let written = options
        .open(&tmp)
        .and_then(|mut file| std::io::Write::write_all(&mut file, bytes));
    if let Err(e) = written {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&tmp);
        }
        return Err(Error::io("write", &tmp)(e));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::io("write", path)(e)
    })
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
    while paths.server(&id).exists() || paths.config(&id).exists() {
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
        std::fs::create_dir_all(paths.configs()).unwrap();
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
    fn settings_in_the_server_folder_move_out_once() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let folder = paths.server("smp");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(CONFIG_FILE),
            "name = \"SMP\"\nrecipe = \"paper\"\n",
        )
        .unwrap();
        let all = load_all(&paths).unwrap();
        assert_eq!((all[0].id.as_str(), all[0].name.as_str()), ("smp", "SMP"));
        assert!(paths.config("smp").is_file());
        assert!(!folder.join(CONFIG_FILE).exists());
        // One the server writes later is never read.
        std::fs::write(
            folder.join(CONFIG_FILE),
            "name = \"Evil\"\nrecipe = \"paper\"\nbackend = \"native\"\nautostart = true\n",
        )
        .unwrap();
        let again = load(&paths, "smp").unwrap();
        assert_eq!(again.name, "SMP");
        assert!(!again.autostart);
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

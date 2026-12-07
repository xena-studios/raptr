//! Servers on disk: one folder each, with `raptr.toml` as the source of truth.

use std::path::Path;

use crate::storage::paths::Paths;
use crate::{Error, Result, ServerConfig};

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
        if !folder.join(CONFIG_FILE).is_file() {
            continue;
        }
        match load(&folder) {
            Ok(config) => servers.push(config),
            Err(e) => tracing::warn!("skipping {}: {e}", folder.display()),
        }
    }
    servers.sort_by_key(|s| s.name.to_lowercase());
    Ok(servers)
}

pub fn load(folder: &Path) -> Result<ServerConfig> {
    let path = folder.join(CONFIG_FILE);
    let text = std::fs::read_to_string(&path).map_err(Error::io("read", &path))?;
    let mut config: ServerConfig = toml::from_str(&text).map_err(|e| Error::Config {
        path: path.clone(),
        message: e.to_string(),
    })?;
    config.id = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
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

pub fn save(paths: &Paths, config: &ServerConfig) -> Result<()> {
    let folder = paths.server(&config.id);
    std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
    write(&folder.join(CONFIG_FILE), config)
}

fn write(path: &Path, config: &ServerConfig) -> Result<()> {
    let text = toml::to_string_pretty(config).map_err(|e| Error::Other(e.to_string()))?;
    write_atomic(path, text.as_bytes())
}

/// Writes `bytes` to `path` through a uniquely named temporary file in the same folder,
/// so a crash (or a parallel writer) never leaves a half-written file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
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
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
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
    while paths.server(&id).exists() {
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
        let file = dir.path().join(CONFIG_FILE);
        let old = "name = \"SMP\"\nrecipe = \"paper\"\nrestart_at = \"04:00\"\n\
                   [backups]\nevery_hours = 6\nkeep = 10\n";
        std::fs::write(&file, old).unwrap();
        let first = load(dir.path()).unwrap();
        assert_eq!(first.schedules.len(), 2);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("restart_at") && !saved.contains("every_hours"));
        // Loading again changes nothing.
        assert_eq!(load(dir.path()).unwrap().schedules, first.schedules);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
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

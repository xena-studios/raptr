//! What Raptr keeps about databases: `<data>/databases/state.json` (hosts, databases,
//! links; never passwords, which are in `secrets`), and each host's live state.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::{Database, DbHost, HostState, Link};
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// The saved part.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DbState {
    #[serde(default)]
    pub hosts: Vec<DbHost>,
    #[serde(default)]
    pub databases: Vec<Database>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Databases' read-only users.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readers: Vec<Reader>,
    /// Patch updates under way (the journal): one Raptr closed during is finished, or
    /// rolled back, before the host runs again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<super::updates::PatchUnderWay>,
}

/// A database's read-only user (its password is in `secrets`, `reader:<database>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reader {
    pub database: String,
    pub user: String,
    /// RFC 3339.
    pub created: String,
    /// Taken away, but kept as a PostgreSQL role that can't sign in (older backups may
    /// grant it something).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// Made by the browser for its read-only queries, not asked for: not shown, and
    /// shown (kept as it is) when one is asked for.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
}

impl Reader {
    /// Whether it's there for the person (asked for, and not taken away).
    pub fn shown(&self) -> bool {
        !self.removed && !self.internal
    }
}

impl DbState {
    /// The patch update under way for `host`, if any.
    pub fn patch(&self, host: &str) -> Option<&super::updates::PatchUnderWay> {
        self.patches.iter().find(|p| p.host == host)
    }

    pub fn host(&self, id: &str) -> Option<&DbHost> {
        self.hosts.iter().find(|h| h.id == id)
    }

    pub fn database(&self, id: &str) -> Option<&Database> {
        self.databases.iter().find(|d| d.id == id)
    }

    /// A database's read-only user (a removed one too).
    pub fn reader(&self, database: &str) -> Option<&Reader> {
        self.readers.iter().find(|r| r.database == database)
    }

    /// The links of a server, in the order they were made.
    pub fn links_of(&self, server: &str) -> Vec<&Link> {
        self.links.iter().filter(|l| l.server == server).collect()
    }

    /// The servers a database is linked to.
    pub fn servers_of(&self, database: &str) -> Vec<&Link> {
        self.links
            .iter()
            .filter(|l| l.database == database)
            .collect()
    }
}

/// A host's live state, not saved.
#[derive(Debug, Clone)]
pub struct Live {
    pub state: HostState,
    pub last_error: Option<String>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            state: HostState::Stopped,
            last_error: None,
        }
    }
}

/// Databases' part of the engine: the saved state behind one lock, and each host's
/// live state.
#[derive(Debug, Default)]
pub struct Dbs {
    pub(crate) state: Mutex<DbState>,
    pub(crate) live: Mutex<HashMap<String, Live>>,
    /// Held while a host is started, stopped, changed or deleted, so two of those never
    /// overlap for one host. Per host id.
    pub(crate) host_locks: Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
    /// Raptr's forwarders for hosts open to other computers.
    pub(crate) reach: super::reach::Forwarders,
    /// The hosts whose running container has TLS (it started with the host's
    /// certificate).
    pub(crate) tls: Mutex<std::collections::HashSet<String>>,
}

pub fn dir(paths: &Paths) -> PathBuf {
    paths.root().join("databases")
}

fn file(paths: &Paths) -> PathBuf {
    dir(paths).join("state.json")
}

impl Dbs {
    /// Reads the saved state (empty when there's none yet). A file that can't be read is
    /// kept as `state.json.bak` and Raptr starts with none, rather than not starting.
    pub fn load(paths: &Paths) -> Result<Self> {
        let path = file(paths);
        let mut state: DbState = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(state) => state,
                Err(e) => {
                    let backup = path.with_extension("json.bak");
                    tracing::warn!(
                        "databases/state.json couldn't be read ({e}); keeping it as {} and \
                         starting with no database hosts (their containers and volumes are \
                         untouched)",
                        backup.display()
                    );
                    let _ = std::fs::rename(&path, &backup);
                    DbState::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DbState::default(),
            Err(e) => return Err(Error::io("read", path)(e)),
        };
        // Hosts saved before their image was recorded run the one pinned then.
        for h in state.hosts.iter_mut().filter(|h| h.image.is_empty()) {
            h.image = super::engines::spec(h.engine).image.to_string();
        }
        Ok(Self {
            state: Mutex::new(state),
            ..Self::default()
        })
    }

    /// A copy of the saved state.
    pub fn snapshot(&self) -> DbState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Changes the saved state and writes it, all or nothing.
    pub fn modify<T>(
        &self,
        paths: &Paths,
        change: impl FnOnce(&mut DbState) -> Result<T>,
    ) -> Result<T> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = state.clone();
        let out = change(&mut next)?;
        let dir = dir(paths);
        std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
        let bytes = serde_json::to_vec_pretty(&next).expect("state serializes");
        crate::storage::store::write_atomic(&file(paths), &bytes)?;
        *state = next;
        Ok(out)
    }

    pub fn live(&self, host: &str) -> Live {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(host)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_live(&self, host: &str, state: HostState, last_error: Option<String>) {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(host.to_string(), Live { state, last_error });
    }

    /// Whether the host's running container has TLS.
    pub fn has_tls(&self, host: &str) -> bool {
        self.tls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(host)
    }

    pub fn set_tls(&self, host: &str, on: bool) {
        let mut tls = self.tls.lock().unwrap_or_else(|e| e.into_inner());
        if on {
            tls.insert(host.to_string());
        } else {
            tls.remove(host);
        }
    }

    /// The lock to hold while changing one host.
    pub fn host_lock(&self, host: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        self.host_locks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(host.to_string())
            .or_default()
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_saved_before_images_were_recorded_run_the_one_pinned_then() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::create_dir_all(super::dir(&paths)).unwrap();
        let old = r#"{"hosts":[{"id":"mariadb","name":"MariaDB","engine":"mariadb","version":"11.4",
            "port":13306,"memory_mb":512,"created":"2026-12-01T00:00:00Z"}]}"#;
        std::fs::write(file(&paths), old).unwrap();
        let h = Dbs::load(&paths).unwrap().snapshot().hosts[0].clone();
        assert_eq!(
            h.image,
            super::super::engines::spec(super::super::DbEngine::Mariadb).image
        );
        assert_eq!((h.volume, h.previous), (None, None));
    }

    #[test]
    fn an_unreadable_state_is_kept_aside_and_raptr_starts_anyway() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::create_dir_all(super::dir(&paths)).unwrap();
        std::fs::write(file(&paths), r#"{"hosts":[{"id":"mar"#).unwrap();
        let dbs = Dbs::load(&paths).unwrap();
        assert_eq!(dbs.snapshot(), DbState::default());
        let kept = std::fs::read_to_string(super::dir(&paths).join("state.json.bak")).unwrap();
        assert_eq!(kept, r#"{"hosts":[{"id":"mar"#);
        assert!(!file(&paths).exists());
    }

    #[test]
    fn state_saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let dbs = Dbs::load(&paths).unwrap();
        assert_eq!(dbs.snapshot(), DbState::default());
        dbs.modify(&paths, |s| {
            s.links.push(Link {
                database: "mariadb/a".into(),
                server: "survival".into(),
                label: "luckperms".into(),
                plugins: vec![],
            });
            Ok(())
        })
        .unwrap();
        // A failed change leaves nothing behind.
        let failed: Result<()> = dbs.modify(&paths, |s| {
            s.links.clear();
            Err(Error::Other("no".into()))
        });
        assert!(failed.is_err());
        let again = Dbs::load(&paths).unwrap();
        assert_eq!(again.snapshot().links_of("survival").len(), 1);
    }
}

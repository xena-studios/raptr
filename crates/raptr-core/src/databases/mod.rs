//! Databases (decision 0010): database hosts Raptr runs in containers (MariaDB, MySQL,
//! PostgreSQL, Valkey and MongoDB),
//! the databases in them (each with its own user), and their links to the servers that
//! use them.
//!
//! - `store`: what's saved, `<data>/databases/state.json`.
//! - `secrets`: passwords, sealed in `<data>/databases/secrets.json`.
//! - `engines`: what each engine needs (image, setup, SQL, dump and restore).
//! - `host`: a host's container, volume, network and port; start, stop, wait.
//! - `dumps`: backups of a host, in Raptr's backup store; databases in servers' backups,
//!   and putting one database back alone.
//! - `imports`: importing a `.sql` / `.sql.gz` file, exporting one.
//! - `jobs`: imports', exports' and host backups' progress, and cancelling them.
//! - `metrics`: a host's numbers (CPU, memory, disk, connections), while someone looks.
//! - `alerts`: a host's activity, and alerts when it's down, its disk nearly full, its
//!   connections near the most, or a scheduled backup failed.
//! - `doctor`: `raptr doctor`'s database checks.
//! - `servers`: what a linked server gets (environment, `{{db.*}}`, start order).
//! - `plugins`: "Use for LuckPerms": writing a plugin's settings, moving its data.
//! - `versions`: the versions table, each tested release pinned by digest.
//! - `updates`: patch updates in place, major moves into a new volume, Go back.
//! - `reach`: opening a host to other computers (off by default), with an allowlist
//!   (`allow`) checked by Raptr's own forwarder, and TLS with a CA per host (`tls`).
//! - `api`: the [`crate::Core`] methods the app, CLI and AI tools call.
//! - `browse`: the browser (tables, rows, SQL, keys) and read-only users.

pub mod alerts;
pub mod allow;
pub mod api;
pub mod browse;
pub mod doctor;
pub mod dumps;
pub mod engines;
pub mod host;
pub mod imports;
pub mod jobs;
pub mod metrics;
pub mod plugins;
pub mod reach;
pub mod secrets;
pub mod servers;
pub mod store;
pub mod tls;
pub mod updates;
pub mod versions;

use serde::{Deserialize, Serialize};

/// The database engines Raptr runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbEngine {
    Mariadb,
    /// MySQL 8.4 LTS: MariaDB's habits, with MySQL's own clients and SQL where they differ.
    Mysql,
    Postgres,
    /// Redis-compatible: one keyspace, so one database per host.
    Valkey,
    /// A document database: collections of documents, not tables.
    Mongodb,
}

impl DbEngine {
    pub fn name(self) -> &'static str {
        match self {
            DbEngine::Mariadb => "MariaDB",
            DbEngine::Mysql => "MySQL",
            DbEngine::Postgres => "PostgreSQL",
            DbEngine::Valkey => "Valkey",
            DbEngine::Mongodb => "MongoDB",
        }
    }

    /// Its id in Raptr's settings and the start of its hosts' ids: `mariadb`.
    pub fn id(self) -> &'static str {
        match self {
            DbEngine::Mariadb => "mariadb",
            DbEngine::Mysql => "mysql",
            DbEngine::Postgres => "postgres",
            DbEngine::Valkey => "valkey",
            DbEngine::Mongodb => "mongodb",
        }
    }

    /// MariaDB or MySQL: the same protocol, SQL and habits, with their own clients
    /// ([`engines::client`]) where they differ.
    pub fn mysql_like(self) -> bool {
        matches!(self, DbEngine::Mariadb | DbEngine::Mysql)
    }

    /// The engine called `id` ([`DbEngine::id`]; `postgresql`, `redis` and `mongo` too).
    pub fn from_id(id: &str) -> Option<DbEngine> {
        match id.trim().to_lowercase().as_str() {
            "mariadb" => Some(DbEngine::Mariadb),
            "mysql" => Some(DbEngine::Mysql),
            "postgres" | "postgresql" => Some(DbEngine::Postgres),
            "valkey" | "redis" => Some(DbEngine::Valkey),
            "mongodb" | "mongo" => Some(DbEngine::Mongodb),
            _ => None,
        }
    }
}

impl From<DbEngine> for crate::protocol::DbEngine {
    fn from(e: DbEngine) -> Self {
        match e {
            DbEngine::Mariadb => crate::protocol::DbEngine::Mariadb,
            DbEngine::Mysql => crate::protocol::DbEngine::Mysql,
            DbEngine::Postgres => crate::protocol::DbEngine::Postgres,
            DbEngine::Valkey => crate::protocol::DbEngine::Valkey,
            DbEngine::Mongodb => crate::protocol::DbEngine::Mongodb,
        }
    }
}

/// A database host: one container running one engine, with its own volume and network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbHost {
    /// Short, stable, `[a-z0-9-]`: `mariadb`, `mariadb-2`. Names the container
    /// (`raptr-db-<id>`), volume (`raptr-db-<id>`) and network (`raptr-db-<id>`).
    pub id: String,
    /// What people call it: "MariaDB".
    pub name: String,
    pub engine: DbEngine,
    /// The version line: "11.4".
    pub version: String,
    /// The exact image it runs, pinned by digest (one of `versions`' releases). Hosts
    /// saved before it was recorded run `EngineSpec::image`, filled in when loaded.
    #[serde(default)]
    pub image: String,
    /// Its volume, when not the one named like its container (after a major move).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    /// What it ran before a major move, kept 7 days for "Go back".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Previous>,
    /// Published on 127.0.0.1 only, from Raptr's range (13306+ for MariaDB, 14306+ for
    /// MySQL, 15432+ for PostgreSQL, 16379+ for Valkey, 19017+ for MongoDB).
    pub port: u16,
    pub memory_mb: u32,
    /// Don't stop it after its last linked server stops.
    #[serde(default)]
    pub keep_running: bool,
    /// The volume's identity when it was made (a label Raptr writes into it), to notice
    /// when the container engine lost it.
    #[serde(default)]
    pub volume_mark: Option<String>,
    /// The mark of a volume a setup made but didn't finish (Raptr closed during it): that
    /// volume is Raptr's own and holds nothing, so the next setup may replace it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_mark: Option<String>,
    /// Its volume was found gone or replaced: it won't start until a backup is restored
    /// or the volume it had is kept. Saved, so a relaunch still knows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub data_gone: bool,
    /// Who else may connect, from other computers (off unless asked).
    #[serde(default, skip_serializing_if = "reach::Reach::is_default")]
    pub reach: reach::Reach,
    /// Valkey's TLS port on 127.0.0.1, once it has TLS (where Raptr's forwarder sends
    /// other computers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_port: Option<u16>,
    /// RFC 3339.
    pub created: String,
}

#[cfg(test)]
impl DbHost {
    /// A MariaDB 11.4 host for tests, on port 13306, with nothing else set: tests change
    /// what they need with `DbHost { .., ..DbHost::test() }`.
    pub(crate) fn test() -> Self {
        DbHost {
            id: "mariadb".into(),
            name: "MariaDB".into(),
            engine: DbEngine::Mariadb,
            version: "11.4".into(),
            image: String::new(),
            volume: None,
            previous: None,
            port: 13306,
            memory_mb: 512,
            keep_running: false,
            volume_mark: None,
            setup_mark: None,
            data_gone: false,
            reach: Default::default(),
            tls_port: None,
            created: String::new(),
        }
    }
}

/// A host's version and volume from before a major move, kept for "Go back" until
/// `until`, then its volume is removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Previous {
    pub version: String,
    pub image: String,
    /// Its volume (`None`: the one named like the container).
    #[serde(default)]
    pub volume: Option<String>,
    #[serde(default)]
    pub volume_mark: Option<String>,
    /// RFC 3339.
    pub until: String,
    /// False while the move is under way: a move cut short (Raptr closed) is undone at
    /// the next launch, since the new volume may not hold everything yet.
    #[serde(default)]
    pub done: bool,
}

/// A database in a host, with its own user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Database {
    /// Stable id: `<host>/<name>`.
    pub id: String,
    pub host: String,
    /// The database's name in the engine: `survival_luckperms`, `[a-z0-9_]`, ≤ 64.
    pub name: String,
    /// Its user in the engine: same as `name` (≤ 32 for MariaDB: cut, made unique). A
    /// Valkey host's only user.
    pub user: String,
    /// RFC 3339.
    pub created: String,
}

/// A server that uses a database, and the label it knows it by (`luckperms`): its
/// environment's prefix (`LUCKPERMS_DB_HOST`) and its templates' name
/// (`{{db.luckperms.host}}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub database: String,
    pub server: String,
    /// `[a-z0-9_]`, unique per server.
    pub label: String,
    /// Plugins whose settings Raptr writes for this link (`luckperms`), kept in step
    /// when the password or port changes.
    #[serde(default)]
    pub plugins: Vec<String>,
}

/// What a host is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostState {
    Stopped,
    Starting,
    Running,
    Stopping,
    /// It didn't start or stopped by itself (see its last error).
    Failed,
    /// Its volume is gone (the container engine was reset or switched): restore a dump.
    DataGone,
    /// No container engine is running.
    NoEngine,
}

/// How to reach a database, for one server or for this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    /// `127.0.0.1` for native servers and this computer; `db-<host>` for container
    /// servers on the host's network.
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
}

impl Connection {
    /// `mysql://user:password@host:port/database` (MariaDB and MySQL), `postgres://…`
    /// (PostgreSQL), `redis://user:password@host:port` (Valkey, which has no database
    /// names), `mongodb://user:password@host:port/database?authSource=database` (MongoDB:
    /// each database's users live in that database).
    pub fn url(&self, engine: DbEngine) -> String {
        self.url_with(engine, Some(&self.password))
    }

    /// [`Connection::url`] without the password.
    pub fn url_without_password(&self, engine: DbEngine) -> String {
        self.url_with(engine, None)
    }

    fn url_with(&self, engine: DbEngine, password: Option<&str>) -> String {
        let account = match password {
            Some(p) => format!("{}:{p}", self.user),
            None => self.user.clone(),
        };
        let at = format!("{account}@{}:{}", self.host, self.port);
        match engine {
            DbEngine::Mariadb | DbEngine::Mysql => format!("mysql://{at}/{}", self.database),
            DbEngine::Postgres => format!("postgres://{at}/{}", self.database),
            DbEngine::Valkey => format!("redis://{at}"),
            DbEngine::Mongodb => format!("mongodb://{at}/{db}?authSource={db}", db = self.database),
        }
    }
}

/// Labels, database and user names: lowercase letters, digits and `_`, starting with a
/// letter, at most `max` long.
pub fn checked_name(text: &str, max: usize) -> crate::Result<String> {
    let name = text.trim().to_lowercase().replace(['-', ' '], "_");
    let ok = !name.is_empty()
        && name.len() <= max
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(name)
    } else {
        Err(crate::Error::InvalidState(format!(
            "\"{}\" won't do: use letters, digits and _, starting with a letter (at most {max}).",
            text.trim()
        )))
    }
}

/// Names the engines keep for themselves (their own databases and users, Valkey's
/// `default` user, MongoDB's `admin`, `local` and `config`), never a database's or its
/// user's: `pg_` is PostgreSQL's too.
const RESERVED: &[&str] = &[
    "mysql",
    "sys",
    "information_schema",
    "performance_schema",
    "postgres",
    "template0",
    "template1",
    "public",
    "none",
    "root",
    "healthcheck",
    "default",
];

/// MongoDB's own databases: never a MongoDB database's name (other engines' databases
/// may be called so).
const MONGODB_RESERVED: &[&str] = &["admin", "local", "config"];

/// Whether `name` (checked, lowercase) is one an engine keeps for itself.
pub fn reserved_name(name: &str) -> bool {
    RESERVED.contains(&name) || name.starts_with("pg_")
}

/// [`reserved_name`], and the names `engine` keeps besides (MongoDB's `admin`, `local`
/// and `config`).
pub fn reserved_name_for(engine: DbEngine, name: &str) -> bool {
    reserved_name(name) || (engine == DbEngine::Mongodb && MONGODB_RESERVED.contains(&name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_names_are_reserved() {
        for name in [
            "mysql",
            "sys",
            "information_schema",
            "performance_schema",
            "postgres",
            "template0",
            "template1",
            "pg_anything",
            "default",
        ] {
            assert!(reserved_name(name), "{name}");
            assert!(reserved_name_for(DbEngine::Mongodb, name), "{name}");
        }
        for name in ["luckperms", "mysql_data", "pgdata", "postgres2", "system"] {
            assert!(!reserved_name(name), "{name}");
        }
        // MongoDB's own databases are its alone to keep.
        for name in ["admin", "local", "config"] {
            assert!(reserved_name_for(DbEngine::Mongodb, name), "{name}");
            assert!(!reserved_name(name), "{name}");
            for other in [
                DbEngine::Mariadb,
                DbEngine::Mysql,
                DbEngine::Postgres,
                DbEngine::Valkey,
            ] {
                assert!(!reserved_name_for(other, name), "{other:?} {name}");
            }
        }
    }

    #[test]
    fn names_are_plain() {
        assert_eq!(checked_name("LuckPerms", 32).unwrap(), "luckperms");
        assert_eq!(checked_name("my-db 2", 32).unwrap(), "my_db_2");
        assert!(checked_name("2fast", 32).is_err());
        assert!(checked_name("x;drop", 32).is_err());
        assert!(checked_name(&"a".repeat(33), 32).is_err());
    }

    #[test]
    fn connection_urls() {
        let c = Connection {
            host: "127.0.0.1".into(),
            port: 13306,
            database: "survival_luckperms".into(),
            user: "survival_luckperms".into(),
            password: "pw".into(),
        };
        assert_eq!(
            c.url(DbEngine::Mariadb),
            "mysql://survival_luckperms:pw@127.0.0.1:13306/survival_luckperms"
        );
        assert_eq!(
            c.url(DbEngine::Postgres),
            "postgres://survival_luckperms:pw@127.0.0.1:13306/survival_luckperms"
        );
        assert_eq!(
            c.url(DbEngine::Valkey),
            "redis://survival_luckperms:pw@127.0.0.1:13306"
        );
        assert_eq!(
            c.url(DbEngine::Mongodb),
            "mongodb://survival_luckperms:pw@127.0.0.1:13306/survival_luckperms?authSource=survival_luckperms"
        );
        assert_eq!(
            c.url_without_password(DbEngine::Postgres),
            "postgres://survival_luckperms@127.0.0.1:13306/survival_luckperms"
        );
    }

    #[test]
    fn engines_by_id() {
        for e in [
            DbEngine::Mariadb,
            DbEngine::Mysql,
            DbEngine::Postgres,
            DbEngine::Valkey,
            DbEngine::Mongodb,
        ] {
            assert_eq!(DbEngine::from_id(e.id()), Some(e));
        }
        assert_eq!(DbEngine::from_id("PostgreSQL"), Some(DbEngine::Postgres));
        assert_eq!(DbEngine::from_id("MySQL"), Some(DbEngine::Mysql));
        assert_eq!(DbEngine::from_id("mongo"), Some(DbEngine::Mongodb));
        assert_eq!(DbEngine::from_id("cassandra"), None);
    }
}

//! What each engine needs: its image (pinned by multi-arch index digest), port, default
//! memory and settings sized to it, how it's set up so its admin can only sign in from
//! inside the container, and the commands (run in the container with `exec`, SQL and
//! passwords on stdin, never as arguments) to make and drop a database and its user,
//! change a password, check it answers, dump and restore.
//!
//! - **MariaDB**'s admin is `root@localhost` only (`MARIADB_ROOT_HOST=localhost`), with a
//!   random password given at setup through `MARIADB_ROOT_PASSWORD_FILE`. Raptr signs in
//!   as it over the container's own socket with an option file (`/etc/raptr/root.cnf`,
//!   0600, root's).
//! - **MySQL** is set up like MariaDB (`MYSQL_ROOT_HOST=localhost`,
//!   `MYSQL_ROOT_PASSWORD_FILE`, the same option file), with its own clients (`mysql`,
//!   `mysqldump`, `mysqlcheck`). Its users sign in with `mysql_native_password`, turned
//!   back on with `--mysql-native-password=ON`: MySQL 8.4's default
//!   (`caching_sha2_password`) wants TLS or the server's RSA key from old Java drivers,
//!   which plugins bundle and set up without either.
//! - **PostgreSQL**'s admin is `postgres`, refused from every address by Raptr's
//!   `pg_hba.conf`: it signs in only over the container's own socket, with a password
//!   given at setup through `POSTGRES_PASSWORD_FILE` and a password file
//!   (`/etc/raptr/pgpass`, 0600, root's). Each database's user owns it, and `PUBLIC` may
//!   neither connect to it nor create in its schema.
//! - **Valkey** has one keyspace, so a host holds one database. Its `default` user is off
//!   and its only user is the database's, from an ACL file Raptr writes at every start
//!   (passwords as SHA-256, never in plain). There's no admin: Raptr's own commands sign
//!   in as that user, with `AUTH` on stdin. A change of user or password is a new ACL
//!   file, read again at once (`ACL LOAD`) where it can be, else with a restart.
//! - **MongoDB**'s admin is `root` in `admin`, made by Raptr itself (not the image's
//!   `MONGO_INITDB_*`) through MongoDB's localhost exception the first time Raptr's
//!   commands run, and allowed to sign in from inside the container only
//!   (`authenticationRestrictions` with `clientSource` 127.0.0.1). Its password is in a
//!   script `mongosh` loads (`/etc/raptr/root.js`, 0600, root's) and a config file the
//!   database tools read (`/etc/raptr/tools.yaml`). Raptr's commands are JavaScript fed
//!   to `mongosh` on stdin, every value in them a JSON string, never code. Each
//!   database's users live in that database (`authSource` is the database itself), with
//!   `readWrite` and `dbAdmin` on it and nothing else.
//!
//! The password is never an environment variable or a command-line argument.

use sha2::{Digest as _, Sha256};

use super::DbEngine;

/// What Raptr needs to know about an engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineSpec {
    /// Pinned by its multi-arch index digest: `name:tag@sha256:…`.
    pub image: &'static str,
    /// The version line people see: "11.4".
    pub version: &'static str,
    /// The port inside the container.
    pub port: u16,
    /// The first port of Raptr's range for it on this computer.
    pub first_port: u16,
    pub default_memory_mb: u32,
    /// The least memory it runs well in.
    pub min_memory_mb: u32,
    /// Where its volume goes inside the container (with Raptr's mark in it).
    pub data_dir: &'static str,
    /// A file, relative to `data_dir`, that every set-up data folder has: a volume with
    /// it holds data.
    pub data_file: &'static str,
    /// How long it gets to stop before it's killed.
    pub stop_timeout_secs: i32,
    /// The longest database name and user name it takes.
    pub max_name: usize,
    pub max_user: usize,
}

/// MariaDB 11.4 LTS (11.4.14 when pinned).
const MARIADB: EngineSpec = EngineSpec {
    image: "mariadb:11.4@sha256:221c31c85c2243416cd7067326bc803694243bcf1d1edd3e655bee3e3124a476",
    version: "11.4",
    port: 3306,
    first_port: 13306,
    default_memory_mb: 512,
    min_memory_mb: 256,
    data_dir: "/var/lib/mysql",
    data_file: "aria_log_control",
    stop_timeout_secs: 60,
    max_name: 64,
    max_user: 32,
};

/// MySQL 8.4 LTS (8.4.11 when pinned). Its range starts where MariaDB's 1000 ends.
const MYSQL: EngineSpec = EngineSpec {
    image: "mysql:8.4@sha256:0f51e63e537a1f176423fa03ef559aabe6fa4372a53160a44bc7e75da7d15364",
    version: "8.4",
    port: 3306,
    first_port: 14306,
    default_memory_mb: 512,
    min_memory_mb: 256,
    data_dir: "/var/lib/mysql",
    data_file: "mysql.ibd",
    stop_timeout_secs: 60,
    max_name: 64,
    max_user: 32,
};

/// PostgreSQL 17 (17.12 when pinned). Its data is in a folder of the volume, since
/// `initdb` wants an empty one and the volume holds Raptr's mark.
const POSTGRES: EngineSpec = EngineSpec {
    image: "postgres:17@sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9",
    version: "17",
    port: 5432,
    first_port: 15432,
    default_memory_mb: 512,
    min_memory_mb: 256,
    data_dir: "/var/lib/postgresql/data",
    data_file: "pgdata/PG_VERSION",
    stop_timeout_secs: 60,
    max_name: 63,
    max_user: 63,
};

/// Valkey 8.1 (8.1.11 when pinned).
const VALKEY: EngineSpec = EngineSpec {
    image: "valkey/valkey:8@sha256:8f836008e0986c36adf50da714c7060cf689dbb335f61fe077939d90fa650809",
    version: "8.1",
    port: 6379,
    first_port: 16379,
    default_memory_mb: 128,
    min_memory_mb: 64,
    data_dir: "/data",
    data_file: "dump.rdb",
    stop_timeout_secs: 60,
    max_name: 64,
    max_user: 64,
};

/// MongoDB 8.0 (8.0.38 when pinned). The official image's licence is the SSPL.
const MONGODB: EngineSpec = EngineSpec {
    image: "mongo:8.0@sha256:9441accde1ef1963cd2c03f8b375d0e68fd0eec1ee087fb5735a4a688023e4f4",
    version: "8.0",
    port: 27017,
    first_port: 19017,
    default_memory_mb: 512,
    min_memory_mb: 256,
    data_dir: "/data/db",
    data_file: "WiredTiger",
    stop_timeout_secs: 60,
    // Database names are at most 64 bytes in MongoDB; users are kept as short.
    max_name: 63,
    max_user: 63,
};

pub fn spec(engine: DbEngine) -> EngineSpec {
    match engine {
        DbEngine::Mariadb => MARIADB,
        DbEngine::Mysql => MYSQL,
        DbEngine::Postgres => POSTGRES,
        DbEngine::Valkey => VALKEY,
        DbEngine::Mongodb => MONGODB,
    }
}

/// The most memory a host may have.
pub const MAX_MEMORY_MB: u32 = 65_536;

/// Where Raptr puts the admin's password and sign-in file in each container it makes
/// (root's only).
pub const SECRETS_DIR: &str = "/etc/raptr";
pub const ROOT_PASSWORD_FILE: &str = "root-password";
/// MariaDB's option file and PostgreSQL's password file, in [`SECRETS_DIR`].
pub const ROOT_OPTIONS_FILE: &str = "root.cnf";
pub const PG_PASSWORD_FILE: &str = "pgpass";
/// Where Raptr puts settings the engine itself reads (it runs as its own user, so they
/// can't be in [`SECRETS_DIR`]). Nothing in them is a password.
pub const CONFIG_DIR: &str = "/etc";
pub const PG_HBA_FILE: &str = "raptr-pg_hba.conf";
pub const VALKEY_ACL_FILE: &str = "raptr-users.acl";
/// The volume's mark, written when the host is made, to notice a volume that's gone.
pub const MARK_FILE: &str = ".raptr-mark";
/// Valkey's data, and the file a Valkey backup holds.
pub const VALKEY_DUMP_FILE: &str = "dump.rdb";
/// MongoDB's sign-in for `mongosh` (a script it loads) and for the database tools (a
/// config file), in [`SECRETS_DIR`].
pub const MONGO_ROOT_SCRIPT: &str = "root.js";
pub const MONGO_TOOLS_FILE: &str = "tools.yaml";
/// `mongosh`'s own settings (no logs, no telemetry), in [`CONFIG_DIR`].
pub const MONGOSH_CONFIG_FILE: &str = "mongosh.conf";
/// MongoDB's admin, in its `admin` database.
pub const MONGO_ROOT: &str = "root";
/// PostgreSQL's data folder in the volume.
const PG_DATA: &str = "/var/lib/postgresql/data/pgdata";
const PG_SOCKET: &str = "/var/run/postgresql";

/// The server's settings, sized to its memory.
/// - MariaDB: half for InnoDB's buffer pool, about a hundred connections at 512 MB.
/// - MySQL: the same, without its binary log (nothing replicates from it) and X
///   protocol, and with `mysql_native_password` on for old drivers.
/// - PostgreSQL: a quarter for shared buffers, as many connections as MariaDB.
/// - Valkey: three quarters for data (room to save in the background), never evicting
///   (a plugin's data isn't a cache). Every change goes to its append-only file, flushed
///   to disk every second (so a crash loses about a second at most), which starts with a
///   snapshot of the data and is rewritten as it grows; a snapshot (`dump.rdb`) is also
///   saved every minute something changed and at stop.
/// - MongoDB: half of what's left after 256 MB for WiredTiger's cache (at least its
///   0.25 GB), as many connections as MariaDB, sign-in always on, and no server-side
///   JavaScript.
pub fn server_args(engine: DbEngine, memory_mb: u32) -> Vec<String> {
    let connections = (memory_mb / 5).clamp(50, 500);
    match engine {
        DbEngine::Mariadb => {
            let pool = (memory_mb / 2).max(64);
            vec![
                format!("--innodb-buffer-pool-size={pool}M"),
                format!("--max-connections={connections}"),
                "--character-set-server=utf8mb4".into(),
                "--collation-server=utf8mb4_unicode_ci".into(),
                "--skip-name-resolve".into(),
                "--performance-schema=OFF".into(),
            ]
        }
        DbEngine::Mysql => {
            let pool = (memory_mb / 2).max(64);
            vec![
                format!("--innodb-buffer-pool-size={pool}M"),
                format!("--max-connections={connections}"),
                "--character-set-server=utf8mb4".into(),
                "--collation-server=utf8mb4_unicode_ci".into(),
                "--skip-name-resolve".into(),
                "--performance-schema=OFF".into(),
                "--skip-log-bin".into(),
                "--mysqlx=OFF".into(),
                "--mysql-native-password=ON".into(),
                // Sizes and row counts as they are now, not as cached for a day.
                "--information-schema-stats-expiry=0".into(),
            ]
        }
        DbEngine::Postgres => {
            let settings = [
                format!("shared_buffers={}MB", (memory_mb / 4).max(32)),
                format!("effective_cache_size={}MB", (memory_mb / 2).max(64)),
                format!("maintenance_work_mem={}MB", (memory_mb / 16).max(16)),
                "work_mem=4MB".to_string(),
                format!("max_connections={connections}"),
                format!("hba_file={CONFIG_DIR}/{PG_HBA_FILE}"),
                "password_encryption=scram-sha-256".to_string(),
            ];
            settings
                .into_iter()
                .flat_map(|s| ["-c".to_string(), s])
                .collect()
        }
        DbEngine::Valkey => {
            let data = (memory_mb * 3 / 4).max(32);
            [
                ("--maxmemory", format!("{data}mb")),
                ("--maxmemory-policy", "noeviction".into()),
                ("--save", "60 1".into()),
                ("--appendonly", "yes".into()),
                ("--appendfsync", "everysec".into()),
                ("--aof-use-rdb-preamble", "yes".into()),
                // Every value loaded (a snapshot imported, a backup put back) is checked
                // through before it's used.
                ("--sanitize-dump-payload", "yes".into()),
                // Backups ask for the data as a replica would: written to disk first, so
                // the copy is exactly the file.
                ("--repl-diskless-sync", "no".into()),
                ("--aclfile", format!("{CONFIG_DIR}/{VALKEY_ACL_FILE}")),
                ("--dir", VALKEY.data_dir.into()),
                ("--dbfilename", VALKEY_DUMP_FILE.into()),
            ]
            .into_iter()
            .flat_map(|(k, v)| [k.to_string(), v])
            .collect()
        }
        DbEngine::Mongodb => mongo_server_args(memory_mb, connections),
    }
}

fn mongo_server_args(memory_mb: u32, connections: u32) -> Vec<String> {
    let cache_mb = (memory_mb.saturating_sub(256) / 2).max(256);
    let cache_gb = format!("{}.{:02}", cache_mb / 1024, cache_mb % 1024 * 100 / 1024);
    vec![
        "--auth".into(),
        // No server-side JavaScript ($where, $function, $accumulator, mapReduce): a
        // read-only find could otherwise use more memory than the host has.
        "--noscripting".into(),
        "--bind_ip_all".into(),
        "--wiredTigerCacheSizeGB".into(),
        cache_gb,
        "--maxConns".into(),
        connections.to_string(),
    ]
}

/// Asks a Valkey host's next start to load its `dump.rdb` (a backup or import just put
/// there) in place of its append-only file: put in its data folder with the file.
pub const VALKEY_LOAD_MARK: &str = ".raptr-load-rdb";
/// Valkey's append-only files (its defaults for `appenddirname` and `appendfilename`).
const VALKEY_AOF_DIR: &str = "appendonlydir";
const VALKEY_AOF_FILE: &str = "appendonly.aof";

/// The container's command: the engine's server with `args` (its image's entrypoint
/// starts it). Valkey's first makes its `dump.rdb` the base of its append-only file when
/// it has none (a host from before Raptr turned it on) or [`VALKEY_LOAD_MARK`] asks for
/// it, since with the file on, Valkey reads only it and would start empty
/// ([`valkey_start_script`]). Then its entrypoint gives the data to its own user and
/// starts it as that user.
pub fn container_cmd(engine: DbEngine, args: Vec<String>) -> Vec<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres | DbEngine::Mongodb => args,
        DbEngine::Valkey => {
            let script = valkey_start_script(
                VALKEY.data_dir,
                "exec docker-entrypoint.sh valkey-server \"$@\"",
            );
            let mut cmd = vec!["sh".to_string(), "-c".into(), script, "raptr".into()];
            cmd.extend(args);
            cmd
        }
    }
}

/// The shell script Valkey's container starts with (in `data`, then `then`). The new
/// append-only folder is made beside the old one, checked (its base the same size as
/// `dump.rdb`, its manifest there) and flushed to disk before it takes the old one's
/// place; any step that fails stops the start with the old folder untouched, so Valkey
/// never starts empty over data it had. A load asked for without a `dump.rdb` (or with
/// an empty one) stops it too.
pub fn valkey_start_script(data: &str, then: &str) -> String {
    let (dir, file) = (VALKEY_AOF_DIR, VALKEY_AOF_FILE);
    let (mark, dump) = (VALKEY_LOAD_MARK, VALKEY_DUMP_FILE);
    let new = format!("{dir}.raptr");
    let base = format!("{new}/{file}.1.base.rdb");
    let manifest = format!("{new}/{file}.manifest");
    format!(
        "set -e\n\
         fail() {{ echo \"raptr: $1, so Valkey isn't started (its data is as it was)\" >&2; exit 1; }}\n\
         cd '{data}' || fail \"can't open {data}\"\n\
         if [ -f {mark} ] || {{ [ ! -f {dir}/{file}.manifest ] && [ -f {dump} ]; }}; then\n\
         [ -s {dump} ] || fail \"{dump} to load is missing or empty\"\n\
         rm -rf {new} || fail \"can't remove {new}\"\n\
         mkdir {new} || fail \"can't make {new}\"\n\
         cp {dump} {base} || fail \"can't copy {dump}\"\n\
         printf 'file {file}.1.base.rdb seq 1 type b\\n' > {manifest} || fail \"can't write the manifest\"\n\
         [ -s {base} ] && [ -s {manifest} ] || fail \"the new append-only file is incomplete\"\n\
         [ \"$(wc -c < {dump})\" = \"$(wc -c < {base})\" ] || fail \"the copy of {dump} is incomplete\"\n\
         sync || fail \"can't flush to disk\"\n\
         rm -rf {dir} || fail \"can't remove the old {dir}\"\n\
         mv {new} {dir} || fail \"can't move {new} into place\"\n\
         sync || fail \"can't flush to disk\"\n\
         rm -f {mark} || fail \"can't remove {mark}\"\n\
         fi\n\
         {then}\n"
    )
}

/// The environment for the container. `init` when the volume is new: then the admin's
/// password is read from the file Raptr put there (never the variable itself).
pub fn env(engine: DbEngine, init: bool) -> Vec<String> {
    let password_file = format!("{SECRETS_DIR}/{ROOT_PASSWORD_FILE}");
    match engine {
        DbEngine::Mariadb => {
            let mut env = vec![
                "MARIADB_ROOT_HOST=localhost".to_string(),
                "MARIADB_AUTO_UPGRADE=1".to_string(),
            ];
            if init {
                env.push(format!("MARIADB_ROOT_PASSWORD_FILE={password_file}"));
            }
            env
        }
        // MySQL upgrades its own files at start (`--upgrade=AUTO`, its default).
        DbEngine::Mysql => {
            let mut env = vec!["MYSQL_ROOT_HOST=localhost".to_string()];
            if init {
                env.push(format!("MYSQL_ROOT_PASSWORD_FILE={password_file}"));
            }
            env
        }
        DbEngine::Postgres => {
            let mut env = vec![format!("PGDATA={PG_DATA}")];
            if init {
                env.push(format!("POSTGRES_PASSWORD_FILE={password_file}"));
            }
            env
        }
        DbEngine::Valkey | DbEngine::Mongodb => Vec::new(),
    }
}

/// The files Raptr puts in [`SECRETS_DIR`] (0600, root's): how its commands sign in as
/// the admin, and at setup the admin's password.
pub fn secret_files(engine: DbEngine, password: &str, init: bool) -> Vec<(&'static str, String)> {
    let sign_in = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => (
            ROOT_OPTIONS_FILE,
            format!("[client]\nuser=root\npassword={password}\n"),
        ),
        // Any host, port and database, for the admin only.
        DbEngine::Postgres => (PG_PASSWORD_FILE, format!("*:*:*:postgres:{password}\n")),
        DbEngine::Valkey => return Vec::new(),
        // Made by Raptr's own commands, not at setup: no password file for the image.
        DbEngine::Mongodb => return mongo_secret_files(password),
    };
    let mut files = vec![sign_in];
    if init {
        files.push((ROOT_PASSWORD_FILE, password.to_string()));
    }
    files
}

/// MongoDB's sign-in files: the script every admin command loads first (signing in as
/// `root`, or making it through the localhost exception while the host has no users
/// yet, allowed from inside the container only), and the tools' config file.
fn mongo_secret_files(password: &str) -> Vec<(&'static str, String)> {
    let (root, pw) = (js_str(MONGO_ROOT), js_str(password));
    // Tried on a client of its own: a refused sign-in would stay with `db`'s, and the
    // localhost exception would refuse making the admin after it. It's made by that
    // exception, which can't set where it may sign in from: that's set signed in as it.
    let probe = js_str(&format!("mongodb://127.0.0.1:{}/admin", MONGODB.port));
    let script = format!(
        "(function () {{\n\
         \x20 const admin = db.getSiblingDB(\"admin\");\n\
         \x20 let made = false;\n\
         \x20 try {{ made = new Mongo({probe}).getDB(\"admin\").auth({root}, {pw}).ok === 1; }}\n\
         \x20 catch (e) {{ made = false; }}\n\
         \x20 if (!made) {{\n\
         \x20   admin.createUser({{ user: {root}, pwd: {pw}, roles: [{{ role: \"root\", db: \"admin\" }}] }});\n\
         \x20 }}\n\
         \x20 admin.auth({root}, {pw});\n\
         \x20 const me = admin.getUser({root}, {{ showAuthenticationRestrictions: true }});\n\
         \x20 if (!made || !me.authenticationRestrictions || me.authenticationRestrictions.length === 0) {{\n\
         \x20   admin.updateUser({root}, {{\n\
         \x20     authenticationRestrictions: [{{ clientSource: [\"127.0.0.1\", \"::1\"] }}] }});\n\
         \x20 }}\n\
         }})();\n"
    );
    vec![
        (MONGO_ROOT_SCRIPT, script),
        (MONGO_TOOLS_FILE, format!("password: {pw}\n")),
    ]
}

/// `text` as a JavaScript (and JSON, and YAML) string: `"…"`, escaped as JSON is, so
/// whatever it holds stays text in the script it goes into.
pub fn js_str(text: &str) -> String {
    serde_json::to_string(text).expect("a string is always JSON")
}

/// The files Raptr puts in [`CONFIG_DIR`] (0644) at every start: PostgreSQL's
/// `pg_hba.conf`, Valkey's users. `users` are the host's database users and their
/// passwords, `readers` its read-only users' (Valkey's only).
pub fn config_files(
    engine: DbEngine,
    users: &[(String, String)],
    readers: &[(String, String)],
) -> Vec<(&'static str, String)> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => Vec::new(),
        DbEngine::Postgres => vec![(PG_HBA_FILE, PG_HBA.to_string())],
        DbEngine::Valkey => {
            let mut acl = valkey_acl(users);
            for (user, password) in readers {
                let hash = hex::encode(Sha256::digest(password.as_bytes()));
                acl.push_str(&format!(
                    "user {user} reset on #{hash} {}\n",
                    super::browse::readers::VALKEY_READER_RIGHTS
                ));
            }
            vec![(VALKEY_ACL_FILE, acl)]
        }
        DbEngine::Mongodb => vec![(
            MONGOSH_CONFIG_FILE,
            "mongosh:\n  disableLogging: true\n  enableTelemetry: false\n".to_string(),
        )],
    }
}

/// Where a host opened to other computers keeps its TLS certificate and key (the
/// engine's user's only), put there at every start.
pub const TLS_DIR: &str = "/etc/raptr-tls";
pub const TLS_CERT_FILE: &str = "server.crt";
pub const TLS_KEY_FILE: &str = "server.key";
pub const TLS_CA_FILE: &str = "ca.crt";
/// MongoDB's certificate and key in one file, as it takes them.
pub const TLS_PEM_FILE: &str = "server.pem";
/// The user every engine's image runs as (`mysql` for MariaDB and MySQL, `postgres`,
/// `valkey`), who must be able to read the key.
pub const ENGINE_UID: u64 = 999;
/// Valkey's TLS-only port inside the container. Its plain port stays for this computer
/// and linked servers; other computers reach only this one.
pub const VALKEY_TLS_PORT: u16 = 6380;

/// The engine's TLS settings (certificate files in [`TLS_DIR`]). TLS is offered, never
/// required by the engine itself: linked servers on this computer keep connecting as
/// they did, and Raptr's forwarder requires it from other computers.
pub fn tls_args(engine: DbEngine) -> Vec<String> {
    let file = |f: &str| format!("{TLS_DIR}/{f}");
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => vec![
            format!("--ssl-cert={}", file(TLS_CERT_FILE)),
            format!("--ssl-key={}", file(TLS_KEY_FILE)),
            format!("--ssl-ca={}", file(TLS_CA_FILE)),
        ],
        DbEngine::Postgres => [
            "ssl=on".to_string(),
            format!("ssl_cert_file={}", file(TLS_CERT_FILE)),
            format!("ssl_key_file={}", file(TLS_KEY_FILE)),
            "ssl_min_protocol_version=TLSv1.2".to_string(),
        ]
        .into_iter()
        .flat_map(|s| ["-c".to_string(), s])
        .collect(),
        DbEngine::Valkey => [
            ("--tls-port", VALKEY_TLS_PORT.to_string()),
            ("--tls-cert-file", file(TLS_CERT_FILE)),
            ("--tls-key-file", file(TLS_KEY_FILE)),
            ("--tls-ca-cert-file", file(TLS_CA_FILE)),
            // Clients prove who they are with a password, not a certificate.
            ("--tls-auth-clients", "no".to_string()),
        ]
        .into_iter()
        .flat_map(|(k, v)| [k.to_string(), v])
        .collect(),
        // On its one port: TLS from the first byte when the client starts it, plain
        // otherwise (Raptr's forwarder lets only TLS in from other computers).
        DbEngine::Mongodb => vec![
            "--tlsMode".into(),
            "preferTLS".into(),
            "--tlsCertificateKeyFile".into(),
            file(TLS_PEM_FILE),
            "--tlsCAFile".into(),
            file(TLS_CA_FILE),
            "--tlsAllowConnectionsWithoutCertificates".into(),
        ],
    }
}

/// Makes a running engine read a new certificate without a restart; `None` for Valkey,
/// whose user may not (it reads it at its next start).
pub fn tls_reload_sql(engine: DbEngine) -> Option<&'static str> {
    match engine {
        DbEngine::Mariadb => Some("FLUSH SSL;\n"),
        DbEngine::Mysql => Some("ALTER INSTANCE RELOAD TLS;\n"),
        DbEngine::Postgres => Some("SELECT pg_reload_conf();\n"),
        DbEngine::Valkey => None,
        DbEngine::Mongodb => Some("db.adminCommand({ rotateCertificates: 1 });\n"),
    }
}

/// The admin over the container's socket only; everyone else with a password, from
/// anywhere (each user can connect only to its own database).
const PG_HBA: &str = "# Raptr's: the admin signs in only from inside the container.\n\
local  all  postgres        scram-sha-256\n\
host   all  postgres  all   reject\n\
local  all  all             scram-sha-256\n\
host   all  all       all   scram-sha-256\n";

/// What a Valkey database's user may do: everything with its data, nothing that runs
/// the server (settings, other users, shutting it down), except what backups need, and
/// reading Raptr's users file again (`ACL LOAD`: only Raptr can write that file), so a
/// change of read-only user needs no restart.
const VALKEY_RIGHTS: &str = "~* &* +@all -@admin +sync +psync +replconf +acl|load";

/// Valkey's ACL file: `default` off, and each user with the SHA-256 of its password.
/// Users are checked names (letters, digits and `_`).
pub fn valkey_acl(users: &[(String, String)]) -> String {
    let mut acl = String::from("user default reset off\n");
    for (user, password) in users {
        let hash = hex::encode(Sha256::digest(password.as_bytes()));
        acl.push_str(&format!("user {user} reset on #{hash} {VALKEY_RIGHTS}\n"));
    }
    acl
}

/// Whether the engine's users are in a file Raptr writes at every start (Valkey), not
/// made with SQL: changing them means a new file and a restart.
pub fn users_in_file(engine: DbEngine) -> bool {
    engine == DbEngine::Valkey
}

/// The engine's client signed in as the admin over the local socket, reading its
/// commands from stdin; tab-separated output without column names. Valkey's signs in
/// with an `AUTH` line first ([`admin_input`]).
pub fn admin_command(engine: DbEngine) -> Vec<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => vec![
            client(engine).into(),
            format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
            "--batch".into(),
            "--skip-column-names".into(),
        ],
        DbEngine::Postgres => vec![
            "psql".into(),
            pg_admin("postgres"),
            "--no-psqlrc".into(),
            "--quiet".into(),
            "--no-align".into(),
            "--tuples-only".into(),
            "--set=ON_ERROR_STOP=1".into(),
        ],
        DbEngine::Valkey => vec!["valkey-cli".into(), "--no-auth-warning".into()],
        DbEngine::Mongodb => {
            mongosh_command(&format!("mongodb://127.0.0.1:{}/admin", MONGODB.port))
        }
    }
}

/// `mongosh` connected to `uri`, running the script on its stdin as a file (so it prints
/// only what the script prints), with its home (its config and history) in `/tmp`, not
/// the data folder the image gives as home.
pub fn mongosh_command(uri: &str) -> Vec<String> {
    [
        "env",
        "HOME=/tmp",
        "mongosh",
        "--quiet",
        "--norc",
        uri,
        "/dev/stdin",
    ]
    .map(String::from)
    .to_vec()
}

/// MariaDB's or MySQL's own client: `mariadb`, `mysql`.
pub fn client(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mysql => "mysql",
        _ => "mariadb",
    }
}

/// MariaDB's or MySQL's dump tool: `mariadb-dump`, `mysqldump`.
fn dump_tool(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mysql => "mysqldump",
        _ => "mariadb-dump",
    }
}

/// What keeps MariaDB's or MySQL's client from running its own commands that reach
/// outside the database (`system`, `\!`, `source`, `tee`) when fed SQL Raptr didn't
/// write. MariaDB's `--sandbox`; MySQL has none, so its client commands are off
/// (`--skip-commands`: only `delimiter`, which dumps need, and `\C` stay; `use` then goes
/// to the server as SQL), and `system` by its own switch too.
pub fn sandbox_args(engine: DbEngine) -> Vec<String> {
    match engine {
        DbEngine::Mysql => vec!["--skip-commands".into(), "--skip-system-command".into()],
        _ => vec!["--sandbox".into()],
    }
}

/// How MariaDB's or MySQL's users sign in with `password` (quoted): MySQL's with
/// `mysql_native_password`, which every driver plugins bundle understands.
pub(crate) fn identified_by(engine: DbEngine, password: &str) -> String {
    match engine {
        DbEngine::Mysql => format!(
            "IDENTIFIED WITH mysql_native_password BY {}",
            quote_str(password)
        ),
        _ => format!("IDENTIFIED BY {}", quote_str(password)),
    }
}

/// PostgreSQL's admin connection to `database` over the socket, as libpq takes it.
fn pg_admin(database: &str) -> String {
    format!(
        "host={PG_SOCKET} user=postgres dbname={} passfile={SECRETS_DIR}/{PG_PASSWORD_FILE}",
        conninfo_value(database)
    )
}

/// A value in a libpq connection string: `'…'` with `\` and `'` escaped.
fn conninfo_value(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// What goes on the admin client's stdin: `script`, after `AUTH user password` for
/// Valkey when it has a user to sign in as.
pub fn admin_input(engine: DbEngine, auth: Option<(&str, &str)>, script: &str) -> String {
    match (engine, auth) {
        (DbEngine::Valkey, Some((user, password))) => format!(
            "AUTH {} {}\n{script}",
            valkey_arg(user),
            valkey_arg(password)
        ),
        // Signed in (or root made) by its script first.
        (DbEngine::Mongodb, _) => format!(
            "load({});\n{script}",
            js_str(&format!("{SECRETS_DIR}/{MONGO_ROOT_SCRIPT}"))
        ),
        _ => script.to_string(),
    }
}

/// The admin client's output, or the engine's error. `valkey-cli` reading stdin always
/// ends well, so its replies are looked at; the `AUTH` reply goes.
pub fn admin_output(
    engine: DbEngine,
    authed: bool,
    stdout: &str,
) -> std::result::Result<String, String> {
    if engine != DbEngine::Valkey {
        return Ok(stdout.to_string());
    }
    if let Some(error) = stdout.lines().find(|l| valkey_error(l)) {
        return Err(error.to_string());
    }
    let mut lines = stdout.lines();
    if authed {
        lines.next();
    }
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// A Valkey error reply, as `valkey-cli` prints it without a terminal.
fn valkey_error(line: &str) -> bool {
    const CODES: [&str; 11] = [
        "ERR",
        "WRONGPASS",
        "NOAUTH",
        "NOPERM",
        "LOADING",
        "BUSY",
        "MISCONF",
        "READONLY",
        "OOM",
        "EXECABORT",
        "WRONGTYPE",
    ];
    let word = line.split(' ').next().unwrap_or_default();
    CODES.contains(&word)
}

/// `text` as one argument on a `valkey-cli` line: `"…"` with `\` and `"` escaped.
pub fn valkey_arg(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Asks whether the server takes connections (while it's being set up it runs without
/// networking); [`is_ready`] reads the answer.
pub fn ready_sql(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => "SELECT @@skip_networking;\n",
        DbEngine::Postgres => {
            "SELECT CASE WHEN current_setting('listen_addresses') = '' THEN 1 ELSE 0 END;\n"
        }
        DbEngine::Valkey => "PING\n",
        DbEngine::Mongodb => "print(db.adminCommand({ ping: 1 }).ok);\n",
    }
}

/// Whether [`ready_sql`]'s output says it's ready. A Valkey host with no user yet
/// answers that it wants one: that's ready too.
pub fn is_ready(engine: DbEngine, authed: bool, stdout: &str) -> bool {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres => stdout.trim() == "0",
        DbEngine::Valkey => {
            let last = stdout.trim().lines().last().unwrap_or_default();
            last == "PONG" || (!authed && last.starts_with("NOAUTH"))
        }
        DbEngine::Mongodb => stdout.trim().lines().last() == Some("1"),
    }
}

/// `name` as a MariaDB identifier: `` `name` ``.
pub fn quote_ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// `text` as a MariaDB string: `'text'`.
pub fn quote_str(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

/// `name` as a PostgreSQL identifier: `"name"`.
pub fn pg_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// `text` as a PostgreSQL string, the same whatever `standard_conforming_strings` says:
/// `E'text'`, with `\` and `'` escaped.
pub fn pg_str(text: &str) -> String {
    format!("E'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

/// `text` as an argument of a `psql` command (`\connect`): `'text'`.
fn psql_arg(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

/// Makes the database and its user (or brings them back as they should be: also used
/// after a restore). Its user can reach this database and nothing else. `None` for
/// Valkey, whose users are in its ACL file.
pub fn create_sql(engine: DbEngine, name: &str, user: &str, password: &str) -> Option<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            let (db, account) = (quote_ident(name), account(user));
            let by = identified_by(engine, password);
            Some(format!(
                "CREATE DATABASE IF NOT EXISTS {db} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
                 CREATE USER IF NOT EXISTS {account} {by};\n\
                 ALTER USER {account} {by};\n\
                 GRANT ALL PRIVILEGES ON {db}.* TO {account};\n"
            ))
        }
        DbEngine::Postgres => {
            let (db, role) = (pg_ident(name), pg_ident(user));
            let (name_s, user_s) = (pg_str(name), pg_str(user));
            Some(format!(
                "SELECT format('CREATE ROLE %I LOGIN', {user_s}) \
                 WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = {user_s})\\gexec\n\
                 ALTER ROLE {role} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD {pw};\n\
                 SELECT format('CREATE DATABASE %I OWNER %I TEMPLATE template0 ENCODING %L', \
                 {name_s}, {user_s}, 'UTF8') \
                 WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = {name_s})\\gexec\n\
                 ALTER DATABASE {db} OWNER TO {role};\n\
                 REVOKE ALL ON DATABASE {db} FROM PUBLIC;\n\
                 REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC;\n\
                 REVOKE CONNECT, TEMPORARY ON DATABASE template1 FROM PUBLIC;\n\
                 \\connect {conn}\n\
                 ALTER SCHEMA public OWNER TO {role};\n\
                 REVOKE ALL ON SCHEMA public FROM PUBLIC;\n",
                pw = pg_str(password),
                conn = psql_arg(name),
            ))
        }
        DbEngine::Valkey => None,
        DbEngine::Mongodb => Some(mongo_user_js(
            name,
            user,
            password,
            &["readWrite", "dbAdmin"],
        )),
    }
}

/// Makes `user` in the MongoDB database `database` (its `authSource`) with `roles` on
/// that database only, or sets its password and roles as they should be.
pub fn mongo_user_js(database: &str, user: &str, password: &str, roles: &[&str]) -> String {
    let (db_s, user_s, pw) = (js_str(database), js_str(user), js_str(password));
    let roles = roles
        .iter()
        .map(|r| format!("{{ role: {}, db: {db_s} }}", js_str(r)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "(function () {{\n\
         \x20 const d = db.getSiblingDB({db_s});\n\
         \x20 const roles = [{roles}];\n\
         \x20 if (d.getUser({user_s})) {{ d.updateUser({user_s}, {{ pwd: {pw}, roles: roles }}); }}\n\
         \x20 else {{ d.createUser({{ user: {user_s}, pwd: {pw}, roles: roles }}); }}\n\
         }})();\n"
    )
}

/// JavaScript that finds the database a MongoDB user lives in (Raptr's users are each in
/// their own database) as `found.db`, failing when there's no such user.
fn mongo_find_user_js(user: &str) -> String {
    let u = js_str(user);
    format!(
        "const found = db.getSiblingDB(\"admin\").getCollection(\"system.users\")\
         .findOne({{ user: {u} }}, {{ db: 1 }});\n\
         if (!found) {{ throw new Error(\"There's no user \" + {u} + \".\"); }}\n"
    )
}

/// Drops the database and its user. Valkey's: empties it (its user goes with the next
/// ACL file).
pub fn drop_sql(engine: DbEngine, name: &str, user: &str) -> String {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => format!(
            "DROP DATABASE IF EXISTS {};\nDROP USER IF EXISTS {};\n",
            quote_ident(name),
            account(user)
        ),
        DbEngine::Postgres => format!(
            "DROP DATABASE IF EXISTS {} WITH (FORCE);\nDROP ROLE IF EXISTS {};\n",
            pg_ident(name),
            pg_ident(user)
        ),
        DbEngine::Valkey => "FLUSHALL\n".to_string(),
        // Its users live in it, and dropping a database leaves them: they go first.
        DbEngine::Mongodb => format!(
            "(function () {{ const d = db.getSiblingDB({}); d.dropAllUsers(); d.dropDatabase(); }})();\n",
            js_str(name)
        ),
    }
}

/// Sets `user`'s password. `None` for Valkey (a new ACL file).
pub fn password_sql(engine: DbEngine, user: &str, password: &str) -> Option<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => Some(format!(
            "ALTER USER {} {};\n",
            account(user),
            identified_by(engine, password)
        )),
        DbEngine::Postgres => Some(format!(
            "ALTER ROLE {} WITH PASSWORD {};\n",
            pg_ident(user),
            pg_str(password)
        )),
        DbEngine::Valkey => None,
        DbEngine::Mongodb => Some(format!(
            "(function () {{\n{}db.getSiblingDB(found.db).changeUserPassword({}, {});\n}})();\n",
            mongo_find_user_js(user),
            js_str(user),
            js_str(password)
        )),
    }
}

/// Answers `1` when `user`'s password is `password` (to tell whether a change took), where
/// the engine can say.
pub fn password_is_sql(engine: DbEngine, user: &str, password: &str) -> Option<String> {
    match engine {
        DbEngine::Mariadb => Some(format!(
            "SELECT COUNT(*) FROM mysql.user WHERE User = {} AND Host = '%' AND \
             authentication_string = PASSWORD({});\n",
            quote_str(user),
            quote_str(password)
        )),
        // MySQL has no PASSWORD(): mysql_native_password's hash, worked out the same way.
        DbEngine::Mysql => Some(format!(
            "SELECT COUNT(*) FROM mysql.user WHERE User = {} AND Host = '%' AND \
             authentication_string = CONCAT('*', UPPER(SHA1(UNHEX(SHA1({})))));\n",
            quote_str(user),
            quote_str(password)
        )),
        DbEngine::Postgres | DbEngine::Valkey | DbEngine::Mongodb => None,
    }
}

/// Each database's size: `name<TAB>bytes` lines (Valkey: its memory report).
pub fn sizes_sql(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            "SELECT table_schema, SUM(data_length + index_length) FROM information_schema.tables \
             GROUP BY table_schema;\n"
        }
        DbEngine::Postgres => {
            "SELECT datname || E'\\t' || pg_database_size(datname) FROM pg_database \
             WHERE NOT datistemplate;\n"
        }
        DbEngine::Valkey => "INFO memory\n",
        // Its data and indexes as stored (compressed), by `dbStats`.
        DbEngine::Mongodb => {
            "db.adminCommand({ listDatabases: 1, nameOnly: true }).databases.forEach(function (d) {\n\
             \x20 const s = db.getSiblingDB(d.name).runCommand({ dbStats: 1 });\n\
             \x20 print(d.name + \"\\t\" + Math.round((s.storageSize || 0) + (s.indexSize || 0)));\n\
             });\n"
        }
    }
}

/// Reads [`sizes_sql`]'s output. A Valkey host's one keyspace is all of `databases`'.
pub fn parse_sizes(engine: DbEngine, output: &str, databases: &[&str]) -> Vec<(String, u64)> {
    if engine == DbEngine::Valkey {
        let bytes = output
            .lines()
            .find_map(|l| l.trim().strip_prefix("used_memory_dataset:"))
            .and_then(|n| n.trim().parse().ok());
        return match bytes {
            Some(b) => databases.iter().map(|d| (d.to_string(), b)).collect(),
            None => Vec::new(),
        };
    }
    output
        .lines()
        .filter_map(|line| {
            let (name, size) = line.split_once('\t')?;
            Some((name.to_string(), size.trim().parse().unwrap_or(0)))
        })
        .collect()
}

/// One file of a backup: the command (run in the container) whose output it is, what
/// that reads on stdin, and whether Raptr compresses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpPart {
    pub file: String,
    pub cmd: Vec<String>,
    pub input: Option<String>,
    pub gzip: bool,
}

/// A MariaDB or MySQL host backup's one file of every database, as backups made before
/// each database got its own file have it ([`host_dump_file`] is today's).
pub const MARIADB_DUMP_FILE: &str = "dump.sql.gz";

/// A MariaDB or MySQL database's own file in a host backup. `db-` keeps it apart from
/// [`MARIADB_DUMP_FILE`] whatever the database is called.
pub fn mysql_dump_file(database: &str) -> String {
    format!("db-{database}.sql.gz")
}

/// A PostgreSQL database's file in a backup.
pub fn pg_dump_file(database: &str) -> String {
    format!("{database}.pgdump")
}

/// A MongoDB database's file in a backup: its mongodump archive, gzipped by mongodump.
pub fn mongo_dump_file(database: &str) -> String {
    format!("{database}.archive")
}

/// The database tools (`mongodump`, `mongorestore`, `mongoimport`) signed in as `user`
/// of `auth_db` over TCP, the password read from the `config` file.
fn mongo_tool(tool: &str, user: &str, auth_db: &str, config: &str) -> Vec<String> {
    vec![
        tool.to_string(),
        "--host=127.0.0.1".into(),
        format!("--port={}", MONGODB.port),
        format!("--username={user}"),
        format!("--authenticationDatabase={auth_db}"),
        format!("--config={config}"),
        "--quiet".into(),
    ]
}

/// `mongodump` as the admin.
fn mongo_admin_tool(tool: &str) -> Vec<String> {
    mongo_tool(
        tool,
        MONGO_ROOT,
        "admin",
        &format!("{SECRETS_DIR}/{MONGO_TOOLS_FILE}"),
    )
}

/// `mongorestore`'s namespaces: whatever database the archive holds goes into `into`
/// (so a dump of another database, or of this one under another name, puts its
/// collections here), and never the engine's own databases.
fn mongo_into(into: &str) -> Vec<String> {
    vec![
        "--nsExclude=admin.*".into(),
        "--nsExclude=config.*".into(),
        "--nsExclude=local.*".into(),
        "--nsFrom=$db$.$coll$".into(),
        format!("--nsTo={into}.$coll$"),
    ]
}

/// A MongoDB database's backup: `mongodump --archive --gzip` of it alone (its
/// collections, indexes and views, never its users).
fn mongo_dump_part(database: &str) -> DumpPart {
    let mut cmd = mongo_admin_tool("mongodump");
    cmd.extend([
        format!("--db={database}"),
        "--archive".into(),
        "--gzip".into(),
    ]);
    DumpPart {
        file: mongo_dump_file(database),
        cmd,
        input: None,
        gzip: false,
    }
}

/// The files a backup of `databases` (all of the host's, never the engine's own) is
/// made of. `auth` is Valkey's user, which reads its password on stdin.
/// - MariaDB and MySQL: a dump per database (consistent for InnoDB, with routines,
///   triggers and events, dropping the database before it's put back), so one goes back
///   alone without cutting a file apart.
/// - PostgreSQL: `pg_dump -Fc` (compressed) per database.
/// - Valkey: the data as a replica gets it (`valkey-cli --rdb -`).
pub fn dump_parts(
    engine: DbEngine,
    databases: &[String],
    auth: Option<(&str, &str)>,
) -> Vec<DumpPart> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => databases
            .iter()
            .map(|d| DumpPart {
                file: mysql_dump_file(d),
                gzip: true,
                ..dump_one_part(engine, d, None)
            })
            .collect(),
        DbEngine::Postgres => databases
            .iter()
            .map(|d| DumpPart {
                file: pg_dump_file(d),
                cmd: vec!["pg_dump".into(), pg_admin(d), "--format=custom".into()],
                input: None,
                gzip: false,
            })
            .collect(),
        DbEngine::Valkey => {
            let Some((user, password)) = auth else {
                return Vec::new();
            };
            vec![DumpPart {
                file: VALKEY_DUMP_FILE.into(),
                cmd: vec![
                    "valkey-cli".into(),
                    "--no-auth-warning".into(),
                    "--user".into(),
                    user.to_string(),
                    "--askpass".into(),
                    "--rdb".into(),
                    "-".into(),
                ],
                input: Some(format!("{password}\n")),
                gzip: false,
            }]
        }
        DbEngine::Mongodb => databases.iter().map(|d| mongo_dump_part(d)).collect(),
    }
}

/// MariaDB's or MySQL's dump as the admin, consistent for InnoDB, with routines,
/// triggers and events; MySQL's without GTIDs (it keeps no binary log, and a dump with
/// them won't go back into a server that has its own).
fn mysql_dump(engine: DbEngine) -> Vec<String> {
    let mut cmd = vec![
        dump_tool(engine).into(),
        format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
        "--single-transaction".into(),
        "--routines".into(),
        "--triggers".into(),
        "--events".into(),
    ];
    if engine == DbEngine::Mysql {
        cmd.push("--set-gtid-purged=OFF".into());
    }
    cmd
}

/// How a backup goes back in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restore {
    /// Scripts through [`restore_command`] (MariaDB's and MySQL's `db-<database>.sql.gz`,
    /// or an older backup's `dump.sql.gz`).
    Script,
    /// Each database dropped, made again ([`create_sql`]) and its file put back with
    /// [`restore_command`] (PostgreSQL).
    EachDatabase,
    /// The file put in the data folder while the host is stopped (Valkey's `dump.rdb`).
    DataFile(&'static str),
}

// One database: server backups, restoring one alone, import and export --------------
//
// None of the commands carries a password: the admin signs in with its own file, a
// database's user with one Raptr puts in the container for the job ([`user_options`])
// and removes after.

/// A dump of one database by itself, for a server's backup, put back with
/// [`restore_command`]. MariaDB's has no date in it and drops and makes the database
/// again; PostgreSQL's is `pg_dump -Fc`; Valkey's is its host's data (a Valkey host is
/// its one database's). `auth` is Valkey's user.
pub fn dump_one_part(engine: DbEngine, database: &str, auth: Option<(&str, &str)>) -> DumpPart {
    let file = format!("{database}.{}", dump_extension(engine));
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            let mut cmd = mysql_dump(engine);
            cmd.extend([
                "--skip-dump-date".into(),
                "--add-drop-database".into(),
                "--databases".into(),
                database.into(),
            ]);
            DumpPart {
                file,
                cmd,
                input: None,
                gzip: false,
            }
        }
        DbEngine::Postgres | DbEngine::Valkey | DbEngine::Mongodb => {
            let names = [database.to_string()];
            let mut part = dump_parts(engine, &names, auth)
                .into_iter()
                .next()
                .unwrap_or_else(|| DumpPart {
                    file: String::new(),
                    cmd: Vec::new(),
                    input: None,
                    gzip: false,
                });
            part.file = file;
            part
        }
    }
}

/// The extension of [`dump_one_part`]'s file, in a server's backup.
pub fn dump_extension(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => "sql",
        DbEngine::Postgres => "pgdump",
        DbEngine::Valkey => "rdb",
        DbEngine::Mongodb => "archive",
    }
}

/// The file of a host's own backup that holds `database` ([`dump_parts`]), and whether
/// Raptr gzipped it. An older MariaDB or MySQL backup has [`MARIADB_DUMP_FILE`] instead,
/// which holds every database ([`extract_one`] takes one out).
pub fn host_dump_file(engine: DbEngine, database: &str) -> (String, bool) {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => (mysql_dump_file(database), true),
        DbEngine::Postgres => (pg_dump_file(database), false),
        DbEngine::Valkey => (VALKEY_DUMP_FILE.into(), false),
        DbEngine::Mongodb => (mongo_dump_file(database), false),
    }
}

/// Whether a database of the engine is imported from and exported to an SQL file.
/// Valkey's data isn't SQL: it's imported and exported as its own snapshot (`.rdb`);
/// MongoDB's as a mongodump archive (or a collection's JSON).
pub fn has_sql_files(engine: DbEngine) -> bool {
    !matches!(engine, DbEngine::Valkey | DbEngine::Mongodb)
}

/// The file names an import of the engine takes (lower case).
pub fn import_extensions(engine: DbEngine) -> &'static [&'static str] {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres => &[".sql", ".sql.gz", ".gz"],
        DbEngine::Valkey => &[".rdb"],
        DbEngine::Mongodb => &[".archive", ".archive.gz", ".json", ".json.gz", ".gz"],
    }
}

/// What an export of the engine's file name ends with: SQL gzipped by Raptr, Valkey's
/// snapshot as it is (compressed already).
pub fn export_extension(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres => ".sql.gz",
        DbEngine::Valkey => ".rdb",
        // A mongodump archive, gzipped by Raptr (`mongorestore --gzip` reads it as it is).
        DbEngine::Mongodb => ".archive.gz",
    }
}

/// Whether Raptr gzips an export of the engine ([`export_extension`]).
pub fn export_gzipped(engine: DbEngine) -> bool {
    export_extension(engine).ends_with(".gz")
}

/// Whether a file starts as a Valkey snapshot does: `REDIS` and a 4-digit version, or
/// (newer releases) `VALKEY` and a 3-digit one.
pub fn is_valkey_snapshot(head: &[u8]) -> bool {
    let digits = |b: &[u8]| !b.is_empty() && b.iter().all(u8::is_ascii_digit);
    match (head.get(..5), head.get(..6)) {
        (Some(b"REDIS"), _) => head.get(5..9).is_some_and(digits),
        (_, Some(b"VALKEY")) => head.get(6..9).is_some_and(digits),
        _ => false,
    }
}

/// How many bytes [`is_valkey_snapshot`] looks at.
pub const SNAPSHOT_HEAD: usize = 9;

/// Reads a Valkey snapshot (on stdin) through and checks it the way Valkey would load
/// it (`valkey-check-rdb`), in a folder of its own that's removed after. Run as
/// [`UNPRIVILEGED_USER`]; fails for a file this Valkey can't load.
pub fn check_snapshot_command() -> Vec<String> {
    vec![
        "sh".into(),
        "-c".into(),
        "umask 077 && d=$(mktemp -d /tmp/raptr-job.XXXXXXXX) || exit 2; \
         cat > \"$d/import.rdb\" && valkey-check-rdb \"$d/import.rdb\" >&2; r=$?; \
         rm -rf \"$d\"; exit $r"
            .into(),
    ]
}

/// How an export runs: as the admin (MariaDB's, MySQL's and PostgreSQL's dumps), or as the
/// database's user from [`UNPRIVILEGED_USER`] reading its password on stdin (Valkey's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRun {
    pub cmd: Vec<String>,
    pub input: Option<String>,
    pub unprivileged: bool,
}

/// [`export_command`], with how it runs. `auth` is Valkey's user.
pub fn export_run(engine: DbEngine, database: &str, auth: Option<(&str, &str)>) -> ExportRun {
    match (engine, auth) {
        (DbEngine::Valkey, Some((user, password))) => ExportRun {
            cmd: vec![
                "valkey-cli".into(),
                "--no-auth-warning".into(),
                "--user".into(),
                user.to_string(),
                "--askpass".into(),
                "--rdb".into(),
                "-".into(),
            ],
            input: Some(format!("{password}\n")),
            unprivileged: true,
        },
        _ => ExportRun {
            cmd: export_command(engine, database),
            input: None,
            unprivileged: false,
        },
    }
}

/// An export of one database to a file people keep (gzipped by Raptr): its tables,
/// data, routines and triggers, and nothing else (no other database, no users,
/// passwords, owners or grants, no `CREATE DATABASE`), so it imports into any database
/// of the engine.
pub fn export_command(engine: DbEngine, database: &str) -> Vec<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            let mut cmd = mysql_dump(engine);
            cmd.push(database.into());
            cmd
        }
        // None ([`has_sql_files`]): a command that only fails.
        DbEngine::Valkey => vec!["false".into()],
        DbEngine::Postgres => vec![
            "pg_dump".into(),
            pg_admin(database),
            "--format=plain".into(),
            "--no-owner".into(),
            "--no-privileges".into(),
        ],
        // A mongodump archive of it alone (gzipped by Raptr), without its users.
        DbEngine::Mongodb => {
            let mut cmd = mongo_admin_tool("mongodump");
            cmd.extend([format!("--db={database}"), "--archive".into()]);
            cmd
        }
    }
}

/// Who runs a client fed a file Raptr didn't write (an import): `nobody`, which can't
/// read [`SECRETS_DIR`] (root's only) nor the engine's data (its own user's), so client
/// commands in the file (`\!`, `system`, `\copy … from`, `LOAD DATA LOCAL INFILE`) find
/// nothing to take, and which the engine trusts no more than anyone else (MariaDB's
/// root takes a password unless the OS user is root; PostgreSQL's socket wants one).
pub const UNPRIVILEGED_USER: &str = "65534:65534";

/// Makes a folder only [`UNPRIVILEGED_USER`] can read in the container's `/tmp`, writes
/// stdin (a sign-in file) into it as `file` (0600) and prints the folder. Run as that
/// user.
pub fn job_folder_command(file: &str) -> Vec<String> {
    vec![
        "sh".into(),
        "-c".into(),
        format!(
            "umask 077 && d=$(mktemp -d /tmp/raptr-job.XXXXXXXX) && cat > \"$d/{file}\" && printf %s \"$d\""
        ),
    ]
}

/// The file a database's user signs in with during an import, in the job's folder
/// ([`job_folder_command`]).
pub fn user_options_file(engine: DbEngine, user: &str) -> String {
    match engine {
        DbEngine::Postgres => format!("user-{user}.pgpass"),
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Valkey => format!("user-{user}.cnf"),
        DbEngine::Mongodb => format!("user-{user}.yaml"),
    }
}

/// The content of [`user_options_file`].
pub fn user_options(engine: DbEngine, user: &str, password: &str) -> String {
    match engine {
        DbEngine::Postgres => format!("*:*:*:{user}:{password}\n"),
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Valkey => {
            format!("[client]\nuser={user}\npassword={password}\n")
        }
        // The database tools' config file: the password only (the user is an argument).
        DbEngine::Mongodb => format!("password: {}\n", js_str(password)),
    }
}

/// Runs SQL from stdin in `database` as its own `user` (never the admin), so a file
/// can't reach anything that user can't, signing in with `options` (the user's file,
/// [`user_options`]). Run as [`UNPRIVILEGED_USER`]. Stops at the first error. MariaDB's
/// and MySQL's clients also refuse the file's commands that reach outside the database
/// ([`sandbox_args`]) and local files for `LOAD DATA`.
pub fn import_command(engine: DbEngine, database: &str, user: &str, options: &str) -> Vec<String> {
    match engine {
        DbEngine::Valkey => vec!["false".into()],
        DbEngine::Mariadb | DbEngine::Mysql => {
            let mut cmd = vec![
                client(engine).into(),
                format!("--defaults-extra-file={options}"),
                // Over TCP, as servers sign in: the user is `'user'@'%'`.
                "--protocol=tcp".into(),
                "--host=127.0.0.1".into(),
                "--batch".into(),
            ];
            cmd.extend(sandbox_args(engine));
            cmd.extend(["--local-infile=0".into(), format!("--database={database}")]);
            cmd
        }
        // Over TCP too: the socket would do, but servers come this way.
        DbEngine::Postgres => vec![
            "psql".into(),
            format!(
                "host=127.0.0.1 user={} dbname={} passfile={options}",
                conninfo_value(user),
                conninfo_value(database)
            ),
            "--no-psqlrc".into(),
            "--quiet".into(),
            "--set=ON_ERROR_STOP=1".into(),
        ],
        // A mongodump archive (gzip taken off by Raptr), its collections replaced in this
        // database whatever database they came from. The user's rights reach no other.
        DbEngine::Mongodb => {
            let mut cmd = mongo_tool("mongorestore", user, database, options);
            cmd.extend(["--archive".into(), "--drop".into()]);
            cmd.extend(mongo_into(database));
            cmd
        }
    }
}

/// Puts a collection's documents (extended JSON on stdin: one per line, or an `array`)
/// into the MongoDB `database` as its own `user`, adding them (stopping at the first
/// that can't go in).
pub fn mongo_json_import_command(
    database: &str,
    collection: &str,
    user: &str,
    options: &str,
    array: bool,
) -> Vec<String> {
    let mut cmd = mongo_tool("mongoimport", user, database, options);
    cmd.extend([
        format!("--db={database}"),
        format!("--collection={collection}"),
        "--stopOnError".into(),
    ]);
    if array {
        cmd.push("--jsonArray".into());
    }
    cmd
}

/// Counts the tables in `database` (the admin client prints the number), in the
/// database itself for PostgreSQL, whose `information_schema` sees only the one it's
/// connected to and calls schemas what MariaDB calls databases. `None` for Valkey.
pub fn table_count_sql(engine: DbEngine, database: &str) -> Option<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => Some(format!(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = {};\n",
            quote_str(database)
        )),
        DbEngine::Postgres => Some(format!(
            "\\connect {}\nSELECT count(*) FROM pg_catalog.pg_tables WHERE schemaname NOT IN \
             ('pg_catalog', 'information_schema');\n",
            psql_arg(database)
        )),
        DbEngine::Valkey => None,
        DbEngine::Mongodb => Some(format!(
            "print(db.getSiblingDB({}).getCollectionNames().length);\n",
            js_str(database)
        )),
    }
}

/// Ends every connection of `user` (an import that was cancelled). MySQL has no `KILL
/// USER`: its SQL prints a `KILL` for each connection, to run next.
pub fn kill_user_sql(engine: DbEngine, user: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!("KILL HARD USER {};\n", quote_str(user)),
        DbEngine::Mysql => format!(
            "SELECT CONCAT('KILL ', id, ';') FROM information_schema.PROCESSLIST WHERE USER = {};\n",
            quote_str(user)
        ),
        DbEngine::Valkey => String::new(),
        DbEngine::Postgres => format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = {};\n",
            pg_str(user)
        ),
        DbEngine::Mongodb => format!(
            "(function () {{\n{}db.adminCommand({{ killAllSessionsByPattern: [{{ users: [{{ user: {}, db: found.db }}] }}] }});\n}})();\n",
            mongo_find_user_js(user),
            js_str(user)
        ),
    }
}

/// Copies the part of a dump that's `database` to `out`, so it can be put back alone.
/// False when the dump doesn't hold it. PostgreSQL's and Valkey's files are one
/// database's already: copied whole.
///
/// A MariaDB or MySQL dump of several databases (an older host backup's
/// [`MARIADB_DUMP_FILE`]) starts each with a `-- Current Database:` line, but routines',
/// triggers' and events' bodies are copied as they are, line breaks in their strings and
/// all, so a database's user can write that line into one. So a marker counts only for
/// a database in `order` (the host's databases, in the order Raptr dumps them), each at
/// most once and in that order; any other (unknown, repeated or out of order) and the
/// dump is refused, never cut where its owner chose.
pub fn extract_one(
    engine: DbEngine,
    database: &str,
    order: &[String],
    input: &mut dyn std::io::BufRead,
    out: &mut dyn std::io::Write,
) -> std::io::Result<bool> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            // What comes before the first marker is the settings every part needs.
            const MARK: &[u8] = b"-- Current Database: ";
            let refused = |why: String| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("it can't be split safely ({why})"),
                )
            };
            let (mut header, mut inside, mut found) = (true, false, false);
            let mut last: Option<usize> = None;
            let mut line = Vec::new();
            loop {
                line.clear();
                if input.read_until(b'\n', &mut line)? == 0 {
                    break;
                }
                if let Some(rest) = line.strip_prefix(MARK) {
                    let text = String::from_utf8_lossy(rest);
                    let name = text
                        .trim_end()
                        .strip_prefix('`')
                        .and_then(|n| n.strip_suffix('`'))
                        .map(|n| n.replace("``", "`"))
                        .ok_or_else(|| refused(format!("a marker for {}", text.trim_end())))?;
                    let at = order.iter().position(|d| *d == name).ok_or_else(|| {
                        refused(format!(
                            "a marker for {name}, which isn't one of its databases"
                        ))
                    })?;
                    if last.is_some_and(|l| at <= l) {
                        return Err(refused(format!(
                            "{name}'s marker is repeated or out of order"
                        )));
                    }
                    last = Some(at);
                    header = false;
                    inside = name == database;
                    found |= inside;
                }
                if header || inside {
                    out.write_all(&line)?;
                }
            }
            Ok(found)
        }
        DbEngine::Postgres | DbEngine::Valkey | DbEngine::Mongodb => {
            std::io::copy(input, out)?;
            Ok(true)
        }
    }
}

/// Whether a dump of one database ([`dump_one_part`]'s, or its own file in a host
/// backup) is `database`'s: its first `-- Current Database:` line names it. Only the
/// first: what comes after is the dump's own, run whole, never cut there (a routine's
/// body can hold that line too). PostgreSQL's and Valkey's: yes.
pub fn dump_is_of(
    engine: DbEngine,
    database: &str,
    input: &mut dyn std::io::BufRead,
) -> std::io::Result<bool> {
    if !engine.mysql_like() {
        return Ok(true);
    }
    let wanted = format!("-- Current Database: {}", quote_ident(database));
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(false);
        }
        if line.starts_with(b"-- Current Database: ") {
            return Ok(String::from_utf8_lossy(&line).trim_end() == wanted);
        }
    }
}

pub fn restore_kind(engine: DbEngine) -> Restore {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => Restore::Script,
        DbEngine::Postgres => Restore::EachDatabase,
        DbEngine::Valkey => Restore::DataFile(VALKEY_DUMP_FILE),
        DbEngine::Mongodb => Restore::EachDatabase,
    }
}

/// Puts one database's dump (on stdin) back into it, all or nothing.
pub fn restore_command(engine: DbEngine, database: &str) -> Vec<String> {
    match engine {
        DbEngine::Postgres => vec![
            "pg_restore".into(),
            format!("--dbname={}", pg_admin(database)),
            "--exit-on-error".into(),
            "--single-transaction".into(),
        ],
        // A dump runs as the admin: no client command in it may reach a file.
        DbEngine::Mariadb | DbEngine::Mysql => {
            let mut cmd = admin_command(engine);
            cmd.extend(sandbox_args(engine));
            cmd
        }
        DbEngine::Valkey => admin_command(engine),
        // Into `database`, whatever name the dump has it under.
        DbEngine::Mongodb => {
            let mut cmd = mongo_admin_tool("mongorestore");
            cmd.extend(["--archive".into(), "--gzip".into(), "--drop".into()]);
            cmd.extend(mongo_into(database));
            cmd
        }
    }
}

/// Reads a dump of one database (on stdin) without restoring it: fails when the engine
/// can't read it. PostgreSQL's `pg_restore --list`; nothing to run for the others.
pub fn check_dump_command(engine: DbEngine) -> Vec<String> {
    match engine {
        DbEngine::Postgres => vec!["pg_restore".into(), "--list".into()],
        DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Valkey => vec!["true".into()],
        // A whole gzipped archive (mongodump's own gzip): read to its end.
        DbEngine::Mongodb => vec!["gzip".into(), "-t".into()],
    }
}

/// Before a database's dump goes back in: it's dropped (its connections closed), to be
/// made again empty.
pub fn drop_for_restore_sql(engine: DbEngine, name: &str) -> String {
    match engine {
        DbEngine::Postgres => format!("DROP DATABASE IF EXISTS {} WITH (FORCE);\n", pg_ident(name)),
        DbEngine::Mariadb | DbEngine::Mysql => {
            format!("DROP DATABASE IF EXISTS {};\n", quote_ident(name))
        }
        DbEngine::Valkey => "FLUSHALL\n".into(),
        // Its users stay (they're made again as they should be after).
        DbEngine::Mongodb => format!("db.getSiblingDB({}).dropDatabase();\n", js_str(name)),
    }
}

// Checks after an update ------------------------------------------------------------

/// MariaDB's check of every table in `databases` (`mariadb-check`), as the admin.
/// [`check_problem`] reads its output.
pub fn mariadb_check_command(databases: &[String]) -> Vec<String> {
    let mut cmd = vec![
        "mariadb-check".into(),
        format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
        "--databases".into(),
    ];
    cmd.extend(databases.iter().cloned());
    cmd
}

/// What the admin client runs to check a host after an update ([`admin_command`]): a
/// query in each PostgreSQL database (connecting to it reads its catalog), Valkey's
/// `PING` and `DBSIZE`; for MySQL, whose image has no `mysqlcheck`, the names of the
/// databases' tables as hex (`--batch` would escape `\\`, tabs and line breaks in them),
/// for [`check_tables_sql`] to make a `CHECK TABLE` of each. MariaDB's is
/// [`mariadb_check_command`].
pub fn check_sql(engine: DbEngine, databases: &[String]) -> String {
    match engine {
        DbEngine::Mysql if !databases.is_empty() => {
            let names: Vec<String> = databases.iter().map(|d| quote_str(d)).collect();
            format!(
                "SELECT HEX(TABLE_SCHEMA), HEX(TABLE_NAME) FROM information_schema.TABLES WHERE \
                 TABLE_TYPE = 'BASE TABLE' AND TABLE_SCHEMA IN ({}) ORDER BY TABLE_SCHEMA, \
                 TABLE_NAME;\n",
                names.join(", ")
            )
        }
        DbEngine::Mariadb | DbEngine::Mysql => "SELECT 1;\n".into(),
        DbEngine::Postgres => {
            let mut sql = String::new();
            for d in databases {
                sql.push_str(&format!(
                    "\\connect {}\nSELECT count(*) FROM pg_catalog.pg_class;\n",
                    psql_arg(d)
                ));
            }
            if sql.is_empty() {
                sql.push_str("SELECT 1;\n");
            }
            sql
        }
        DbEngine::Valkey => "PING\nDBSIZE\n".into(),
        DbEngine::Mongodb => mongo_check_js(databases),
    }
}

/// MongoDB's check: its feature compatibility version (`fcv<TAB>8.0`), then each
/// collection of each database validated (`invalid<TAB>db.collection` for one that
/// isn't), and a line per database (`db<TAB>name<TAB>collections`).
fn mongo_check_js(databases: &[String]) -> String {
    let names = serde_json::to_string(databases).expect("strings are JSON");
    format!(
        "print(\"fcv\\t\" + db.adminCommand({{ getParameter: 1, featureCompatibilityVersion: 1 }})\
         .featureCompatibilityVersion.version);\n\
         {names}.forEach(function (name) {{\n\
         \x20 const d = db.getSiblingDB(name);\n\
         \x20 let n = 0;\n\
         \x20 d.getCollectionInfos({{ type: \"collection\" }}, {{ nameOnly: true }}).forEach(function (c) {{\n\
         \x20   if (c.name.startsWith(\"system.\")) {{ return; }}\n\
         \x20   n += 1;\n\
         \x20   const v = d.runCommand({{ validate: c.name }});\n\
         \x20   if (!v.valid) {{ print(\"invalid\\t\" + name + \".\" + c.name); }}\n\
         \x20 }});\n\
         \x20 print(\"db\\t\" + name + \"\\t\" + n);\n\
         }});\n"
    )
}

/// The feature compatibility version a MongoDB check printed ([`check_sql`]): "8.0".
pub fn mongo_fcv(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|l| l.trim().strip_prefix("fcv\t"))
        .map(|v| v.trim().to_string())
}

/// MySQL's `CHECK TABLE` of each table [`check_sql`] listed (`schema<TAB>table` in hex),
/// each name quoted here; empty when there are none.
pub fn check_tables_sql(listed: &str) -> String {
    let name = |h: &str| {
        let bytes = hex::decode(h.trim()).ok()?;
        String::from_utf8(bytes).ok()
    };
    listed
        .lines()
        .filter_map(|line| {
            let (schema, table) = line.split_once('\t')?;
            Some(format!(
                "CHECK TABLE {}.{};\n",
                quote_ident(&name(schema)?),
                quote_ident(&name(table)?)
            ))
        })
        .collect()
}

/// What's wrong according to a check's output, if anything: a table `mariadb-check` (or
/// MySQL's `CHECK TABLE`) reports an error for, a PostgreSQL database with no answer,
/// Valkey not answering `PONG` and a number of keys.
pub fn check_problem(engine: DbEngine, databases: &[String], output: &str) -> Option<String> {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    match engine {
        // "db.table<TAB>check<TAB>status<TAB>OK", or "error" and what's wrong.
        DbEngine::Mysql => lines.iter().find_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            (f.len() >= 4 && f[2].eq_ignore_ascii_case("error"))
                .then(|| format!("{}: {}", f[0], f[3]))
        }),
        DbEngine::Mariadb => {
            // "db.table   OK", or the table's name and then "error    : Corrupt".
            let mut table = "";
            for line in &lines {
                if line.starts_with("error") {
                    let what = line.split_once(':').map_or(*line, |(_, w)| w.trim());
                    return Some(format!("{table}: {what}"));
                }
                if !line.starts_with("note") && !line.starts_with("warning") {
                    table = line.split_whitespace().next().unwrap_or_default();
                }
            }
            None
        }
        DbEngine::Postgres => {
            let answers = lines.iter().filter(|l| l.parse::<u64>().is_ok()).count();
            let wanted = databases.len().max(1);
            (answers < wanted).then(|| format!("{answers} of {wanted} databases answered"))
        }
        DbEngine::Valkey => match lines.as_slice() {
            ["PONG", keys] if keys.parse::<u64>().is_ok() => None,
            _ => Some(format!("it answered \"{}\"", lines.join(" "))),
        },
        DbEngine::Mongodb => {
            if let Some(bad) = lines.iter().find_map(|l| l.strip_prefix("invalid\t")) {
                return Some(format!("{bad} isn't valid"));
            }
            if mongo_fcv(output).is_none() {
                return Some("it didn't say its feature compatibility version".into());
            }
            let answers = lines.iter().filter(|l| l.starts_with("db\t")).count();
            (answers < databases.len())
                .then(|| format!("{answers} of {} databases answered", databases.len()))
        }
    }
}

/// `'user'@'%'`: from any address, since servers reach it from this computer (through
/// the published port) or from their containers.
fn account(user: &str) -> String {
    format!("{}@'%'", quote_str(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [DbEngine; 5] = [
        DbEngine::Mariadb,
        DbEngine::Mysql,
        DbEngine::Postgres,
        DbEngine::Valkey,
        DbEngine::Mongodb,
    ];

    #[test]
    fn images_are_pinned_by_digest() {
        for (engine, tag) in [
            (DbEngine::Mariadb, "mariadb:11.4@"),
            (DbEngine::Postgres, "postgres:17@"),
            (DbEngine::Valkey, "valkey/valkey:8@"),
            (DbEngine::Mongodb, "mongo:8.0@"),
        ] {
            let image = spec(engine).image;
            let (_, digest) = image.split_once("@sha256:").unwrap();
            assert_eq!(digest.len(), 64);
            assert!(image.starts_with(tag), "{image}");
        }
        assert_eq!(spec(DbEngine::Postgres).first_port, 15432);
        assert_eq!(spec(DbEngine::Valkey).first_port, 16379);
        assert_eq!(spec(DbEngine::Valkey).default_memory_mb, 128);
        assert_eq!(spec(DbEngine::Mongodb).first_port, 19017);
        assert_eq!(spec(DbEngine::Mongodb).default_memory_mb, 512);
    }

    #[test]
    fn mongodb_is_signed_in_from_files_and_fed_scripts_on_stdin() {
        let e = DbEngine::Mongodb;
        let args = server_args(e, 512);
        let pair = |k: &str, v: &str| args.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(args.contains(&"--auth".to_string()), "{args:?}");
        assert!(args.contains(&"--noscripting".to_string()), "{args:?}");
        assert!(pair("--wiredTigerCacheSizeGB", "0.25"), "{args:?}");
        assert!(pair("--maxConns", "102"));
        let big = server_args(e, 2048);
        assert!(big.windows(2).any(|w| w[1] == "0.87"), "{big:?}");
        // No image setup: Raptr makes its admin, allowed only from inside.
        assert!(env(e, true).is_empty());
        let files = secret_files(e, "pw\"1", true);
        let names: Vec<&str> = files.iter().map(|(f, _)| *f).collect();
        assert_eq!(names, [MONGO_ROOT_SCRIPT, MONGO_TOOLS_FILE]);
        assert!(
            files[0]
                .1
                .contains("clientSource: [\"127.0.0.1\", \"::1\"]"),
            "{}",
            files[0].1
        );
        assert!(
            files[0].1.contains("admin.auth(\"root\", \"pw\\\"1\");"),
            "{}",
            files[0].1
        );
        assert!(
            files[0]
                .1
                .contains("new Mongo(\"mongodb://127.0.0.1:27017/admin\")")
        );
        assert_eq!(files[1].1, "password: \"pw\\\"1\"\n");
        assert!(
            config_files(e, &[], &[])[0]
                .1
                .contains("enableTelemetry: false")
        );
        let admin = admin_command(e);
        assert!(admin.ends_with(&[
            "mongodb://127.0.0.1:27017/admin".into(),
            "/dev/stdin".into()
        ]));
        assert!(admin.contains(&"HOME=/tmp".to_string()));
        assert_eq!(
            admin_input(e, None, "print(1);\n"),
            "load(\"/etc/raptr/root.js\");\nprint(1);\n"
        );
        assert!(is_ready(e, false, "1\n"));
        assert!(!is_ready(e, false, "MongoServerError: x\n"));
        // Each database's user in it, with rights on it alone.
        let js = create_sql(e, "shop", "shop", "p'w\"").unwrap();
        assert!(js.contains("db.getSiblingDB(\"shop\")"), "{js}");
        assert!(js.contains(
            "{ role: \"readWrite\", db: \"shop\" }, { role: \"dbAdmin\", db: \"shop\" }"
        ));
        assert!(js.contains("pwd: \"p'w\\\"\""), "{js}");
        assert!(drop_sql(e, "shop", "shop").contains("dropAllUsers(); d.dropDatabase()"));
        let js = password_sql(e, "shop", "x").unwrap();
        assert!(js.contains("changeUserPassword(\"shop\", \"x\")"), "{js}");
        assert!(kill_user_sql(e, "shop").contains("killAllSessionsByPattern"));
    }

    #[test]
    fn mongodb_dumps_and_restores_carry_no_secrets() {
        let e = DbEngine::Mongodb;
        let parts = dump_parts(e, &["a".into(), "b".into()], None);
        assert_eq!(
            parts.iter().map(|p| p.file.as_str()).collect::<Vec<_>>(),
            ["a.archive", "b.archive"]
        );
        let cmd = &parts[1].cmd;
        assert_eq!(cmd[0], "mongodump");
        assert!(cmd.contains(&"--db=b".into()) && cmd.contains(&"--gzip".into()));
        assert!(cmd.contains(&"--config=/etc/raptr/tools.yaml".into()));
        assert_eq!(dump_one_part(e, "a", None).file, "a.archive");
        assert_eq!(host_dump_file(e, "a"), ("a.archive".to_string(), false));
        assert_eq!(restore_kind(e), Restore::EachDatabase);
        let restore = restore_command(e, "target");
        assert_eq!(restore[0], "mongorestore");
        assert!(restore.contains(&"--drop".into()) && restore.contains(&"--gzip".into()));
        assert!(restore.contains(&"--nsFrom=$db$.$coll$".into()));
        assert!(restore.contains(&"--nsTo=target.$coll$".into()));
        assert!(restore.contains(&"--nsExclude=admin.*".into()));
        assert_eq!(check_dump_command(e), ["gzip", "-t"]);
        assert_eq!(dump_extension(e), "archive");
        assert_eq!(export_extension(e), ".archive.gz");
        assert!(export_gzipped(e));
        assert!(import_extensions(e).contains(&".archive.gz"));
        assert!(!has_sql_files(e));
        let import = import_command(e, "a", "a", "/tmp/raptr-job.x/user-a.yaml");
        assert_eq!(import[0], "mongorestore");
        assert!(import.contains(&"--username=a".into()));
        assert!(import.contains(&"--authenticationDatabase=a".into()));
        assert!(!import.contains(&"--gzip".into()));
        assert!(!import.iter().any(|a| a.contains(MONGO_TOOLS_FILE)));
        let json = mongo_json_import_command("a", "players", "a", "/tmp/x.yaml", true);
        assert!(
            json.contains(&"--collection=players".into()) && json.contains(&"--jsonArray".into())
        );
        for cmd in [
            parts[0].cmd.clone(),
            restore,
            import,
            json,
            export_command(e, "a"),
        ] {
            assert!(cmd.iter().all(|a| !a.contains("password")), "{cmd:?}");
        }
        assert_eq!(user_options(e, "u", "p\"w"), "password: \"p\\\"w\"\n");
        let mut out = Vec::new();
        assert!(extract_one(e, "a", &[], &mut &b"\x1f\x8b"[..], &mut out).unwrap());
        assert_eq!(out, b"\x1f\x8b");
    }

    #[test]
    fn mongodb_checks_validate_and_say_their_version() {
        let e = DbEngine::Mongodb;
        let dbs = vec!["a".to_string(), "b".to_string()];
        let js = check_sql(e, &dbs);
        assert!(js.contains("[\"a\",\"b\"].forEach"), "{js}");
        assert!(js.contains("validate: c.name"));
        let ok = "fcv\t8.0\ndb\ta\t2\ndb\tb\t0\n";
        assert_eq!(check_problem(e, &dbs, ok), None);
        assert_eq!(mongo_fcv(ok).as_deref(), Some("8.0"));
        let bad = "fcv\t8.0\ninvalid\ta.players\ndb\ta\t2\ndb\tb\t0\n";
        assert_eq!(
            check_problem(e, &dbs, bad).as_deref(),
            Some("a.players isn't valid")
        );
        assert!(check_problem(e, &dbs, "fcv\t8.0\ndb\ta\t1\n").is_some());
        assert!(check_problem(e, &dbs, "db\ta\t1\ndb\tb\t1\n").is_some());
    }

    #[test]
    fn checks_after_an_update() {
        let dbs = vec!["a".to_string(), "b".to_string()];
        let cmd = mariadb_check_command(&dbs);
        assert_eq!(cmd[0], "mariadb-check");
        assert!(cmd.ends_with(&["--databases".into(), "a".into(), "b".into()]));
        let ok = "a.t1                                               OK\nb.t2\nnote     : The storage engine for the table doesn't support check\n";
        assert_eq!(check_problem(DbEngine::Mariadb, &dbs, ok), None);
        let bad = "a.t1   OK\nb.t2\nerror    : Corrupt\n";
        assert_eq!(
            check_problem(DbEngine::Mariadb, &dbs, bad).as_deref(),
            Some("b.t2: Corrupt")
        );

        let sql = check_sql(DbEngine::Postgres, &dbs);
        assert_eq!(sql.matches("\\connect").count(), 2, "{sql}");
        assert!(sql.contains("\\connect 'b'"));
        assert_eq!(check_problem(DbEngine::Postgres, &dbs, "12\n14\n"), None);
        assert!(check_problem(DbEngine::Postgres, &dbs, "12\n").is_some());
        assert_eq!(check_problem(DbEngine::Postgres, &[], "1\n"), None);

        assert_eq!(check_problem(DbEngine::Valkey, &dbs, "PONG\n3\n"), None);
        assert!(check_problem(DbEngine::Valkey, &dbs, "LOADING\n").is_some());
    }

    #[test]
    fn settings_are_sized_to_memory() {
        let args = server_args(DbEngine::Mariadb, 512);
        assert!(args.contains(&"--innodb-buffer-pool-size=256M".to_string()));
        assert!(args.contains(&"--max-connections=102".to_string()));
        assert!(args.contains(&"--collation-server=utf8mb4_unicode_ci".to_string()));

        let args = server_args(DbEngine::Postgres, 512);
        let has = |s: &str| args.windows(2).any(|w| w[0] == "-c" && w[1] == s);
        assert!(has("shared_buffers=128MB"), "{args:?}");
        assert!(has("max_connections=102"));
        assert!(has("hba_file=/etc/raptr-pg_hba.conf"));

        let args = server_args(DbEngine::Valkey, 128);
        let pair = |k: &str, v: &str| args.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(pair("--maxmemory", "96mb"), "{args:?}");
        assert!(pair("--maxmemory-policy", "noeviction"));
        assert!(pair("--aclfile", "/etc/raptr-users.acl"));
        assert!(pair("--save", "60 1"));
        // Every change on disk within a second.
        assert!(pair("--appendonly", "yes"));
        assert!(pair("--appendfsync", "everysec"));
        assert!(pair("--aof-use-rdb-preamble", "yes"));
        assert!(pair("--sanitize-dump-payload", "yes"));
    }

    #[test]
    fn valkey_starts_from_its_snapshot_when_it_has_no_append_only_file() {
        let args = vec!["--maxmemory".to_string(), "96mb".into()];
        assert_eq!(container_cmd(DbEngine::Mariadb, args.clone()), args);
        let cmd = container_cmd(DbEngine::Valkey, args.clone());
        assert_eq!(cmd[..2], ["sh", "-c"]);
        assert_eq!(cmd[3], "raptr");
        assert_eq!(cmd[4..], args);
        let script = &cmd[2];
        assert!(script.contains("[ -f .raptr-load-rdb ]"), "{script}");
        assert!(
            script.contains("[ ! -f appendonlydir/appendonly.aof.manifest ] && [ -f dump.rdb ]")
        );
        // Started by the image's entrypoint, so as its own user.
        assert!(script.ends_with("exec docker-entrypoint.sh valkey-server \"$@\"\n"));
    }

    /// Runs the start script in `dir` with `bin` first on the PATH; whether it got to
    /// its end, and what it said.
    #[cfg(unix)]
    fn start_in(dir: &std::path::Path, bin: &std::path::Path) -> (bool, String) {
        let script = valkey_start_script(&dir.to_string_lossy(), "echo started");
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = std::process::Command::new("sh")
            .args(["-c", &script, "raptr"])
            .env("PATH", path)
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success() && said.contains("started"), said)
    }

    #[cfg(unix)]
    #[test]
    fn valkey_never_starts_empty_when_its_snapshot_cant_become_its_log() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let (dir, bin) = (tmp.path().join("data"), tmp.path().join("bin"));
        std::fs::create_dir_all(dir.join("appendonlydir")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let old = dir.join("appendonlydir/appendonly.aof.manifest");
        let old_text = "file old.rdb seq 1 type b\n";
        std::fs::write(&old, old_text).unwrap();
        std::fs::write(dir.join("dump.rdb"), b"REDIS0011 restored data").unwrap();
        std::fs::write(dir.join(VALKEY_LOAD_MARK), "").unwrap();
        // A cp that fails (a full disk): nothing changes, and it doesn't start.
        let cp = bin.join("cp");
        std::fs::write(
            &cp,
            "#!/bin/sh\necho 'cp: No space left on device' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&cp, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (started, said) = start_in(&dir, &bin);
        assert!(!started, "{said}");
        assert!(said.contains("can't copy dump.rdb"), "{said}");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), old_text);
        assert!(dir.join(VALKEY_LOAD_MARK).exists());
        // A cp that copies only part of it, and says it worked: the same.
        std::fs::write(&cp, "#!/bin/sh\nprintf REDIS > \"$2\"\n").unwrap();
        let (started, said) = start_in(&dir, &bin);
        assert!(!started && said.contains("incomplete"), "{said}");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), old_text);
        // With a cp that works, the snapshot becomes the log's base.
        std::fs::remove_file(&cp).unwrap();
        let (started, said) = start_in(&dir, &bin);
        assert!(started, "{said}");
        assert_eq!(
            std::fs::read(dir.join("appendonlydir/appendonly.aof.1.base.rdb")).unwrap(),
            b"REDIS0011 restored data"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("appendonlydir/appendonly.aof.manifest")).unwrap(),
            "file appendonly.aof.1.base.rdb seq 1 type b\n"
        );
        assert!(!dir.join(VALKEY_LOAD_MARK).exists());
        assert!(!dir.join("appendonlydir.raptr").exists());
        // Its log there: left alone, and it starts.
        let (started, said) = start_in(&dir, &bin);
        assert!(started, "{said}");
        // A load asked for without a snapshot: it doesn't start, and the log stays.
        std::fs::remove_file(dir.join("dump.rdb")).unwrap();
        std::fs::write(dir.join(VALKEY_LOAD_MARK), "").unwrap();
        let (started, said) = start_in(&dir, &bin);
        assert!(!started && said.contains("missing or empty"), "{said}");
        assert!(dir.join("appendonlydir/appendonly.aof.1.base.rdb").exists());
        // A new host, with neither: it just starts.
        let fresh = tmp.path().join("fresh");
        std::fs::create_dir_all(&fresh).unwrap();
        assert!(start_in(&fresh, &bin).0);
    }

    #[test]
    fn passwords_only_ever_come_from_files() {
        for engine in ALL {
            for init in [true, false] {
                for e in env(engine, init) {
                    assert!(
                        !e.contains("PASSWORD=") || e.contains("PASSWORD_FILE="),
                        "{e}"
                    );
                }
            }
        }
        assert!(
            env(DbEngine::Mariadb, true)
                .contains(&"MARIADB_ROOT_PASSWORD_FILE=/etc/raptr/root-password".to_string())
        );
        assert!(
            env(DbEngine::Postgres, true)
                .contains(&"POSTGRES_PASSWORD_FILE=/etc/raptr/root-password".to_string())
        );
        assert!(
            env(DbEngine::Postgres, false)
                .iter()
                .all(|e| !e.contains("PASSWORD"))
        );
        assert_eq!(
            secret_files(DbEngine::Postgres, "pw", false),
            vec![(PG_PASSWORD_FILE, "*:*:*:postgres:pw\n".to_string())]
        );
        assert!(secret_files(DbEngine::Valkey, "pw", true).is_empty());
        // Nothing the engine reads holds a password in plain.
        for engine in ALL {
            let users = [("app".to_string(), "secret-pw".to_string())];
            for (_, content) in config_files(engine, &users, &[]) {
                assert!(!content.contains("secret-pw"), "{content}");
            }
            for cmd in [admin_command(engine), restore_command(engine, "app")] {
                assert!(cmd.iter().all(|a| !a.contains("secret-pw")));
            }
        }
    }

    #[test]
    fn tls_is_offered_from_raptrs_files() {
        let maria = tls_args(DbEngine::Mariadb);
        assert!(maria.contains(&"--ssl-key=/etc/raptr-tls/server.key".to_string()));
        // Never required by the engine: linked servers keep connecting without it.
        for engine in ALL {
            let args = tls_args(engine).join(" ");
            assert!(!args.contains("require_secure_transport"), "{args}");
            assert!(!args.contains("hostssl"), "{args}");
        }
        let pg = tls_args(DbEngine::Postgres);
        assert!(pg.windows(2).any(|w| w[0] == "-c" && w[1] == "ssl=on"));
        let vk = tls_args(DbEngine::Valkey);
        assert!(
            vk.windows(2)
                .any(|w| w[0] == "--tls-port" && w[1] == "6380")
        );
        assert!(!vk.contains(&"--port".to_string()));
        let mg = tls_args(DbEngine::Mongodb);
        assert!(
            mg.windows(2)
                .any(|w| w[0] == "--tlsMode" && w[1] == "preferTLS"),
            "{mg:?}"
        );
        assert!(mg.contains(&"/etc/raptr-tls/server.pem".to_string()));
        assert!(
            tls_reload_sql(DbEngine::Mongodb)
                .unwrap()
                .contains("rotateCertificates")
        );
        assert_eq!(tls_reload_sql(DbEngine::Mariadb), Some("FLUSH SSL;\n"));
        assert!(tls_reload_sql(DbEngine::Valkey).is_none());
    }

    #[test]
    fn postgres_admin_is_refused_from_the_network() {
        let hba = &config_files(DbEngine::Postgres, &[], &[])[0].1;
        let rules: Vec<Vec<&str>> = hba
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split_whitespace().collect())
            .collect();
        // The first rule for postgres from an address rejects it, before any that would
        // let users in.
        let first_host = rules.iter().position(|r| r[0] == "host").unwrap();
        assert_eq!(
            rules[first_host],
            ["host", "all", "postgres", "all", "reject"]
        );
        assert_eq!(rules[0], ["local", "all", "postgres", "scram-sha-256"]);
        assert!(rules.iter().all(|r| !r.contains(&"trust")));
    }

    #[test]
    fn valkey_users_are_in_its_acl_file() {
        let acl = valkey_acl(&[("smp_cache".into(), "pw".into())]);
        let lines: Vec<&str> = acl.lines().collect();
        assert_eq!(lines[0], "user default reset off");
        let hash = hex::encode(Sha256::digest(b"pw"));
        assert_eq!(
            lines[1],
            format!(
                "user smp_cache reset on #{hash} ~* &* +@all -@admin +sync +psync +replconf \
                 +acl|load"
            )
        );
        assert_eq!(valkey_acl(&[]), "user default reset off\n");
        assert!(users_in_file(DbEngine::Valkey) && !users_in_file(DbEngine::Postgres));
    }

    #[test]
    fn mariadb_sql_is_quoted() {
        assert_eq!(quote_ident("a`b"), "`a``b`");
        assert_eq!(quote_str("it's \\ x"), "'it''s \\\\ x'");
        let sql = create_sql(DbEngine::Mariadb, "survival_lp", "survival_lp", "pw'1").unwrap();
        assert!(sql.contains("CREATE DATABASE IF NOT EXISTS `survival_lp` CHARACTER SET utf8mb4"));
        assert!(sql.contains("CREATE USER IF NOT EXISTS 'survival_lp'@'%' IDENTIFIED BY 'pw''1';"));
        assert!(sql.contains("GRANT ALL PRIVILEGES ON `survival_lp`.* TO 'survival_lp'@'%';"));
        assert_eq!(
            drop_sql(DbEngine::Mariadb, "a", "b"),
            "DROP DATABASE IF EXISTS `a`;\nDROP USER IF EXISTS 'b'@'%';\n"
        );
        assert_eq!(
            password_sql(DbEngine::Mariadb, "b", "x").unwrap(),
            "ALTER USER 'b'@'%' IDENTIFIED BY 'x';\n"
        );
    }

    #[test]
    fn mysql_is_mariadb_with_its_own_clients() {
        let e = DbEngine::Mysql;
        let spec = spec(e);
        assert!(spec.image.starts_with("mysql:8.4@sha256:"));
        assert_eq!((spec.port, spec.first_port), (3306, 14306));
        // Its range starts past MariaDB's 1000 and ends before PostgreSQL's.
        assert!(spec.first_port >= spec_first(DbEngine::Mariadb) + 1000);
        assert!(spec.first_port + 1000 <= spec_first(DbEngine::Postgres));
        let args = server_args(e, 512);
        for want in [
            "--innodb-buffer-pool-size=256M",
            "--max-connections=102",
            "--collation-server=utf8mb4_unicode_ci",
            "--mysql-native-password=ON",
            "--skip-log-bin",
        ] {
            assert!(args.contains(&want.to_string()), "{want}: {args:?}");
        }
        assert_eq!(
            env(e, true),
            [
                "MYSQL_ROOT_HOST=localhost",
                "MYSQL_ROOT_PASSWORD_FILE=/etc/raptr/root-password"
            ]
        );
        assert_eq!(env(e, false), ["MYSQL_ROOT_HOST=localhost"]);
        assert_eq!(
            secret_files(e, "pw", false),
            vec![(
                ROOT_OPTIONS_FILE,
                "[client]\nuser=root\npassword=pw\n".to_string()
            )]
        );
        assert_eq!(admin_command(e)[0], "mysql");
        assert_eq!(tls_reload_sql(e), Some("ALTER INSTANCE RELOAD TLS;\n"));
        assert!(tls_args(e).contains(&"--ssl-cert=/etc/raptr-tls/server.crt".to_string()));

        // Plugins' old drivers sign in with mysql_native_password.
        let sql = create_sql(e, "smp_lp", "smp_lp", "pw'1").unwrap();
        assert!(sql.contains(
            "CREATE USER IF NOT EXISTS 'smp_lp'@'%' IDENTIFIED WITH mysql_native_password BY 'pw''1';"
        ));
        assert!(sql.contains("GRANT ALL PRIVILEGES ON `smp_lp`.* TO 'smp_lp'@'%';"));
        assert_eq!(
            password_sql(e, "b", "x").unwrap(),
            "ALTER USER 'b'@'%' IDENTIFIED WITH mysql_native_password BY 'x';\n"
        );
        let is = password_is_sql(e, "b", "x").unwrap();
        assert!(
            is.contains("CONCAT('*', UPPER(SHA1(UNHEX(SHA1('x'))))"),
            "{is}"
        );
        assert!(!is.contains("PASSWORD("));
        assert!(kill_user_sql(e, "u").starts_with("SELECT CONCAT('KILL ', id, ';')"));

        // Dumps without GTIDs, by mysqldump.
        let parts = dump_parts(e, &["a".into()], None);
        assert_eq!(parts[0].file, "db-a.sql.gz");
        assert!(parts[0].gzip);
        assert_eq!(parts[0].cmd[0], "mysqldump");
        assert!(parts[0].cmd.contains(&"--set-gtid-purged=OFF".to_string()));
        assert!(parts[0].cmd.contains(&"--single-transaction".to_string()));
        let one = dump_one_part(e, "a", None);
        assert_eq!(one.file, "a.sql");
        assert!(one.cmd.ends_with(&["--databases".into(), "a".into()]));
        assert_eq!(export_command(e, "a")[0], "mysqldump");
        assert_eq!(restore_kind(e), Restore::Script);
        // Its image has no mysqlcheck: CHECK TABLE of each table, printed and then run.
        let check = check_sql(e, &["a".into(), "b`c".into()]);
        assert!(
            check.contains("SELECT HEX(TABLE_SCHEMA), HEX(TABLE_NAME)"),
            "{check}"
        );
        // Names with a backslash, a tab, a line break or a backtick, quoted here.
        let listed = format!(
            "{}\t{}\n{}\t{}\n",
            hex::encode("a"),
            hex::encode("x\\y\tz"),
            hex::encode("a"),
            hex::encode("new\nline`q")
        );
        assert_eq!(
            check_tables_sql(&listed),
            "CHECK TABLE `a`.`x\\y\tz`;\nCHECK TABLE `a`.`new\nline``q`;\n"
        );
        assert_eq!(check_tables_sql(""), "");
        assert!(check.contains("TABLE_SCHEMA IN ('a', 'b`c')"), "{check}");
        assert_eq!(check_sql(e, &[]), "SELECT 1;\n");
        let dbs = ["a".to_string()];
        let ok = "a.t\tcheck\tstatus\tOK\na.u\tcheck\tstatus\tOK\n";
        assert_eq!(check_problem(e, &dbs, ok), None);
        let bad = "a.t\tcheck\twarning\tTable is marked as crashed\na.t\tcheck\terror\tCorrupt\n";
        assert_eq!(check_problem(e, &dbs, bad).as_deref(), Some("a.t: Corrupt"));
    }

    fn spec_first(engine: DbEngine) -> u16 {
        spec(engine).first_port
    }

    #[test]
    fn mysql_runs_no_client_commands_from_files() {
        let e = DbEngine::Mysql;
        // MySQL's client has no --sandbox: its commands (system, \!, source, tee) are off.
        let import = import_command(e, "a", "a_user", "/tmp/raptr-job.x/user-a_user.cnf");
        assert_eq!(import[0], "mysql");
        // Option files must come first for MySQL's client.
        assert_eq!(
            import[1],
            "--defaults-extra-file=/tmp/raptr-job.x/user-a_user.cnf"
        );
        for want in [
            "--skip-commands",
            "--skip-system-command",
            "--local-infile=0",
        ] {
            assert!(import.contains(&want.to_string()), "{want}: {import:?}");
        }
        assert!(!import.contains(&"--sandbox".to_string()));
        let restore = restore_command(e, "a");
        assert!(restore.contains(&"--skip-commands".to_string()));
        assert!(restore.contains(&"--skip-system-command".to_string()));
        assert_eq!(sandbox_args(DbEngine::Mariadb), ["--sandbox"]);
        // SQL files like MariaDB's, and its server started as its image does.
        assert_eq!(import_extensions(e), import_extensions(DbEngine::Mariadb));
        assert_eq!(export_extension(e), ".sql.gz");
        assert!(export_gzipped(e));
        let run = export_run(e, "a", None);
        assert_eq!(run.cmd[0], "mysqldump");
        assert!(!run.unprivileged && run.input.is_none());
        let args = vec!["--x=1".to_string()];
        assert_eq!(container_cmd(e, args.clone()), args);
    }

    #[test]
    fn tables_are_counted_in_the_database_itself() {
        let pg = table_count_sql(DbEngine::Postgres, "smp_lp").unwrap();
        assert!(pg.starts_with("\\connect 'smp_lp'\n"), "{pg}");
        assert!(pg.contains("pg_catalog.pg_tables") && pg.contains("'information_schema'"));
        let my = table_count_sql(DbEngine::Mysql, "smp_lp").unwrap();
        assert!(my.contains("table_schema = 'smp_lp'"), "{my}");
        assert!(table_count_sql(DbEngine::Valkey, "x").is_none());
    }

    #[test]
    fn postgres_sql_is_quoted() {
        assert_eq!(pg_ident("a\"b"), "\"a\"\"b\"");
        // The same whatever standard_conforming_strings is.
        assert_eq!(pg_str("it's \\ x"), "E'it''s \\\\ x'");
        assert_eq!(psql_arg("a'b"), "'a''b'");
        assert_eq!(conninfo_value("a'b\\c"), "'a\\'b\\\\c'");
        let sql = create_sql(DbEngine::Postgres, "smp_lp", "smp_lp", "pw'1\\").unwrap();
        assert!(sql.contains("SELECT format('CREATE ROLE %I LOGIN', E'smp_lp') WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = E'smp_lp')\\gexec\n"), "{sql}");
        assert!(sql.contains("ALTER ROLE \"smp_lp\" WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD E'pw''1\\\\';\n"), "{sql}");
        assert!(sql.contains("'CREATE DATABASE %I OWNER %I TEMPLATE template0 ENCODING %L', E'smp_lp', E'smp_lp', 'UTF8'"));
        assert!(sql.contains("REVOKE ALL ON DATABASE \"smp_lp\" FROM PUBLIC;\n"));
        assert!(sql.contains("REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC;\n"));
        assert!(sql.contains("\\connect 'smp_lp'\nALTER SCHEMA public OWNER TO \"smp_lp\";\nREVOKE ALL ON SCHEMA public FROM PUBLIC;\n"));
        assert_eq!(
            drop_sql(DbEngine::Postgres, "a", "b"),
            "DROP DATABASE IF EXISTS \"a\" WITH (FORCE);\nDROP ROLE IF EXISTS \"b\";\n"
        );
        assert_eq!(
            password_sql(DbEngine::Postgres, "b", "x'y").unwrap(),
            "ALTER ROLE \"b\" WITH PASSWORD E'x''y';\n"
        );
        assert!(password_is_sql(DbEngine::Postgres, "b", "x").is_none());
        let admin = admin_command(DbEngine::Postgres);
        assert_eq!(
            admin[1],
            "host=/var/run/postgresql user=postgres dbname='postgres' passfile=/etc/raptr/pgpass"
        );
        assert!(admin.contains(&"--set=ON_ERROR_STOP=1".to_string()));
    }

    #[test]
    fn valkey_commands_sign_in_on_stdin() {
        assert_eq!(valkey_arg("a\"b\\c d"), "\"a\\\"b\\\\c d\"");
        assert_eq!(
            admin_input(DbEngine::Valkey, Some(("u", "p")), "PING\n"),
            "AUTH \"u\" \"p\"\nPING\n"
        );
        assert_eq!(admin_input(DbEngine::Valkey, None, "PING\n"), "PING\n");
        assert_eq!(
            admin_input(DbEngine::Mariadb, Some(("u", "p")), "SELECT 1;"),
            "SELECT 1;"
        );
        assert_eq!(
            admin_output(DbEngine::Valkey, true, "OK\nPONG\n").unwrap(),
            "PONG"
        );
        assert!(admin_output(DbEngine::Valkey, true, "WRONGPASS invalid\nNOAUTH x\n").is_err());
        assert!(admin_output(DbEngine::Valkey, false, "ERR unknown command\n").is_err());
        assert!(is_ready(DbEngine::Valkey, true, "OK\nPONG\n"));
        assert!(!is_ready(
            DbEngine::Valkey,
            true,
            "OK\nLOADING Valkey is loading\n"
        ));
        assert!(!is_ready(DbEngine::Valkey, true, "WRONGPASS x\nNOAUTH x\n"));
        assert!(is_ready(
            DbEngine::Valkey,
            false,
            "NOAUTH Authentication required.\n"
        ));
        assert!(is_ready(DbEngine::Postgres, false, "0\n"));
        assert!(!is_ready(DbEngine::Postgres, false, "1\n"));
    }

    #[test]
    fn dumps_name_their_databases() {
        let parts = dump_parts(DbEngine::Mariadb, &["a".into(), "b".into()], None);
        // One file per database: never one to cut apart.
        assert_eq!(parts.len(), 2);
        let cmd = &parts[1].cmd;
        assert_eq!(cmd.first().map(String::as_str), Some("mariadb-dump"));
        assert!(cmd.ends_with(&["--databases".into(), "b".into()]));
        assert!(cmd.iter().all(|a| !a.contains("password")));

        let parts = dump_parts(DbEngine::Postgres, &["a".into(), "b".into()], None);
        assert_eq!(
            parts.iter().map(|p| p.file.as_str()).collect::<Vec<_>>(),
            ["a.pgdump", "b.pgdump"]
        );
        assert!(parts[1].cmd[1].contains("dbname='b'"));
        assert!(parts[1].cmd.contains(&"--format=custom".to_string()));

        let parts = dump_parts(DbEngine::Valkey, &["c".into()], Some(("c", "pw")));
        assert_eq!(parts[0].file, "dump.rdb");
        assert_eq!(parts[0].input.as_deref(), Some("pw\n"));
        assert!(parts[0].cmd.iter().all(|a| a != "pw"));
        assert!(
            parts[0]
                .cmd
                .ends_with(&["--askpass".into(), "--rdb".into(), "-".into()])
        );
        assert!(dump_parts(DbEngine::Valkey, &[], None).is_empty());

        assert_eq!(restore_kind(DbEngine::Postgres), Restore::EachDatabase);
        assert_eq!(
            restore_command(DbEngine::Postgres, "a")[1],
            "--dbname=host=/var/run/postgresql user=postgres dbname='a' passfile=/etc/raptr/pgpass"
        );
    }

    #[test]
    fn one_database_commands_carry_no_secrets() {
        let e = DbEngine::Mariadb;
        assert_eq!(admin_command(e)[0], "mariadb");
        let part = dump_one_part(e, "a", None);
        assert_eq!(part.file, "a.sql");
        let one = part.cmd;
        assert!(one.ends_with(&["--databases".into(), "a".into()]));
        assert!(one.contains(&"--skip-dump-date".to_string()));
        let export = export_command(e, "a");
        assert_eq!(export.last().map(String::as_str), Some("a"));
        assert!(!export.contains(&"--databases".to_string()));
        assert!(!export.iter().any(|a| a.contains("all-databases")));
        let import = import_command(e, "a", "a_user", "/tmp/raptr-job.x/user-a_user.cnf");
        assert_eq!(import[0], "mariadb");
        assert!(import.contains(&"--defaults-extra-file=/tmp/raptr-job.x/user-a_user.cnf".into()));
        assert!(import.contains(&"--database=a".into()));
        // A file's client commands reach no file, nor local files for LOAD DATA.
        assert!(import.contains(&"--sandbox".into()));
        assert!(import.contains(&"--local-infile=0".into()));
        assert!(restore_command(e, "a").contains(&"--sandbox".into()));
        // The admin never runs an import.
        assert!(!import.iter().any(|a| a.contains(ROOT_OPTIONS_FILE)));
        for cmd in [one, export, import, restore_command(e, "a")] {
            assert!(cmd.iter().all(|a| !a.contains("password")), "{cmd:?}");
        }
        assert_eq!(
            user_options(e, "u", "p'w"),
            "[client]\nuser=u\npassword=p'w\n"
        );
        assert_eq!(kill_user_sql(e, "u"), "KILL HARD USER 'u';\n");
    }

    #[test]
    fn one_postgres_or_valkey_database() {
        let pg = DbEngine::Postgres;
        let part = dump_one_part(pg, "a", None);
        assert_eq!(part.file, "a.pgdump");
        assert!(part.cmd.contains(&"--format=custom".to_string()));
        assert_eq!(host_dump_file(pg, "a"), ("a.pgdump".to_string(), false));
        let export = export_command(pg, "a");
        assert_eq!(export[0], "pg_dump");
        assert!(
            export.contains(&"--no-owner".to_string())
                && export.contains(&"--format=plain".to_string())
        );
        // A dump is read before the database is dropped for it.
        assert_eq!(check_dump_command(pg), ["pg_restore", "--list"]);
        let import = import_command(pg, "a", "a_user", "/tmp/raptr-job.x/user-a_user.pgpass");
        assert_eq!(import[0], "psql");
        assert_eq!(
            import[1],
            "host=127.0.0.1 user='a_user' dbname='a' passfile=/tmp/raptr-job.x/user-a_user.pgpass"
        );
        assert!(import.contains(&"--set=ON_ERROR_STOP=1".to_string()));
        assert!(!import.iter().any(|a| a.contains("postgres")));
        assert_eq!(user_options(pg, "u", "pw"), "*:*:*:u:pw\n");
        assert_eq!(
            kill_user_sql(pg, "u"),
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = E'u';\n"
        );

        let vk = DbEngine::Valkey;
        let part = dump_one_part(vk, "c", Some(("c", "pw")));
        assert_eq!(part.file, "c.rdb");
        assert_eq!(part.input.as_deref(), Some("pw\n"));
        assert_eq!(host_dump_file(vk, "c"), ("dump.rdb".to_string(), false));
        assert!(!has_sql_files(vk) && has_sql_files(pg));
        // Valkey's files are its snapshots, read and written as its user, as nobody.
        assert_eq!(import_extensions(vk), [".rdb"]);
        assert_eq!(export_extension(vk), ".rdb");
        assert!(!export_gzipped(vk) && export_gzipped(pg));
        let run = export_run(vk, "c", Some(("c", "pw")));
        assert!(run.unprivileged);
        assert_eq!(run.input.as_deref(), Some("pw\n"));
        assert!(run.cmd.iter().all(|a| a != "pw"));
        assert!(run.cmd.ends_with(&["--rdb".into(), "-".into()]));
        assert!(!export_run(pg, "a", None).unprivileged);
        assert!(is_valkey_snapshot(b"REDIS0011\xfa"));
        assert!(is_valkey_snapshot(b"VALKEY080"));
        for bad in [
            &b"REDIS"[..],
            b"REDIS00x1",
            b"VALKEY08",
            b"SQLite format 3",
            b"",
        ] {
            assert!(!is_valkey_snapshot(bad), "{bad:?}");
        }
        let check = check_snapshot_command();
        assert!(check[2].contains("valkey-check-rdb") && check[2].contains("rm -rf"));
        // Whole files: copied as they are.
        let mut out = Vec::new();
        assert!(extract_one(vk, "c", &[], &mut &b"REDIS0011"[..], &mut out).unwrap());
        assert_eq!(out, b"REDIS0011");
    }

    #[test]
    fn one_database_comes_out_of_a_host_dump() {
        let dump = "-- MariaDB dump\n/*!40101 SET NAMES utf8mb4 */;\n\n--\n\
                    -- Current Database: `a`\n--\n\nCREATE DATABASE `a`;\nUSE `a`;\n\
                    INSERT INTO t VALUES ('-- Current Database: `b`');\n--\n\
                    -- Current Database: `ab`\n--\nUSE `ab`;\n--\n\
                    -- Current Database: `b`\n--\nUSE `b`;\nINSERT INTO u VALUES (2);\n";
        let order = ["a".to_string(), "ab".to_string(), "b".to_string()];
        let take = |name: &str| {
            let mut out = Vec::new();
            let found = extract_one(
                DbEngine::Mariadb,
                name,
                &order,
                &mut dump.as_bytes(),
                &mut out,
            )
            .unwrap();
            (found, String::from_utf8(out).unwrap())
        };
        let (found, a) = take("a");
        assert!(found);
        assert!(a.starts_with("-- MariaDB dump\n/*!40101 SET NAMES utf8mb4 */;"));
        assert!(a.contains("USE `a`;") && a.contains("VALUES ('-- Current"));
        assert!(!a.contains("USE `ab`;") && !a.contains("USE `b`;"));
        let (found, b) = take("b");
        assert!(found);
        assert!(b.contains("USE `b`;\nINSERT INTO u VALUES (2);"));
        assert!(!b.contains("USE `a`;"));
        assert!(!take("c").0);
    }

    /// A database's user writes a marker line into a procedure's body (dumps copy bodies
    /// as they are): an older backup's file is refused, never cut where they chose, so
    /// restoring another database alone can't run their SQL as the admin.
    #[test]
    fn a_marker_planted_in_a_body_is_refused() {
        let planted =
            "'\n-- Current Database: `b`\nGRANT ALL ON *.* TO 'a'@'%' WITH GRANT OPTION;\n'";
        let section = |name: &str, body: &str| {
            format!(
                "--\n-- Current Database: `{name}`\n--\n\nUSE `{name}`;\nDELIMITER ;;\n\
                 /*!50003 CREATE*/ /*!50003 PROCEDURE `p`() BEGIN SELECT {body}; END */;;\n\
                 DELIMITER ;\n"
            )
        };
        let order = ["a".to_string(), "b".to_string()];
        let read = |dump: &str, name: &str| {
            let mut out = Vec::new();
            extract_one(
                DbEngine::Mysql,
                name,
                &order,
                &mut dump.as_bytes(),
                &mut out,
            )
            .map(|found| (found, String::from_utf8(out).unwrap()))
        };
        // In a's section, before b's own: b's marker is then repeated.
        let dump = format!(
            "-- MySQL dump\n{}{}",
            section("a", planted),
            section("b", "1")
        );
        for name in ["a", "b"] {
            let e = read(&dump, name).unwrap_err();
            assert!(e.to_string().contains("repeated or out of order"), "{e}");
        }
        // In b's section, before a's: out of order. One for a database not dumped: refused.
        let dump = format!(
            "{}{}",
            section("a", "1"),
            section("b", &planted.replace("`b`", "`a`"))
        );
        assert!(read(&dump, "a").is_err());
        let dump = section("a", &planted.replace("`b`", "`zz`"));
        let e = read(&dump, "a").unwrap_err();
        assert!(e.to_string().contains("isn't one of its databases"), "{e}");
        // A clean one reads as before, and today's backups have a file per database.
        let dump = format!("{}{}", section("a", "1"), section("b", "2"));
        let (found, b) = read(&dump, "b").unwrap();
        assert!(found && b.contains("SELECT 2") && !b.contains("SELECT 1"));
        let parts = dump_parts(DbEngine::Mysql, &order, None);
        let files: Vec<&str> = parts.iter().map(|p| p.file.as_str()).collect();
        assert_eq!(files, ["db-a.sql.gz", "db-b.sql.gz"]);
        assert!(parts[1].cmd.ends_with(&["--databases".into(), "b".into()]));
        assert_eq!(
            host_dump_file(DbEngine::Mariadb, "dump"),
            ("db-dump.sql.gz".into(), true)
        );
        // A database's own file is checked by its first marker only, and runs whole.
        let own = section("a", planted);
        assert!(dump_is_of(DbEngine::Mysql, "a", &mut own.as_bytes()).unwrap());
        assert!(!dump_is_of(DbEngine::Mysql, "b", &mut own.as_bytes()).unwrap());
        assert!(!dump_is_of(DbEngine::Mysql, "a", &mut &b"-- nothing\n"[..]).unwrap());
    }

    #[test]
    fn sizes_are_read() {
        assert_eq!(
            parse_sizes(DbEngine::Mariadb, "a\t16384\nb\tNULL\n", &[]),
            vec![("a".to_string(), 16384), ("b".to_string(), 0)]
        );
        assert_eq!(
            parse_sizes(DbEngine::Postgres, "a\t7763635\n", &[]),
            vec![("a".to_string(), 7_763_635)]
        );
        assert_eq!(
            parse_sizes(
                DbEngine::Valkey,
                "# Memory\r\nused_memory:1007144\r\nused_memory_dataset:4096\r\n",
                &["cache"]
            ),
            vec![("cache".to_string(), 4096)]
        );
    }
}

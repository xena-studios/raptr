//! What each engine needs: its image (pinned by multi-arch index digest), port, default
//! memory and settings sized to it, how it's set up so its admin can only sign in from
//! inside the container, and the commands (run in the container with `exec`, SQL and
//! passwords on stdin, never as arguments) to make and drop a database and its user,
//! change a password, check it answers, dump and restore.
//!
//! MariaDB's admin is `root@localhost` only (`MARIADB_ROOT_HOST=localhost`), with a
//! random password given at setup through `MARIADB_ROOT_PASSWORD_FILE`. Raptr signs in
//! as it over the container's own socket with an option file (`/etc/raptr/root.cnf`,
//! 0600, root's) it puts in each container it makes; the password is never an
//! environment variable or a command-line argument.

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
    /// Where it keeps its data inside the container (the volume goes there).
    pub data_dir: &'static str,
}

/// MariaDB 11.4 LTS (11.4.14 when pinned).
const MARIADB: EngineSpec = EngineSpec {
    image: "mariadb:11.4@sha256:221c31c85c2243416cd7067326bc803694243bcf1d1edd3e655bee3e3124a476",
    version: "11.4",
    port: 3306,
    first_port: 13306,
    default_memory_mb: 512,
    data_dir: "/var/lib/mysql",
};

pub fn spec(engine: DbEngine) -> EngineSpec {
    match engine {
        DbEngine::Mariadb => MARIADB,
    }
}

/// The least and most memory a host may have.
pub const MIN_MEMORY_MB: u32 = 256;
pub const MAX_MEMORY_MB: u32 = 65_536;

/// Where Raptr puts the admin's password and option file in each container it makes.
pub const SECRETS_DIR: &str = "/etc/raptr";
pub const ROOT_PASSWORD_FILE: &str = "root-password";
pub const ROOT_OPTIONS_FILE: &str = "root.cnf";
/// The volume's mark, written when the host is made, to notice a volume that's gone.
pub const MARK_FILE: &str = ".raptr-mark";

/// The server's settings, sized to its memory: half for InnoDB's buffer pool, about a
/// hundred connections at the default 512 MB.
pub fn server_args(engine: DbEngine, memory_mb: u32) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => {
            let pool = (memory_mb / 2).max(64);
            let connections = (memory_mb / 5).clamp(50, 500);
            vec![
                format!("--innodb-buffer-pool-size={pool}M"),
                format!("--max-connections={connections}"),
                "--character-set-server=utf8mb4".into(),
                "--collation-server=utf8mb4_unicode_ci".into(),
                "--skip-name-resolve".into(),
                "--performance-schema=OFF".into(),
            ]
        }
    }
}

/// The environment for the container. `init` when the volume is new: then the admin's
/// password is read from the file Raptr put there (never the variable itself).
pub fn env(engine: DbEngine, init: bool) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => {
            let mut env = vec![
                "MARIADB_ROOT_HOST=localhost".to_string(),
                "MARIADB_AUTO_UPGRADE=1".to_string(),
            ];
            if init {
                env.push(format!(
                    "MARIADB_ROOT_PASSWORD_FILE={SECRETS_DIR}/{ROOT_PASSWORD_FILE}"
                ));
            }
            env
        }
    }
}

/// The admin's option file: how Raptr's commands sign in.
pub fn root_options(engine: DbEngine, password: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!("[client]\nuser=root\npassword={password}\n"),
    }
}

/// The engine's client signed in as the admin over the local socket, reading SQL from
/// stdin; tab-separated output without column names.
pub fn admin_command(engine: DbEngine) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => vec![
            "mariadb".into(),
            format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
            "--batch".into(),
            "--skip-column-names".into(),
        ],
    }
}

/// A dump of `databases` (all of the host's, never the engine's own), consistent for
/// InnoDB, with routines, triggers and events, dropping each database before it's put
/// back.
pub fn dump_command(engine: DbEngine, databases: &[String]) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => {
            let mut cmd = vec![
                "mariadb-dump".into(),
                format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
                "--single-transaction".into(),
                "--routines".into(),
                "--triggers".into(),
                "--events".into(),
                "--add-drop-database".into(),
                "--databases".into(),
            ];
            cmd.extend(databases.iter().cloned());
            cmd
        }
    }
}

// One database: server backups, restoring one alone, import and export --------------
//
// Each engine fills in these arms. None of the commands carries a password: the admin
// signs in with its option file, a database's user with one Raptr puts in the container
// for the job ([`user_options`]) and removes after.

/// A dump of one database by itself, consistent, that drops and makes it again when
/// it's put back ([`restore_command`]). No date in it, so unchanged data is stored once
/// across server backups.
pub fn dump_one_command(engine: DbEngine, database: &str) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => vec![
            "mariadb-dump".into(),
            format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
            "--single-transaction".into(),
            "--routines".into(),
            "--triggers".into(),
            "--events".into(),
            "--skip-dump-date".into(),
            "--add-drop-database".into(),
            "--databases".into(),
            database.into(),
        ],
    }
}

/// The extension of [`dump_one_command`]'s output, in a server's backup: `sql`.
pub fn dump_extension(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb => "sql",
    }
}

/// Puts back one database from [`dump_one_command`]'s output (or the part of a host's
/// dump [`extract_one`] takes out), read on stdin, as the admin.
pub fn restore_command(engine: DbEngine, _database: &str) -> Vec<String> {
    match engine {
        // The dump says which database it's for.
        DbEngine::Mariadb => admin_command(engine),
    }
}

/// An export of one database to a file people keep: its tables, data, routines,
/// triggers and events, and nothing else (no other database, no users or passwords,
/// no `CREATE DATABASE`, so it imports into any database).
pub fn export_command(engine: DbEngine, database: &str) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => vec![
            "mariadb-dump".into(),
            format!("--defaults-extra-file={SECRETS_DIR}/{ROOT_OPTIONS_FILE}"),
            "--single-transaction".into(),
            "--routines".into(),
            "--triggers".into(),
            "--events".into(),
            database.into(),
        ],
    }
}

/// The file (in [`SECRETS_DIR`]) a database's user signs in with during an import.
pub fn user_options_file(user: &str) -> String {
    format!("user-{user}.cnf")
}

/// The content of [`user_options_file`].
pub fn user_options(engine: DbEngine, user: &str, password: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!("[client]\nuser={user}\npassword={password}\n"),
    }
}

/// Runs SQL from stdin in `database` as its own `user` (never the admin), so a file
/// can't reach anything that user can't. Stops at the first error.
pub fn import_command(engine: DbEngine, database: &str, user: &str) -> Vec<String> {
    match engine {
        DbEngine::Mariadb => vec![
            "mariadb".into(),
            format!(
                "--defaults-extra-file={SECRETS_DIR}/{}",
                user_options_file(user)
            ),
            // Over TCP, as servers sign in: the user is `'user'@'%'`.
            "--protocol=tcp".into(),
            "--host=127.0.0.1".into(),
            "--batch".into(),
            format!("--database={database}"),
        ],
    }
}

/// Ends every connection of `user` (an import that was cancelled).
pub fn kill_user_sql(engine: DbEngine, user: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!("KILL HARD USER {};\n", quote_str(user)),
    }
}

/// Copies the part of a host's dump ([`dump_command`]) that's `database` to `out`, so
/// it can be put back alone with [`restore_command`]. False when the dump doesn't hold
/// it.
pub fn extract_one(
    engine: DbEngine,
    database: &str,
    input: &mut dyn std::io::BufRead,
    out: &mut dyn std::io::Write,
) -> std::io::Result<bool> {
    match engine {
        DbEngine::Mariadb => {
            // mariadb-dump starts each database with this comment; what comes before the
            // first is the settings every part needs.
            const MARK: &str = "-- Current Database: ";
            let wanted = format!("{MARK}{}", quote_ident(database));
            let (mut header, mut inside, mut found) = (true, false, false);
            let mut line = Vec::new();
            loop {
                line.clear();
                if input.read_until(b'\n', &mut line)? == 0 {
                    break;
                }
                if line.starts_with(MARK.as_bytes()) {
                    header = false;
                    let text = String::from_utf8_lossy(&line);
                    inside = text.trim_end() == wanted;
                    found |= inside;
                }
                if header || inside {
                    out.write_all(&line)?;
                }
            }
            Ok(found)
        }
    }
}

/// `name` as an SQL identifier: `` `name` ``.
pub fn quote_ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// `text` as an SQL string: `'text'`.
pub fn quote_str(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

/// Makes the database and its user (or brings them back as they should be: also used
/// after a restore). Its user can reach this database and nothing else.
pub fn create_sql(engine: DbEngine, name: &str, user: &str, password: &str) -> String {
    match engine {
        DbEngine::Mariadb => {
            let (db, account) = (quote_ident(name), account(user));
            let pw = quote_str(password);
            format!(
                "CREATE DATABASE IF NOT EXISTS {db} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n\
                 CREATE USER IF NOT EXISTS {account} IDENTIFIED BY {pw};\n\
                 ALTER USER {account} IDENTIFIED BY {pw};\n\
                 GRANT ALL PRIVILEGES ON {db}.* TO {account};\n"
            )
        }
    }
}

pub fn drop_sql(engine: DbEngine, name: &str, user: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!(
            "DROP DATABASE IF EXISTS {};\nDROP USER IF EXISTS {};\n",
            quote_ident(name),
            account(user)
        ),
    }
}

pub fn password_sql(engine: DbEngine, user: &str, password: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!(
            "ALTER USER {} IDENTIFIED BY {};\n",
            account(user),
            quote_str(password)
        ),
    }
}

/// Answers `1` when `user`'s password is `password` (to tell whether a change took).
pub fn password_is_sql(engine: DbEngine, user: &str, password: &str) -> String {
    match engine {
        DbEngine::Mariadb => format!(
            "SELECT COUNT(*) FROM mysql.user WHERE User = {} AND Host = '%' AND \
             authentication_string = PASSWORD({});\n",
            quote_str(user),
            quote_str(password)
        ),
    }
}

/// Answers `0` once the server takes connections from the network (while it's being
/// set up it runs without networking).
pub fn ready_sql(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb => "SELECT @@skip_networking;\n",
    }
}

/// Each database's size: `name<TAB>bytes` lines.
pub fn sizes_sql(engine: DbEngine) -> &'static str {
    match engine {
        DbEngine::Mariadb => {
            "SELECT table_schema, SUM(data_length + index_length) FROM information_schema.tables \
             GROUP BY table_schema;\n"
        }
    }
}

/// Reads [`sizes_sql`]'s output.
pub fn parse_sizes(output: &str) -> Vec<(String, u64)> {
    output
        .lines()
        .filter_map(|line| {
            let (name, size) = line.split_once('\t')?;
            Some((name.to_string(), size.trim().parse().unwrap_or(0)))
        })
        .collect()
}

/// `'user'@'%'`: from any address, since servers reach it from this computer (through
/// the published port) or from their containers.
fn account(user: &str) -> String {
    format!("{}@'%'", quote_str(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_is_pinned_by_digest() {
        let image = spec(DbEngine::Mariadb).image;
        let (_, digest) = image.split_once("@sha256:").unwrap();
        assert_eq!(digest.len(), 64);
        assert!(image.starts_with("mariadb:11.4@"));
    }

    #[test]
    fn settings_are_sized_to_memory() {
        let args = server_args(DbEngine::Mariadb, 512);
        assert!(args.contains(&"--innodb-buffer-pool-size=256M".to_string()));
        assert!(args.contains(&"--max-connections=102".to_string()));
        assert!(args.contains(&"--collation-server=utf8mb4_unicode_ci".to_string()));
        // The password only ever comes from a file.
        assert!(env(DbEngine::Mariadb, true).iter().all(|e| {
            !e.starts_with("MARIADB_ROOT_PASSWORD=") && !e.starts_with("MYSQL_ROOT_PASSWORD=")
        }));
        assert!(
            env(DbEngine::Mariadb, true)
                .contains(&"MARIADB_ROOT_PASSWORD_FILE=/etc/raptr/root-password".to_string())
        );
        assert!(
            !env(DbEngine::Mariadb, false)
                .iter()
                .any(|e| e.contains("PASSWORD"))
        );
    }

    #[test]
    fn sql_is_quoted() {
        assert_eq!(quote_ident("a`b"), "`a``b`");
        assert_eq!(quote_str("it's \\ x"), "'it''s \\\\ x'");
        let sql = create_sql(DbEngine::Mariadb, "survival_lp", "survival_lp", "pw'1");
        assert!(sql.contains("CREATE DATABASE IF NOT EXISTS `survival_lp` CHARACTER SET utf8mb4"));
        assert!(sql.contains("CREATE USER IF NOT EXISTS 'survival_lp'@'%' IDENTIFIED BY 'pw''1';"));
        assert!(sql.contains("GRANT ALL PRIVILEGES ON `survival_lp`.* TO 'survival_lp'@'%';"));
        assert_eq!(
            drop_sql(DbEngine::Mariadb, "a", "b"),
            "DROP DATABASE IF EXISTS `a`;\nDROP USER IF EXISTS 'b'@'%';\n"
        );
        assert_eq!(
            password_sql(DbEngine::Mariadb, "b", "x"),
            "ALTER USER 'b'@'%' IDENTIFIED BY 'x';\n"
        );
    }

    #[test]
    fn dumps_name_their_databases() {
        let cmd = dump_command(DbEngine::Mariadb, &["a".into(), "b".into()]);
        assert_eq!(cmd.first().map(String::as_str), Some("mariadb-dump"));
        assert!(cmd.ends_with(&["--databases".into(), "a".into(), "b".into()]));
        assert!(cmd.iter().all(|a| !a.contains("password")));
    }

    #[test]
    fn one_database_commands_carry_no_secrets() {
        let e = DbEngine::Mariadb;
        let one = dump_one_command(e, "a");
        assert!(one.ends_with(&["--databases".into(), "a".into()]));
        assert!(one.contains(&"--skip-dump-date".to_string()));
        let export = export_command(e, "a");
        assert_eq!(export.last().map(String::as_str), Some("a"));
        assert!(!export.contains(&"--databases".to_string()));
        assert!(!export.iter().any(|a| a.contains("all-databases")));
        let import = import_command(e, "a", "a_user");
        assert_eq!(import[0], "mariadb");
        assert!(import.contains(&"--defaults-extra-file=/etc/raptr/user-a_user.cnf".into()));
        assert!(import.contains(&"--database=a".into()));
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
    fn one_database_comes_out_of_a_host_dump() {
        let dump = "-- MariaDB dump\n/*!40101 SET NAMES utf8mb4 */;\n\n--\n\
                    -- Current Database: `a`\n--\n\nCREATE DATABASE `a`;\nUSE `a`;\n\
                    INSERT INTO t VALUES ('-- Current Database: `b`');\n--\n\
                    -- Current Database: `ab`\n--\nUSE `ab`;\n--\n\
                    -- Current Database: `b`\n--\nUSE `b`;\nINSERT INTO u VALUES (2);\n";
        let take = |name: &str| {
            let mut out = Vec::new();
            let found =
                extract_one(DbEngine::Mariadb, name, &mut dump.as_bytes(), &mut out).unwrap();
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

    #[test]
    fn sizes_are_read() {
        assert_eq!(
            parse_sizes("a\t16384\nb\tNULL\n"),
            vec![("a".to_string(), 16384), ("b".to_string(), 0)]
        );
    }
}

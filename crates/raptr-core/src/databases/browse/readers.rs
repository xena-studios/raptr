//! Read-only users: one per database, for a dashboard, a report or browsing without
//! risk. It can read that database and nothing else:
//! - **MariaDB** and **MySQL**: `SELECT` and `SHOW VIEW` on the database.
//! - **PostgreSQL**: a role that may connect to the database, use its user's schemas and
//!   read their tables, now and (by default privileges) the ones its user makes later.
//!   A removed one stays as a role that can't sign in, so older backups that grant it
//!   something still restore.
//! - **Valkey**: an ACL user with the read commands only (`+@read -@write -@dangerous`)
//!   on every key, in the users file the host reads as it starts, and read again at once
//!   when it changes (`ACL LOAD`), so the host keeps running.
//! - **MongoDB**: a user in the database with its `read` role and nothing else.
//!
//! Its password is sealed like the others (`reader:<database id>`), and it's made again
//! after a restore along with the database's own user.
//!
//! The SQL editor's read-only queries run as it too, so what they can do is settled by
//! the engine's rights, not by reading their SQL: a MariaDB, MySQL, PostgreSQL or MongoDB
//! database without one gets one made for them, not shown (`internal`) until one is
//! asked for. MongoDB's finds run as it, always.

use std::sync::Arc;

use super::run::reader_key;
use crate::databases::store::Reader;
use crate::databases::{Database, DbEngine, DbHost, engines, host, secrets};
use crate::protocol::DatabaseReader;
use crate::server::Inner;
use crate::{Error, Event, Result};

/// What a Valkey read-only user may do.
pub(crate) const VALKEY_READER_RIGHTS: &str = "resetchannels ~* -@all +@read -@write -@dangerous";

fn no_database(id: &str) -> Error {
    Error::InvalidState(format!("There's no database {id}."))
}

fn quiet(line: String) {
    tracing::debug!("{line}");
}

/// The read-only user's name: the database's user, cut to fit with `_ro` after it, and
/// a number when another user of the host has that name.
pub(crate) fn reader_name(user: &str, taken: &[&str], max: usize) -> String {
    let base: String = user.chars().take(max - 3).collect();
    let first = format!("{base}_ro");
    if !taken.contains(&first.as_str()) {
        return first;
    }
    (2..)
        .map(|n| {
            let suffix = format!("_ro{n}");
            let cut: String = user.chars().take(max - suffix.len()).collect();
            format!("{cut}{suffix}")
        })
        .find(|u| !taken.contains(&u.as_str()))
        .expect("some number is free")
}

/// Makes the read-only user (or brings it back as it should be, after a restore). `None`
/// for Valkey, whose users are in its file.
pub(crate) fn create_sql(
    engine: DbEngine,
    database: &str,
    owner: &str,
    reader: &str,
    password: &str,
) -> Option<String> {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            let account = format!("{}@'%'", engines::quote_str(reader));
            let by = engines::identified_by(engine, password);
            Some(format!(
                "CREATE USER IF NOT EXISTS {account} {by};\n\
                 ALTER USER {account} {by};\n\
                 GRANT SELECT, SHOW VIEW ON {}.* TO {account};\n",
                engines::quote_ident(database)
            ))
        }
        DbEngine::Postgres => {
            let (role, reader_s, owner_s) = (
                engines::pg_ident(reader),
                engines::pg_str(reader),
                engines::pg_str(owner),
            );
            Some(format!(
                "SELECT format('CREATE ROLE %I LOGIN', {reader_s}) \
                 WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = {reader_s})\\gexec\n\
                 ALTER ROLE {role} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT \
                 PASSWORD {pw};\n\
                 GRANT CONNECT ON DATABASE {db} TO {role};\n\
                 \\connect {conn}\n\
                 SELECT format('GRANT USAGE ON SCHEMA %I TO %I', nspname, {reader_s}) FROM \
                 pg_namespace WHERE nspowner = (SELECT oid FROM pg_roles WHERE rolname = \
                 {owner_s})\\gexec\n\
                 SELECT format('GRANT SELECT ON ALL TABLES IN SCHEMA %I TO %I', nspname, \
                 {reader_s}) FROM pg_namespace WHERE nspowner = (SELECT oid FROM pg_roles WHERE \
                 rolname = {owner_s})\\gexec\n\
                 ALTER DEFAULT PRIVILEGES FOR ROLE {owner} GRANT SELECT ON TABLES TO {role};\n",
                pw = engines::pg_str(password),
                db = engines::pg_ident(database),
                conn = psql_arg(database),
                owner = engines::pg_ident(owner),
            ))
        }
        DbEngine::Valkey => None,
        DbEngine::Mongodb => Some(engines::mongo_user_js(
            database,
            reader,
            password,
            &["read"],
        )),
    }
}

/// Takes the read-only user away: its connections end and it can't sign in again.
/// PostgreSQL's role stays, without rights or a password (older backups may grant it
/// something).
pub(crate) fn remove_sql(
    engine: DbEngine,
    database: &str,
    owner: &str,
    reader: &str,
) -> Option<String> {
    match engine {
        DbEngine::Mariadb => Some(format!(
            "DROP USER IF EXISTS {}@'%';\nKILL HARD USER {};\n",
            engines::quote_str(reader),
            engines::quote_str(reader)
        )),
        // Its connections are ended next ([`engines::kill_user_sql`]).
        DbEngine::Mysql => Some(format!(
            "DROP USER IF EXISTS {}@'%';\n",
            engines::quote_str(reader)
        )),
        DbEngine::Postgres => {
            let role = engines::pg_ident(reader);
            Some(format!(
                "ALTER ROLE {role} WITH NOLOGIN PASSWORD NULL;\n\
                 REVOKE ALL ON DATABASE {db} FROM {role};\n\
                 SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = {r} \\g /dev/null\n\
                 \\connect {conn}\n\
                 ALTER DEFAULT PRIVILEGES FOR ROLE {owner} REVOKE ALL ON TABLES FROM {role};\n\
                 DROP OWNED BY {role};\n",
                db = engines::pg_ident(database),
                r = engines::pg_str(reader),
                conn = psql_arg(database),
                owner = engines::pg_ident(owner),
            ))
        }
        DbEngine::Valkey => None,
        DbEngine::Mongodb => {
            let (d, r) = (engines::js_str(database), engines::js_str(reader));
            Some(format!(
                "(function () {{\n\
                 \x20 const d = db.getSiblingDB({d});\n\
                 \x20 if (d.getUser({r})) {{ d.dropUser({r}); }}\n\
                 \x20 db.adminCommand({{ killAllSessionsByPattern: [{{ users: [{{ user: {r}, db: {d} }}] }}] }});\n\
                 }})();\n"
            ))
        }
    }
}

/// A removed PostgreSQL read-only user, made again (unable to sign in) into a host set up
/// afresh, so backups that grant it something restore.
fn placeholder_sql(reader: &str) -> String {
    let r = engines::pg_str(reader);
    format!(
        "SELECT format('CREATE ROLE %I NOLOGIN', {r}) \
         WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = {r})\\gexec\n"
    )
}

/// `text` as an argument of a `psql` command (`\connect`): `'text'`.
fn psql_arg(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

/// The Valkey host's read-only users and their passwords, for its users file.
pub(crate) fn file_readers(inner: &Inner, h: &DbHost) -> Result<Vec<(String, String)>> {
    if h.engine != DbEngine::Valkey {
        return Ok(Vec::new());
    }
    let state = inner.dbs.snapshot();
    let mut readers = Vec::new();
    for d in state.databases.iter().filter(|d| d.host == h.id) {
        if let Some(r) = state.reader(&d.id).filter(|r| !r.removed) {
            let password = secrets::require(&inner.paths, &reader_key(&d.id))?;
            readers.push((r.user.clone(), password));
        }
    }
    Ok(readers)
}

/// After a restore (or into a host set up afresh): each read-only user of the host's
/// databases, made again with its saved password and rights. `only`: just this
/// database's.
pub(crate) async fn restore(inner: &Inner, h: &DbHost, only: Option<&str>) -> Result<()> {
    if h.engine == DbEngine::Valkey {
        return Ok(());
    }
    let state = inner.dbs.snapshot();
    for r in &state.readers {
        let Some(d) = state.database(&r.database).filter(|d| d.host == h.id) else {
            continue;
        };
        if only.is_some_and(|o| o != d.id) {
            continue;
        }
        if r.removed {
            if h.engine == DbEngine::Postgres {
                host::admin_sql(inner, h, &placeholder_sql(&r.user), &[]).await?;
            }
            continue;
        }
        let Some(password) = secrets::get(&inner.paths, &reader_key(&d.id))? else {
            continue;
        };
        if let Some(sql) = create_sql(h.engine, &d.name, &d.user, &r.user, &password) {
            host::admin_sql(inner, h, &sql, &[&password]).await?;
        }
    }
    Ok(())
}

fn database(inner: &Inner, id: &str) -> Result<Database> {
    inner
        .dbs
        .snapshot()
        .database(id)
        .cloned()
        .ok_or_else(|| no_database(id))
}

/// The read-only user and how to reach the database as it from this computer.
pub(crate) fn view(inner: &Inner, id: &str) -> Result<Option<DatabaseReader>> {
    let state = inner.dbs.snapshot();
    let d = state.database(id).ok_or_else(|| no_database(id))?;
    let Some(r) = state.reader(id).filter(|r| r.shown()) else {
        return Ok(None);
    };
    let h = state.host(&d.host).ok_or_else(|| no_database(id))?;
    let c = crate::databases::Connection {
        host: "127.0.0.1".into(),
        port: h.port,
        database: d.name.clone(),
        user: r.user.clone(),
        password: String::new(),
    };
    Ok(Some(DatabaseReader {
        url: c.url_without_password(h.engine),
        user: r.user.clone(),
        host: c.host,
        port: c.port,
        database: c.database,
        created: r.created.clone(),
    }))
}

pub(crate) fn password(inner: &Inner, id: &str) -> Result<String> {
    if view(inner, id)?.is_none() {
        return Err(Error::InvalidState(format!(
            "{} has no read-only user.",
            database(inner, id)?.name
        )));
    }
    secrets::require(&inner.paths, &reader_key(id))
}

/// The host's users file again (Valkey), with its read-only users, read at once.
async fn rewrite_users(inner: &Inner, h: &DbHost, then: &str) -> Result<()> {
    let users = host::file_users(inner, h)?;
    host::reload_users(inner, h, &users, &users, then).await
}

pub(crate) async fn add(inner: &Arc<Inner>, id: &str) -> Result<DatabaseReader> {
    let d = database(inner, id)?;
    let lock = inner.dbs.host_lock(&d.host);
    let guard = lock.lock_owned().await;
    let result = async {
        if view(inner, id)?.is_some() {
            return Err(Error::InvalidState(format!(
                "{} already has a read-only user.",
                d.name
            )));
        }
        // One the browser made for its read-only queries is shown as it is.
        if inner
            .dbs
            .snapshot()
            .reader(id)
            .is_some_and(|r| r.internal && !r.removed)
        {
            inner.dbs.modify(&inner.paths, |s| {
                for r in s.readers.iter_mut().filter(|r| r.database == id) {
                    r.internal = false;
                }
                Ok(())
            })?;
        } else {
            make(inner, &d, false).await?;
        }
        view(inner, id)?.ok_or_else(|| no_database(id))
    }
    .await;
    drop(guard);
    host::release(inner, &d.host);
    inner.emit(Event::DatabasesChanged);
    result
}

/// For the browser's read-only queries: the database's read-only user, made (not shown)
/// when it has none, so they run with read-only rights whatever their SQL says.
/// MariaDB, MySQL and PostgreSQL only.
pub(crate) async fn ensure_internal(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let has = |inner: &Inner| inner.dbs.snapshot().reader(id).is_some_and(|r| !r.removed);
    if has(inner) {
        return Ok(());
    }
    let d = database(inner, id)?;
    let lock = inner.dbs.host_lock(&d.host);
    let guard = lock.lock_owned().await;
    let result = if has(inner) {
        Ok(())
    } else {
        make(inner, &d, true).await
    };
    drop(guard);
    if result.is_ok() {
        inner.emit(Event::DatabasesChanged);
    }
    result
}

/// Makes the read-only user of `d` (or brings back a removed one under its old name).
/// The caller holds the host's lock.
async fn make(inner: &Arc<Inner>, d: &Database, internal: bool) -> Result<()> {
    let id = d.id.as_str();
    let h = host::host(inner, &d.host)?;
    if internal && h.engine == DbEngine::Valkey {
        return Err(Error::InvalidState(
            "Valkey has no SQL to run read-only.".into(),
        ));
    }
    host::start_locked(inner, &h.id, &quiet).await?;
    let state = inner.dbs.snapshot();
    // A removed one comes back under its old name.
    let user = match state.reader(id) {
        Some(r) => r.user.clone(),
        None => {
            let mut taken: Vec<&str> = Vec::new();
            for other in state.databases.iter().filter(|o| o.host == h.id) {
                taken.push(&other.user);
                if let Some(r) = state.reader(&other.id) {
                    taken.push(&r.user);
                }
            }
            reader_name(&d.user, &taken, engines::spec(h.engine).max_user)
        }
    };
    let password = secrets::new_password();
    secrets::set(&inner.paths, &reader_key(id), &password)?;
    let reader = Reader {
        database: id.to_string(),
        user: user.clone(),
        created: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        removed: false,
        internal,
    };
    let saved = inner.dbs.modify(&inner.paths, |s| {
        s.readers.retain(|r| r.database != id);
        s.readers.push(reader.clone());
        Ok(())
    });
    let made = match saved {
        Err(e) => Err(e),
        Ok(()) => match create_sql(h.engine, &d.name, &d.user, &user, &password) {
            Some(sql) => host::admin_sql(inner, &h, &sql, &[&password])
                .await
                .map(|_| ()),
            None => rewrite_users(inner, &h, "add a read-only user").await,
        },
    };
    if let Err(e) = made {
        let _ = inner.dbs.modify(&inner.paths, |s| {
            s.readers.retain(|r| r.database != id);
            Ok(())
        });
        let _ = secrets::remove(&inner.paths, &reader_key(id));
        return Err(e);
    }
    Ok(())
}

pub(crate) async fn rotate(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let d = database(inner, id)?;
    let lock = inner.dbs.host_lock(&d.host);
    let guard = lock.lock_owned().await;
    let result = async {
        let Some(r) = view(inner, id)? else {
            return Err(Error::InvalidState(format!(
                "{} has no read-only user.",
                d.name
            )));
        };
        let h = host::host(inner, &d.host)?;
        host::start_locked(inner, &h.id, &quiet).await?;
        let key = reader_key(id);
        let old = secrets::get(&inner.paths, &key)?;
        let password = secrets::new_password();
        secrets::set(&inner.paths, &key, &password)?;
        let set = match engines::password_sql(h.engine, &r.user, &password) {
            Some(sql) => host::admin_sql(inner, &h, &sql, &[&password])
                .await
                .map(|_| ()),
            None => rewrite_users(inner, &h, "set a new password").await,
        };
        if let Err(e) = set {
            // The engine kept the old one (Valkey's users file is written from the saved
            // passwords at every start, so it gets the old one again too).
            if let Some(old) = old {
                secrets::set(&inner.paths, &key, &old)?;
            }
            return Err(e);
        }
        Ok(())
    }
    .await;
    drop(guard);
    host::release(inner, &d.host);
    inner.emit(Event::DatabasesChanged);
    result
}

pub(crate) async fn remove(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let d = database(inner, id)?;
    let lock = inner.dbs.host_lock(&d.host);
    let guard = lock.lock_owned().await;
    let result = async {
        let Some(r) = view(inner, id)? else {
            return Err(Error::InvalidState(format!(
                "{} has no read-only user.",
                d.name
            )));
        };
        let h = host::host(inner, &d.host)?;
        host::start_locked(inner, &h.id, &quiet).await?;
        // PostgreSQL's stays as a role that can't sign in; the others go.
        let keep = h.engine == DbEngine::Postgres;
        let saved: Vec<Reader> = inner
            .dbs
            .snapshot()
            .readers
            .into_iter()
            .filter(|x| x.database == id)
            .collect();
        inner.dbs.modify(&inner.paths, |s| {
            if keep {
                for reader in s.readers.iter_mut().filter(|x| x.database == id) {
                    reader.removed = true;
                }
            } else {
                s.readers.retain(|x| x.database != id);
            }
            Ok(())
        })?;
        let removed = match remove_sql(h.engine, &d.name, &d.user, &r.user) {
            Some(sql) => host::admin_sql(inner, &h, &sql, &[]).await.map(|_| ()),
            None => rewrite_users(inner, &h, "remove the read-only user").await,
        };
        if let Err(e) = removed {
            // Still there for the engine (a Valkey host that would restart with its
            // servers running, say): still there for Raptr, with its password.
            inner.dbs.modify(&inner.paths, |s| {
                s.readers.retain(|x| x.database != id);
                s.readers.extend(saved.iter().cloned());
                Ok(())
            })?;
            return Err(e);
        }
        // MySQL's DROP USER leaves its connections: they're ended by name.
        if h.engine == DbEngine::Mysql {
            let kill = engines::kill_user_sql(h.engine, &r.user);
            if let Ok(kills) = host::admin_sql(inner, &h, &kill, &[]).await {
                host::admin_kills(inner, &h, &kills).await;
            }
        }
        secrets::remove(&inner.paths, &reader_key(id))
    }
    .await;
    drop(guard);
    host::release(inner, &d.host);
    inner.emit(Event::DatabasesChanged);
    result
}

/// The database is being deleted: its read-only user goes with it (after its drop).
pub(crate) async fn drop_with(inner: &Inner, h: &DbHost, d: &Database) {
    let Some(r) = inner.dbs.snapshot().reader(&d.id).cloned() else {
        return;
    };
    let sql = match h.engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            format!("DROP USER IF EXISTS {}@'%';\n", engines::quote_str(&r.user))
        }
        DbEngine::Postgres => format!("DROP ROLE IF EXISTS {};\n", engines::pg_ident(&r.user)),
        DbEngine::Valkey => String::new(),
        DbEngine::Mongodb => {
            let (db_s, r) = (engines::js_str(&d.name), engines::js_str(&r.user));
            format!(
                "(function () {{ const d = db.getSiblingDB({db_s}); if (d.getUser({r})) {{ d.dropUser({r}); }} }})();\n"
            )
        }
    };
    if !sql.is_empty()
        && let Err(e) = host::admin_sql(inner, h, &sql, &[]).await
    {
        tracing::warn!("couldn't remove the read-only user of {}: {e}", d.name);
    }
    let _ = inner.dbs.modify(&inner.paths, |s| {
        s.readers.retain(|x| x.database != d.id);
        Ok(())
    });
    let _ = secrets::remove(&inner.paths, &reader_key(&d.id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_names_fit_and_are_unique() {
        assert_eq!(reader_name("smp_lp", &[], 32), "smp_lp_ro");
        let long = "a_very_long_server_name_for_tests_lp";
        let first = reader_name(long, &[], 32);
        assert_eq!(first.len(), 32);
        assert!(first.ends_with("_ro"));
        let second = reader_name(long, &[&first], 32);
        assert!(second.ends_with("_ro2") && second.len() == 32, "{second}");
        assert_eq!(reader_name("x", &["x_ro"], 63), "x_ro2");
    }

    #[test]
    fn reader_sql_reads_only() {
        let sql = create_sql(DbEngine::Mariadb, "smp_lp", "smp_lp", "smp_lp_ro", "p'w").unwrap();
        assert!(sql.contains("GRANT SELECT, SHOW VIEW ON `smp_lp`.* TO 'smp_lp_ro'@'%';"));
        assert!(sql.contains("IDENTIFIED BY 'p''w'"));
        assert!(!sql.contains("ALL PRIVILEGES"));
        let sql = create_sql(DbEngine::Postgres, "smp", "smp", "smp_ro", "pw").unwrap();
        assert!(
            sql.contains("GRANT CONNECT ON DATABASE \"smp\" TO \"smp_ro\";"),
            "{sql}"
        );
        assert!(sql.contains("\\connect 'smp'\n"));
        assert!(sql.contains("NOINHERIT"));
        assert!(sql.contains(
            "ALTER DEFAULT PRIVILEGES FOR ROLE \"smp\" GRANT SELECT ON TABLES TO \"smp_ro\";"
        ));
        assert!(!sql.contains("INSERT") && !sql.contains("ALL PRIVILEGES"));
        assert!(create_sql(DbEngine::Valkey, "c", "c", "c_ro", "pw").is_none());
        let js = create_sql(DbEngine::Mongodb, "shop", "shop", "shop_ro", "p\"w").unwrap();
        assert!(js.contains("db.getSiblingDB(\"shop\")"), "{js}");
        assert!(js.contains("[{ role: \"read\", db: \"shop\" }]"), "{js}");
        assert!(js.contains("pwd: \"p\\\"w\""), "{js}");
        assert!(!js.contains("readWrite") && !js.contains("dbAdmin"));
        let js = remove_sql(DbEngine::Mongodb, "shop", "shop", "shop_ro").unwrap();
        assert!(js.contains("dropUser(\"shop_ro\")") && js.contains("killAllSessionsByPattern"));
        let sql = remove_sql(DbEngine::Postgres, "smp", "smp", "smp_ro").unwrap();
        assert!(sql.contains("NOLOGIN PASSWORD NULL") && sql.contains("DROP OWNED BY \"smp_ro\""));
        assert!(!sql.contains("DROP ROLE"));
        assert!(
            remove_sql(DbEngine::Mariadb, "a", "a", "a_ro")
                .unwrap()
                .contains("DROP USER")
        );
        assert!(placeholder_sql("x").contains("NOLOGIN"));
        assert!(!VALKEY_READER_RIGHTS.contains("+@all"));
        assert!(VALKEY_READER_RIGHTS.contains("+@read -@write -@dangerous"));
    }
}

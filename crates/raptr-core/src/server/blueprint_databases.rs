//! A blueprint's databases on a linked server ([`crate::blueprint::databases`]): made,
//! linked and unlinked at the start of a sync (so the sync's templates can use them),
//! and plugins set up once the sync's files are in. Never deleted.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use serde::Serialize;

use super::Inner;
use super::blueprint::{read_state, write_state};
use crate::blueprint::Loaded;
use crate::blueprint::databases::{self as db, Step};
use crate::databases::plugins::{self, Ready};
use crate::databases::{DbEngine, Link, api, host};
use crate::storage::activity::{self, Kind};
use crate::{Error, Event, Result};

/// One line of a sync's preview about databases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DbChange {
    /// The database's label in the blueprint (`luckperms`).
    pub label: String,
    /// `make`, `link`, `keep`, `plugin` or `unlink`.
    pub kind: String,
    /// In words: "Make the luckperms database (MariaDB), shared by the blueprint's servers".
    pub text: String,
}

/// One sync's database work at a time per data folder, so two servers of a network
/// syncing together make their shared database once.
static LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

fn lock(inner: &Inner) -> Arc<tokio::sync::Mutex<()>> {
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(inner.paths.root().to_path_buf())
        .or_default()
        .clone()
}

/// The steps for a linked server now.
pub(super) fn plan(inner: &Inner, id: &str, loaded: &Loaded) -> Result<db::Plan> {
    let link = inner.link(id)?;
    let mine = read_state(&inner.paths, id)?.databases;
    let peers: Vec<(String, BTreeMap<String, String>)> = inner
        .network(id)
        .into_iter()
        .filter(|(peer, _)| peer != id)
        .map(|(peer, _)| {
            let mapping = read_state(&inner.paths, &peer)?.databases;
            Ok((peer, mapping))
        })
        .collect::<Result<_>>()?;
    Ok(db::plan(
        &loaded.blueprint,
        &db::Server {
            id,
            name: &link.server,
            mapping: &mine,
            peers: &peers,
        },
        &inner.dbs.snapshot(),
    ))
}

/// The steps in words, for the preview, and notes about plugins a sync won't set up
/// by itself.
pub(super) fn words(inner: &Inner, id: &str, plan: &db::Plan) -> (Vec<DbChange>, Vec<String>) {
    let state = inner.dbs.snapshot();
    let name_of = |database: &str| {
        state
            .database(database)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| database.to_string())
    };
    let folder = inner.paths.server(id);
    let mut notes = plan.notes.clone();
    let changes = plan
        .steps
        .iter()
        .map(|step| {
            let (kind, text) = match step {
                Step::Make {
                    label,
                    engine,
                    name,
                } => (
                    "make",
                    format!(
                        "Make the {label} database ({}, called {name}), shared by the blueprint's servers",
                        engine.name()
                    ),
                ),
                Step::Link { label, database } => (
                    "link",
                    format!(
                        "Link the blueprint's {label} database ({})",
                        name_of(database)
                    ),
                ),
                Step::Keep { label, database } => (
                    "keep",
                    format!(
                        "Use {} (already linked as {label}) as the blueprint's {label} database",
                        name_of(database)
                    ),
                ),
                Step::Plugin { label, plugin } => {
                    let name = plugins::name_of(plugin);
                    if plugins::ready(&folder, plugin) == Ready::HasData {
                        notes.push(format!(
                            "{name} has data in its own files, so a sync won't switch it to the {label} database. Use \"Use for {name}\" on the Databases tab to move its data across."
                        ));
                    }
                    ("plugin", format!("Set {name} up to use the {label} database"))
                }
                Step::Unlink { label, database } => (
                    "unlink",
                    format!(
                        "Unlink the {label} database ({}): it left the blueprint, and it stays in Databases",
                        name_of(database)
                    ),
                ),
            };
            DbChange {
                label: step.label().to_string(),
                kind: kind.into(),
                text,
            }
        })
        .collect();
    (changes, notes)
}

/// Makes the database for a blueprint in a host of its engine (the first one, made
/// when there's none; for Valkey a host of its own). Returns its id.
pub(super) async fn make(inner: Arc<Inner>, engine: DbEngine, name: String) -> Result<String> {
    Ok(
        api::create_database(&inner, None, Some(engine), &name, None)
            .await?
            .id,
    )
}

/// Does the steps that come before the sync's files: databases made, linked, kept and
/// unlinked, each remembered in the server's state as it's done. Returns the plugins to
/// set up once the files are in. `make` makes a database (see [`make`]).
pub(super) async fn prepare<F, Fut>(
    inner: &Arc<Inner>,
    id: &str,
    loaded: &Loaded,
    make: F,
) -> Result<Vec<Step>>
where
    F: Fn(Arc<Inner>, DbEngine, String) -> Fut,
    Fut: Future<Output = Result<String>>,
{
    let lock = lock(inner);
    let _one = lock.lock().await;
    // Worked out again under the lock: a peer may have just made it.
    let plan = plan(inner, id, loaded)?;
    let wanted: Vec<String> = loaded
        .blueprint
        .servers
        .get(&inner.link(id)?.server)
        .map(|s| s.databases.clone())
        .unwrap_or_default();
    let remember = |label: &str, database: Option<&str>| -> Result<()> {
        let mut state = read_state(&inner.paths, id)?;
        match database {
            Some(d) => state.databases.insert(label.to_string(), d.to_string()),
            None => state.databases.remove(label),
        };
        write_state(&inner.paths, id, &state)
    };
    let mut later = Vec::new();
    let mut changed = false;
    for step in plan.steps {
        match &step {
            Step::Make {
                label,
                engine,
                name,
            } => {
                inner.say(
                    id,
                    format!("Making the {label} database ({})…", engine.name()),
                );
                let database = make(inner.clone(), *engine, name.clone())
                    .await
                    .map_err(|e| {
                        Error::InvalidState(format!("The {label} database wasn't made: {e}"))
                    })?;
                // Remembered first: if linking fails, the next sync uses it, not another.
                remember(label, Some(&database))?;
                changed = true;
                link(inner, &database, id, label)?;
            }
            Step::Link { label, database } => {
                link(inner, database, id, label)?;
                remember(label, Some(database))?;
                changed = true;
            }
            Step::Keep { label, database } => remember(label, Some(database))?,
            Step::Unlink { label, database } => {
                unlink(inner, database, id)?;
                remember(label, None)?;
                changed = true;
            }
            Step::Plugin { .. } => later.push(step),
        }
    }
    // Labels the server no longer lists, already unlinked by hand.
    let mut state = read_state(&inner.paths, id)?;
    let before = state.databases.len();
    state.databases.retain(|label, _| wanted.contains(label));
    if state.databases.len() != before {
        write_state(&inner.paths, id, &state)?;
    }
    if changed {
        inner.emit(Event::DatabasesChanged);
    }
    Ok(later)
}

/// Sets plugins up to use their databases, once the sync's files are in: only when it's
/// a matter of writing their settings. Anything else is said in the console.
pub(super) fn connect_plugins(inner: &Arc<Inner>, id: &str, steps: &[Step]) {
    let mapping = match read_state(&inner.paths, id) {
        Ok(state) => state.databases,
        Err(e) => {
            inner.say(
                id,
                format!("Its plugins weren't set up for their databases: {e}"),
            );
            return;
        }
    };
    let folder = inner.paths.server(id);
    for step in steps {
        let Step::Plugin { label, plugin } = step else {
            continue;
        };
        let Some(database) = mapping.get(label) else {
            continue;
        };
        let name = plugins::name_of(plugin);
        let line = match plugins::ready(&folder, plugin) {
            Ready::Write => match plugins::connect(inner, id, database, plugin) {
                Ok(()) => format!("Raptr set {name} to use the {label} database."),
                Err(e) => format!("{name} wasn't set up to use the {label} database: {e}"),
            },
            Ready::NotInstalled => {
                format!("{name} isn't installed, so it wasn't set up to use the {label} database.")
            }
            Ready::CantWrite => format!(
                "Raptr can't write {name}'s settings on this platform yet: put the {label} database's details in them yourself."
            ),
            Ready::NoSettings => format!(
                "{name} makes its settings on its first start: start the server once, then sync again or use \"Use for {name}\" on the Databases tab."
            ),
            Ready::HasData => format!(
                "{name} has data in its own files: use \"Use for {name}\" on the Databases tab to move it to the {label} database."
            ),
        };
        inner.say(id, line);
    }
}

/// One of the blueprint's databases a linked server uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlueprintDatabase {
    pub label: String,
    pub database: String,
    pub name: String,
    pub engine: DbEngine,
    pub plugins: Vec<String>,
    /// The other servers here linked to it (their names).
    pub shared_with: Vec<String>,
}

impl crate::Core {
    /// The blueprint's databases a linked server uses (as of its last sync).
    pub fn blueprint_databases(&self, id: &str) -> Vec<BlueprintDatabase> {
        let inner = &self.inner;
        let state = inner.dbs.snapshot();
        read_state(&inner.paths, id)
            .unwrap_or_else(|e| {
                tracing::warn!("{id}: {e}");
                Default::default()
            })
            .databases
            .into_iter()
            .filter_map(|(label, database)| {
                let d = state.database(&database)?;
                let engine = state.host(&d.host)?.engine;
                let links = state.servers_of(&database);
                Some(BlueprintDatabase {
                    plugins: links
                        .iter()
                        .find(|l| l.server == id)
                        .map(|l| l.plugins.clone())
                        .unwrap_or_default(),
                    shared_with: links
                        .iter()
                        .filter(|l| l.server != id)
                        .map(|l| {
                            inner
                                .config(&l.server)
                                .map(|c| c.name)
                                .unwrap_or_else(|_| l.server.clone())
                        })
                        .collect(),
                    name: d.name.clone(),
                    label,
                    database,
                    engine,
                })
            })
            .collect()
    }
}

/// A host's port or a password changed: blueprint files filled in with them are made
/// again at each linked server's next start (as after a new secret).
pub(crate) fn refill(inner: &Arc<Inner>, host: &str) {
    let state = inner.dbs.snapshot();
    let servers: Vec<String> = state
        .links
        .iter()
        .filter(|l| state.database(&l.database).is_some_and(|d| d.host == host))
        .map(|l| l.server.clone())
        .collect();
    for server in servers {
        let _ = inner.modify_config(&server, |c| {
            if let Some(link) = &mut c.blueprint
                && link.synced.is_some()
            {
                link.sync_at_next_start = true;
            }
            Ok(())
        });
    }
}

/// Links a database to the server under `label`, as "Link an existing one" does.
fn link(inner: &Arc<Inner>, database: &str, server: &str, label: &str) -> Result<()> {
    let name = inner
        .dbs
        .snapshot()
        .database(database)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| database.to_string());
    inner.dbs.modify(&inner.paths, |s| {
        api::check_link(s, database, server, label)?;
        s.links.push(Link {
            database: database.to_string(),
            server: server.to_string(),
            label: label.to_string(),
            plugins: Vec::new(),
        });
        Ok(())
    })?;
    inner.log(
        server,
        activity::Event::new(
            Kind::Settings,
            format!("Database {name} linked as {label}, from its blueprint"),
        )
        .event("database_link")
        .subject(name.as_str()),
    );
    inner.say(
        server,
        format!("Linked the {label} database ({name}) from the blueprint."),
    );
    Ok(())
}

/// Unlinks a database from the server. The database stays.
fn unlink(inner: &Arc<Inner>, database: &str, server: &str) -> Result<()> {
    let Some(found) = inner.dbs.snapshot().database(database).cloned() else {
        return Ok(());
    };
    inner.dbs.modify(&inner.paths, |s| {
        s.links
            .retain(|l| !(l.database == database && l.server == server));
        Ok(())
    })?;
    host::leave(inner, &found.host, server);
    inner.log(
        server,
        activity::Event::new(
            Kind::Settings,
            format!(
                "Database {} unlinked: it left the blueprint (it stays)",
                found.name
            ),
        )
        .event("database_unlink")
        .subject(found.name.as_str()),
    );
    inner.say(
        server,
        format!(
            "Unlinked the database {}: it left the blueprint. It stays in Databases.",
            found.name
        ),
    );
    Ok(())
}

#[cfg(test)]
mod tests;

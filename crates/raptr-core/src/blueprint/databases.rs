//! A blueprint's databases on one of its servers: what a sync makes, links, sets up
//! and unlinks, worked out from the blueprint, the databases its network already uses
//! and Raptr's databases. Nothing here changes anything (`server::blueprint_databases`
//! does).
//!
//! A database is made once per blueprint and shared by every server that lists it
//! (a network's LuckPerms). Which one that is, is remembered in each server's
//! [`super::apply::State`]; a server that already uses a database by the same label
//! (linked by hand, or before the blueprint had it) keeps it. A database that leaves
//! the blueprint is unlinked, never deleted (decision 0010, principle 5).

use std::collections::BTreeMap;

use super::format::Blueprint;
use crate::databases::DbEngine;
use crate::databases::store::DbState;

/// One thing a sync does about databases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Make the blueprint's database (`name` in a host of `engine`) and link it.
    Make {
        label: String,
        engine: DbEngine,
        name: String,
    },
    /// Link the blueprint's database, made for another of its servers.
    Link { label: String, database: String },
    /// The server already uses this database as `label`: it becomes the blueprint's.
    Keep { label: String, database: String },
    /// Set a plugin up to use the database ("Use for LuckPerms").
    Plugin { label: String, plugin: String },
    /// It left the blueprint (or this server's list): unlinked, never deleted.
    Unlink { label: String, database: String },
}

impl Step {
    pub fn label(&self) -> &str {
        match self {
            Step::Make { label, .. }
            | Step::Link { label, .. }
            | Step::Keep { label, .. }
            | Step::Plugin { label, .. }
            | Step::Unlink { label, .. } => label,
        }
    }

    /// Whether it changes anything (keeping a database only notes it).
    pub fn changes(&self) -> bool {
        !matches!(self, Step::Keep { .. })
    }
}

/// What a sync would do, and anything it won't do by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub notes: Vec<String>,
}

/// Where a server is: its id here, its name in the blueprint, the databases it has
/// from the blueprint (label → database id), and its network's servers here
/// (`(id, mapping)`, itself left out).
pub struct Server<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub mapping: &'a BTreeMap<String, String>,
    pub peers: &'a [(String, BTreeMap<String, String>)],
}

/// Works out the steps for one server.
pub fn plan(blueprint: &Blueprint, server: &Server<'_>, dbs: &DbState) -> Plan {
    let mut out = Plan::default();
    let wanted: &[String] = blueprint
        .servers
        .get(server.name)
        .map(|s| s.databases.as_slice())
        .unwrap_or_default();
    let mine = dbs.links_of(server.id);

    for label in wanted {
        let Some(def) = blueprint.databases.get(label) else {
            continue;
        };
        let Some(engine) = def.engine() else {
            continue;
        };
        let exists = |id: &String| dbs.database(id).is_some();
        // The blueprint's database: this server's, a peer's, or one it (or a peer)
        // already uses by that label.
        let found = server
            .mapping
            .get(label)
            .filter(|id| exists(id))
            .or_else(|| {
                server
                    .peers
                    .iter()
                    .find_map(|(_, m)| m.get(label).filter(|id| exists(id)))
            })
            .cloned()
            .or_else(|| {
                std::iter::once(server.id)
                    .chain(server.peers.iter().map(|(p, _)| p.as_str()))
                    .find_map(|s| {
                        dbs.links_of(s)
                            .into_iter()
                            .find(|l| l.label == *label && exists(&l.database))
                            .map(|l| l.database.clone())
                    })
            });
        let Some(database) = found else {
            out.steps.push(Step::Make {
                label: label.clone(),
                engine,
                name: new_name(blueprint, server.name, label, dbs),
            });
            for plugin in &def.plugins {
                out.steps.push(Step::Plugin {
                    label: label.clone(),
                    plugin: plugin.clone(),
                });
            }
            continue;
        };
        let its_engine = dbs
            .database(&database)
            .and_then(|d| dbs.host(&d.host))
            .map(|h| h.engine);
        if its_engine != Some(engine) {
            out.notes.push(format!(
                "The {label} database here isn't {}, as the blueprint says, so Raptr leaves it as it is.",
                engine.name()
            ));
            continue;
        }
        let link = mine.iter().find(|l| l.database == database);
        match link {
            Some(l) if l.label != *label => {
                out.notes.push(format!(
                    "This server uses the blueprint's {label} database as {}; rename it to {label} (unlink and link it again) for the blueprint's templates.",
                    l.label
                ));
                continue;
            }
            Some(_) => {
                if server.mapping.get(label) != Some(&database) {
                    out.steps.push(Step::Keep {
                        label: label.clone(),
                        database: database.clone(),
                    });
                }
            }
            None => {
                if mine.iter().any(|l| l.label == *label) {
                    out.notes.push(format!(
                        "This server already has another database called {label}, so the blueprint's isn't linked. Unlink that one first."
                    ));
                    continue;
                }
                out.steps.push(Step::Link {
                    label: label.clone(),
                    database: database.clone(),
                });
            }
        }
        for plugin in &def.plugins {
            if !link.is_some_and(|l| l.plugins.contains(plugin)) {
                out.steps.push(Step::Plugin {
                    label: label.clone(),
                    plugin: plugin.clone(),
                });
            }
        }
    }

    // What this server had from the blueprint and doesn't any more.
    for (label, database) in server.mapping {
        if wanted.contains(label) {
            continue;
        }
        if mine.iter().any(|l| l.database == *database) {
            out.steps.push(Step::Unlink {
                label: label.clone(),
                database: database.clone(),
            });
        }
    }
    out
}

/// A name for a new database: the blueprint's name and the label
/// (`anchoredsmp_luckperms`), letters, digits and `_`, at most 32, not taken.
pub fn new_name(blueprint: &Blueprint, server: &str, label: &str, dbs: &DbState) -> String {
    let owner = blueprint.name.as_deref().unwrap_or(server);
    let mut base: String = owner
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    while base.contains("__") {
        base = base.replace("__", "_");
    }
    let base = base.trim_matches('_');
    let mut name = if base.is_empty() {
        label.to_string()
    } else {
        format!("{base}_{label}")
    };
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        name.insert_str(0, "db_");
    }
    let cut = |s: &str, max: usize| s.chars().take(max).collect::<String>();
    let name = cut(&name, 32).trim_end_matches('_').to_string();
    let taken = |n: &str| dbs.databases.iter().any(|d| d.name == n);
    if !taken(&name) {
        return name;
    }
    (2..)
        .map(|n| {
            let suffix = format!("_{n}");
            format!(
                "{}{suffix}",
                cut(&name, 32 - suffix.len()).trim_end_matches('_')
            )
        })
        .find(|n| !taken(n))
        .expect("some number is free")
}

/// The engine of the blueprint's database `{{db.<label>.…}}` names (MariaDB when it
/// doesn't say).
pub fn engine_of(blueprint: &Blueprint, name: &str) -> DbEngine {
    name.strip_prefix("db.")
        .and_then(|rest| rest.split('.').next())
        .and_then(|label| blueprint.databases.get(label))
        .and_then(|d| d.engine())
        .unwrap_or(DbEngine::Mariadb)
}

/// Outside Raptr (`raptr blueprint apply`), `{{db.luckperms.password}}` comes from the
/// variable a linked server would get: `LUCKPERMS_DB_PASSWORD` (Valkey's:
/// `CACHE_REDIS_PASSWORD`).
pub fn env_name(name: &str, engine: DbEngine) -> Option<String> {
    let rest = name.strip_prefix("db.")?;
    let (label, key) = rest.split_once('.')?;
    let suffix = crate::databases::servers::variable_for(engine, key)?;
    Some(format!("{}_{suffix}", label.to_uppercase()))
}

/// Stand-in values for `{{db.<label>.…}}` where no database is made (`raptr blueprint
/// test`): the label as its name and user, `test` as its password, the engine's port.
pub fn placeholder(name: &str, engine: DbEngine) -> Option<String> {
    let (label, key) = name.strip_prefix("db.")?.split_once('.')?;
    crate::databases::servers::variable_for(engine, key)?;
    let port = crate::databases::engines::spec(engine).port;
    let stand_in = crate::databases::Connection {
        host: "127.0.0.1".into(),
        port,
        database: label.into(),
        user: label.into(),
        password: "test".into(),
    };
    Some(match key {
        "host" => stand_in.host,
        "port" => port.to_string(),
        "name" | "user" => label.into(),
        "password" => stand_in.password,
        "url" => stand_in.url(engine),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::databases::{Database, DbHost, Link};

    fn blueprint(text: &str) -> Blueprint {
        Blueprint::parse(text).unwrap()
    }

    const NETWORK: &str = r#"
format = 1
name = "Anchored SMP"
[databases.luckperms]
plugins = ["luckperms"]
[servers.survival]
egg = "minecraft/paper"
databases = ["luckperms"]
[servers.lobby]
egg = "minecraft/paper"
databases = ["luckperms"]
"#;

    fn host() -> DbHost {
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
            created: String::new(),
        }
    }

    fn db(name: &str) -> Database {
        Database {
            id: format!("mariadb/{name}"),
            host: "mariadb".into(),
            name: name.into(),
            user: name.into(),
            created: String::new(),
        }
    }

    fn link(database: &str, server: &str, label: &str, plugins: &[&str]) -> Link {
        Link {
            database: database.into(),
            server: server.into(),
            label: label.into(),
            plugins: plugins.iter().map(|p| p.to_string()).collect(),
        }
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn the_first_server_makes_it() {
        let b = blueprint(NETWORK);
        let plan = plan(
            &b,
            &Server {
                id: "s1",
                name: "survival",
                mapping: &BTreeMap::new(),
                peers: &[],
            },
            &DbState::default(),
        );
        assert_eq!(
            plan.steps,
            [
                Step::Make {
                    label: "luckperms".into(),
                    engine: DbEngine::Mariadb,
                    name: "anchored_smp_luckperms".into()
                },
                Step::Plugin {
                    label: "luckperms".into(),
                    plugin: "luckperms".into()
                }
            ]
        );
    }

    #[test]
    fn the_next_server_links_the_same_one() {
        let b = blueprint(NETWORK);
        let mut dbs = DbState::default();
        dbs.hosts.push(host());
        dbs.databases.push(db("anchored_smp_luckperms"));
        dbs.links.push(link(
            "mariadb/anchored_smp_luckperms",
            "s1",
            "luckperms",
            &["luckperms"],
        ));
        let peers = [(
            "s1".to_string(),
            map(&[("luckperms", "mariadb/anchored_smp_luckperms")]),
        )];
        let plan = plan(
            &b,
            &Server {
                id: "s2",
                name: "lobby",
                mapping: &BTreeMap::new(),
                peers: &peers,
            },
            &dbs,
        );
        assert_eq!(
            plan.steps[0],
            Step::Link {
                label: "luckperms".into(),
                database: "mariadb/anchored_smp_luckperms".into()
            }
        );
        assert_eq!(plan.steps.len(), 2);

        // Synced again: nothing to do.
        dbs.links.push(link(
            "mariadb/anchored_smp_luckperms",
            "s2",
            "luckperms",
            &["luckperms"],
        ));
        let mine = map(&[("luckperms", "mariadb/anchored_smp_luckperms")]);
        let again = super::plan(
            &b,
            &Server {
                id: "s2",
                name: "lobby",
                mapping: &mine,
                peers: &peers,
            },
            &dbs,
        );
        assert_eq!(again, Plan::default());
    }

    #[test]
    fn a_database_linked_by_hand_is_kept() {
        let b = blueprint(NETWORK);
        let mut dbs = DbState::default();
        dbs.hosts.push(host());
        dbs.databases.push(db("survival_luckperms"));
        dbs.links
            .push(link("mariadb/survival_luckperms", "s1", "luckperms", &[]));
        let plan = plan(
            &b,
            &Server {
                id: "s1",
                name: "survival",
                mapping: &BTreeMap::new(),
                peers: &[],
            },
            &dbs,
        );
        assert_eq!(
            plan.steps,
            [
                Step::Keep {
                    label: "luckperms".into(),
                    database: "mariadb/survival_luckperms".into()
                },
                Step::Plugin {
                    label: "luckperms".into(),
                    plugin: "luckperms".into()
                }
            ]
        );
        // A peer linked by hand: the next server gets that one too.
        let plan = super::plan(
            &b,
            &Server {
                id: "s2",
                name: "lobby",
                mapping: &BTreeMap::new(),
                peers: &[("s1".into(), BTreeMap::new())],
            },
            &dbs,
        );
        assert_eq!(
            plan.steps[0],
            Step::Link {
                label: "luckperms".into(),
                database: "mariadb/survival_luckperms".into()
            }
        );
    }

    #[test]
    fn leaving_the_blueprint_unlinks_and_conflicts_are_notes() {
        let b = blueprint(
            "format = 1\n[databases.luckperms]\n[servers.survival]\negg = \"minecraft/paper\"\n",
        );
        let mut dbs = DbState::default();
        dbs.hosts.push(host());
        dbs.databases.push(db("x_luckperms"));
        dbs.links
            .push(link("mariadb/x_luckperms", "s1", "luckperms", &[]));
        let mine = map(&[("luckperms", "mariadb/x_luckperms")]);
        let plan = plan(
            &b,
            &Server {
                id: "s1",
                name: "survival",
                mapping: &mine,
                peers: &[],
            },
            &dbs,
        );
        assert_eq!(
            plan.steps,
            [Step::Unlink {
                label: "luckperms".into(),
                database: "mariadb/x_luckperms".into()
            }]
        );

        // Another database by that label already: left alone, with a note.
        let b = blueprint(NETWORK);
        dbs.databases.push(db("other"));
        let peers = [("s2".to_string(), map(&[("luckperms", "mariadb/other")]))];
        let plan = super::plan(
            &b,
            &Server {
                id: "s1",
                name: "survival",
                mapping: &BTreeMap::new(),
                peers: &peers,
            },
            &dbs,
        );
        assert!(plan.steps.is_empty(), "{plan:?}");
        assert!(plan.notes[0].contains("another database called luckperms"));
    }

    #[test]
    fn outside_raptr_values_come_from_variables() {
        let m = DbEngine::Mariadb;
        assert_eq!(
            env_name("db.luckperms.password", m).as_deref(),
            Some("LUCKPERMS_DB_PASSWORD")
        );
        assert_eq!(env_name("db.lp.url", m).as_deref(), Some("LP_DATABASE_URL"));
        assert_eq!(env_name("DB_PASSWORD", m), None);
        assert_eq!(placeholder("db.lp.user", m).as_deref(), Some("lp"));
        assert_eq!(placeholder("SECRET", m), None);
        assert_eq!(
            placeholder("db.lp.url", m).as_deref(),
            Some("mysql://lp:test@127.0.0.1:3306/lp")
        );
        // PostgreSQL's and Valkey's.
        let pg = DbEngine::Postgres;
        assert_eq!(
            env_name("db.plan.url", pg).as_deref(),
            Some("PLAN_DATABASE_URL")
        );
        assert_eq!(placeholder("db.plan.port", pg).as_deref(), Some("5432"));
        assert!(
            placeholder("db.plan.url", pg)
                .unwrap()
                .starts_with("postgres://")
        );
        let vk = DbEngine::Valkey;
        assert_eq!(
            env_name("db.cache.password", vk).as_deref(),
            Some("CACHE_REDIS_PASSWORD")
        );
        assert_eq!(
            env_name("db.cache.url", vk).as_deref(),
            Some("CACHE_REDIS_URL")
        );
        assert_eq!(env_name("db.cache.name", vk), None);
        assert_eq!(
            placeholder("db.cache.url", vk).as_deref(),
            Some("redis://cache:test@127.0.0.1:6379")
        );
        let b = blueprint(
            "format = 1\n[databases.cache]\nengine = \"valkey\"\n[databases.lp]\n[servers.s]\negg = \"minecraft/paper\"\ndatabases = [\"cache\", \"lp\"]\n",
        );
        assert_eq!(engine_of(&b, "db.cache.url"), vk);
        assert_eq!(engine_of(&b, "db.lp.url"), m);
        assert_eq!(engine_of(&b, "db.other.url"), m);
    }

    #[test]
    fn names_are_plain_short_and_free() {
        let b = blueprint(NETWORK);
        let mut dbs = DbState::default();
        assert_eq!(
            new_name(&b, "survival", "luckperms", &dbs),
            "anchored_smp_luckperms"
        );
        dbs.databases.push(db("anchored_smp_luckperms"));
        assert_eq!(
            new_name(&b, "survival", "luckperms", &dbs),
            "anchored_smp_luckperms_2"
        );
        let unnamed = blueprint("format = 1\n[servers.survival]\negg = \"minecraft/paper\"\n");
        assert_eq!(new_name(&unnamed, "survival", "lp", &dbs), "survival_lp");
        let long = new_name(&b, "survival", &"x".repeat(30), &dbs);
        assert!(long.len() <= 32, "{long}");
        let digits = blueprint("format = 1\nname = \"2fort\"\n[servers.a]\negg = \"x\"\n");
        assert_eq!(new_name(&digits, "a", "lp", &dbs), "db_2fort_lp");
    }
}

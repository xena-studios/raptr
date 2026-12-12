//! What a linked server gets at each start: its hosts running (via `host`), environment
//! variables (`LUCKPERMS_DB_HOST`…, and the unprefixed `DB_HOST`… for its first
//! database unless its egg declares them), `{{db.<label>.<key>}}` in templates, and, in a
//! container, its hosts' networks.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{Connection, DbEngine, host};
use crate::model::BackendKind;
use crate::server::Inner;
use crate::{Core, Error, Result};

/// What a server's start adds for its databases.
#[derive(Debug, Default)]
pub(crate) struct Prepared {
    pub env: Vec<(String, String)>,
    /// `db.luckperms.host` → `127.0.0.1`, for [`crate::catalog::recipe::TemplateContext`].
    pub templates: BTreeMap<String, String>,
    /// The hosts' networks a container server joins.
    pub networks: Vec<String>,
}

/// One link, resolved: its label, its engine and how this server reaches it.
#[derive(Debug, Clone)]
pub(crate) struct Linked {
    pub label: String,
    pub engine: DbEngine,
    pub connection: Connection,
}

/// Gets the server's hosts running (saying what it waits for in `say`) and works out
/// what the server gets. An error says which database held it up.
pub(crate) async fn prepare(
    inner: &Arc<Inner>,
    server: &str,
    say: &(dyn Fn(String) + Send + Sync),
) -> Result<Prepared> {
    let state = inner.dbs.snapshot();
    let links = state.links_of(server);
    if links.is_empty() {
        return Ok(Prepared::default());
    }
    let config = inner.config(server)?;
    let recipe = inner.recipe(&config.recipe);

    // Which hosts, in link order, with the labels that need each.
    let mut hosts: Vec<(String, Vec<&str>)> = Vec::new();
    for link in &links {
        let database = state.database(&link.database).ok_or_else(|| {
            Error::InvalidState(format!(
                "The database linked as {} is gone. Unlink it in Databases.",
                link.label
            ))
        })?;
        match hosts.iter_mut().find(|(h, _)| *h == database.host) {
            Some((_, labels)) => labels.push(&link.label),
            None => hosts.push((database.host.clone(), vec![&link.label])),
        }
    }
    for (id, labels) in &hosts {
        let which = labels.join(" and ");
        let noun = if labels.len() > 1 {
            "databases"
        } else {
            "database"
        };
        say(format!("Waiting for the {which} {noun}…"));
        host::ensure_running(inner, id, say)
            .await
            .map_err(|e| Error::InvalidState(format!("The {which} {noun}: {e}")))?;
    }

    let mut linked = Vec::new();
    for link in &links {
        let database = state.database(&link.database).expect("checked above");
        let engine = state
            .host(&database.host)
            .map(|h| h.engine)
            .unwrap_or(DbEngine::Mariadb);
        let connection = connection_of(inner, &link.database, server)
            .map_err(|e| Error::InvalidState(format!("The {} database: {e}", link.label)))?;
        linked.push(Linked {
            label: link.label.clone(),
            engine,
            connection,
        });
    }

    let declared = |key: &str| {
        config.values.contains_key(key)
            || recipe
                .as_ref()
                .is_some_and(|r| r.variables.iter().any(|v| v.key == key))
    };
    // A network per host shared with this server alone.
    let mut networks = Vec::new();
    if config.backend == BackendKind::Docker {
        for (id, _) in &hosts {
            networks.push(host::join(inner, id, server).await?);
        }
    }
    Ok(Prepared {
        env: env_for(&linked, &declared),
        templates: templates_for(&linked),
        networks,
    })
}

/// How `server` reaches `database`: [`Core::database_connection`] from the engine's side.
fn connection_of(inner: &Inner, database: &str, server: &str) -> Result<Connection> {
    super::api::connection(inner, database, Some(server))
}

/// A linked server stopped: each of its hosts may stop a few minutes later.
pub(crate) fn release_all(inner: &Arc<Inner>, server: &str) {
    let state = inner.dbs.snapshot();
    let mut hosts: Vec<&str> = Vec::new();
    for link in state.links_of(server) {
        if let Some(database) = state.database(&link.database)
            && !hosts.contains(&database.host.as_str())
        {
            hosts.push(&database.host);
        }
    }
    for id in hosts {
        host::release(inner, id);
    }
}

/// A deleted server's links go; its databases stay. Says whether there were any.
pub(crate) fn forget_server(inner: &Arc<Inner>, server: &str) -> Result<bool> {
    let state = inner.dbs.snapshot();
    let hosts: Vec<String> = state
        .links_of(server)
        .iter()
        .filter_map(|l| state.database(&l.database).map(|d| d.host.clone()))
        .collect();
    if hosts.is_empty() && state.links_of(server).is_empty() {
        return Ok(false);
    }
    inner.dbs.modify(&inner.paths, |s| {
        s.links.retain(|l| l.server != server);
        Ok(())
    })?;
    for h in hosts {
        host::leave(inner, &h, server);
    }
    Ok(true)
}

/// The variable suffixes an engine's databases get, each with what it holds.
fn variables(engine: DbEngine) -> [(&'static str, Value); 6] {
    match engine {
        DbEngine::Mariadb => [
            ("DB_HOST", Value::Host),
            ("DB_PORT", Value::Port),
            ("DB_NAME", Value::Name),
            ("DB_USER", Value::User),
            ("DB_PASSWORD", Value::Password),
            ("DATABASE_URL", Value::Url),
        ],
    }
}

#[derive(Debug, Clone, Copy)]
enum Value {
    Host,
    Port,
    Name,
    User,
    Password,
    Url,
}

impl Value {
    /// Its name in templates: `{{db.<label>.host}}`.
    fn key(self) -> &'static str {
        match self {
            Value::Host => "host",
            Value::Port => "port",
            Value::Name => "name",
            Value::User => "user",
            Value::Password => "password",
            Value::Url => "url",
        }
    }

    fn of(self, linked: &Linked) -> String {
        let c = &linked.connection;
        match self {
            Value::Host => c.host.clone(),
            Value::Port => c.port.to_string(),
            Value::Name => c.database.clone(),
            Value::User => c.user.clone(),
            Value::Password => c.password.clone(),
            Value::Url => c.url(linked.engine),
        }
    }
}

/// The variables for each link (`LUCKPERMS_DB_HOST`…), and for the first one also the
/// unprefixed `DB_HOST`…, leaving out any the server's egg declares (`declared`).
/// Callers never let these replace a variable the server already has.
pub(crate) fn env_for(linked: &[Linked], declared: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
    let mut env = Vec::new();
    for (i, link) in linked.iter().enumerate() {
        let prefix = link.label.to_uppercase();
        for (suffix, value) in variables(link.engine) {
            env.push((format!("{prefix}_{suffix}"), value.of(link)));
        }
        if i == 0 {
            for (name, value) in variables(link.engine) {
                if !declared(name) {
                    env.push((name.to_string(), value.of(link)));
                }
            }
        }
    }
    env
}

/// `db.<label>.<key>` for each link, for templates.
pub(crate) fn templates_for(linked: &[Linked]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for link in linked {
        for (_, value) in variables(link.engine) {
            out.insert(format!("db.{}.{}", link.label, value.key()), value.of(link));
        }
    }
    out
}

/// Adds `extra` to `env`, never replacing a variable already there.
pub(crate) fn merge_env(env: &mut Vec<(String, String)>, extra: Vec<(String, String)>) {
    for (key, value) in extra {
        if !env.iter().any(|(k, _)| *k == key) {
            env.push((key, value));
        }
    }
}

/// The environment variable names a server gets for one of its databases.
pub fn variable_names(core: &Core, server: &str, database: &str) -> Vec<String> {
    let inner = &core.inner;
    let state = inner.dbs.snapshot();
    let links = state.links_of(server);
    let Some(i) = links.iter().position(|l| l.database == database) else {
        return Vec::new();
    };
    let engine = state
        .database(database)
        .and_then(|d| state.host(&d.host))
        .map(|h| h.engine)
        .unwrap_or(DbEngine::Mariadb);
    let config = inner.config(server).ok();
    let recipe = config.as_ref().and_then(|c| inner.recipe(&c.recipe));
    let declared = |key: &str| {
        config.as_ref().is_some_and(|c| c.values.contains_key(key))
            || recipe
                .as_ref()
                .is_some_and(|r| r.variables.iter().any(|v| v.key == key))
    };
    let prefix = links[i].label.to_uppercase();
    let mut names: Vec<String> = variables(engine)
        .iter()
        .map(|(suffix, _)| format!("{prefix}_{suffix}"))
        .collect();
    if i == 0 {
        names.extend(
            variables(engine)
                .iter()
                .map(|(name, _)| *name)
                .filter(|name| !declared(name))
                .map(str::to_string),
        );
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(label: &str, port: u16) -> Linked {
        Linked {
            label: label.into(),
            engine: DbEngine::Mariadb,
            connection: Connection {
                host: "127.0.0.1".into(),
                port,
                database: format!("survival_{label}"),
                user: format!("survival_{label}"),
                password: "pw".into(),
            },
        }
    }

    fn get<'a>(env: &'a [(String, String)], key: &str) -> Option<&'a str> {
        env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    #[test]
    fn each_link_gets_prefixed_variables_and_the_first_unprefixed_ones() {
        let env = env_for(
            &[linked("luckperms", 13306), linked("coreprotect", 13307)],
            &|_| false,
        );
        assert_eq!(get(&env, "LUCKPERMS_DB_HOST"), Some("127.0.0.1"));
        assert_eq!(get(&env, "LUCKPERMS_DB_PORT"), Some("13306"));
        assert_eq!(get(&env, "LUCKPERMS_DB_NAME"), Some("survival_luckperms"));
        assert_eq!(get(&env, "LUCKPERMS_DB_USER"), Some("survival_luckperms"));
        assert_eq!(get(&env, "LUCKPERMS_DB_PASSWORD"), Some("pw"));
        assert_eq!(
            get(&env, "LUCKPERMS_DATABASE_URL"),
            Some("mysql://survival_luckperms:pw@127.0.0.1:13306/survival_luckperms")
        );
        assert_eq!(get(&env, "COREPROTECT_DB_PORT"), Some("13307"));
        // The unprefixed ones are the first link's.
        assert_eq!(get(&env, "DB_PORT"), Some("13306"));
        assert_eq!(get(&env, "DB_NAME"), Some("survival_luckperms"));
        assert_eq!(env.iter().filter(|(k, _)| k == "DB_HOST").count(), 1);
        assert_eq!(env.len(), 18);
    }

    #[test]
    fn variables_the_egg_declares_win() {
        let env = env_for(&[linked("luckperms", 13306)], &|k| {
            k == "DB_HOST" || k == "DATABASE_URL"
        });
        assert_eq!(get(&env, "DB_HOST"), None);
        assert_eq!(get(&env, "DATABASE_URL"), None);
        assert_eq!(get(&env, "DB_PORT"), Some("13306"));
        assert_eq!(get(&env, "LUCKPERMS_DB_HOST"), Some("127.0.0.1"));
    }

    #[test]
    fn merging_never_replaces_what_the_server_has() {
        let mut env = vec![
            ("DB_HOST".to_string(), "mine".to_string()),
            ("MEMORY".to_string(), "2048".to_string()),
        ];
        merge_env(&mut env, env_for(&[linked("luckperms", 13306)], &|_| false));
        assert_eq!(get(&env, "DB_HOST"), Some("mine"));
        assert_eq!(get(&env, "DB_PORT"), Some("13306"));
        assert_eq!(env.iter().filter(|(k, _)| k == "DB_HOST").count(), 1);
    }

    #[test]
    fn templates_name_each_value_by_label() {
        let t = templates_for(&[linked("luckperms", 13306)]);
        assert_eq!(t["db.luckperms.host"], "127.0.0.1");
        assert_eq!(t["db.luckperms.port"], "13306");
        assert_eq!(t["db.luckperms.name"], "survival_luckperms");
        assert_eq!(t["db.luckperms.user"], "survival_luckperms");
        assert_eq!(t["db.luckperms.password"], "pw");
        assert!(t["db.luckperms.url"].starts_with("mysql://"));
        assert_eq!(t.len(), 6);
    }
}

/// An egg's start command is shown in its console, so it may not hold a database's
/// password (`{{db.<label>.password}}`, or `.url`, which has it).
pub(crate) fn refuse_secrets_in_startup(startup: &str) -> Result<()> {
    let mut rest = startup;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let key = after[..end].trim();
        if key.starts_with("db.") && (key.ends_with(".password") || key.ends_with(".url")) {
            let label = key
                .trim_start_matches("db.")
                .split('.')
                .next()
                .unwrap_or_default();
            return Err(crate::Error::InvalidState(format!(
                "The start command uses {{{{{key}}}}}, which would show the password in the \
                 console. Use the {}_DB_PASSWORD variable there instead.",
                label.to_uppercase()
            )));
        }
        rest = &after[end + 2..];
    }
    Ok(())
}

#[cfg(test)]
mod startup_tests {
    #[test]
    fn startup_lines_never_hold_a_password() {
        use super::refuse_secrets_in_startup as check;
        assert!(check("java -jar x.jar --db {{db.luckperms.host}}:{{db.luckperms.port}}").is_ok());
        let e = check("./run --pass {{db.luckperms.password}}")
            .unwrap_err()
            .to_string();
        assert!(e.contains("LUCKPERMS_DB_PASSWORD"), "{e}");
        assert!(check("./run {{ db.data.url }}").is_err());
        assert!(check("./run {{PASSWORD}}").is_ok());
    }
}

//! "Use for LuckPerms": plugins whose database settings Raptr can write (the list is
//! `plugins-db.yaml`), whether one already has data in its own files, moving that data
//! across where the plugin has its own way (LuckPerms: `/lp export`, switch,
//! `/lp import`; Plan: `/plan db move`), and keeping the settings in step when the
//! password or port changes.
//!
//! The settings file is edited line by line ([`set_yaml`]), so its comments and every
//! other setting stay as they were. The password is written there (the plugin needs it)
//! and nowhere else: never in console lines, errors or logs.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer};
use tokio::sync::broadcast;

use super::{Connection, DbEngine};
use crate::protocol as p;
use crate::server::Inner;
use crate::{Core, Error, Event, Result, ServerState};

// ---- The list ----

/// A plugin from `plugins-db.yaml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plugin {
    pub id: String,
    pub name: String,
    installs: Vec<Install>,
    /// The engines it works with (`mariadb`, `mysql`, `postgres`), each with the keys
    /// that differ for it (`storage-method: MySQL`), written before `set`'s.
    engines: serde_norway::Mapping,
    /// Key (`name`, `section.name`, deeper) → value, in the file's order: the same for
    /// every engine, unless the engine's own keys say otherwise.
    set: serde_norway::Mapping,
    #[serde(default)]
    also: Option<Also>,
    local: Local,
    #[serde(default)]
    r#move: Option<Move>,
    /// Where the plugin explains moving its data itself.
    #[serde(default)]
    notes: Option<String>,
}

/// One way the plugin can be installed (a platform).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Install {
    folder: String,
    jar: String,
    /// The settings file: the first of these that's there.
    #[serde(deserialize_with = "one_or_more")]
    file: Vec<String>,
    format: Format,
    command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Yaml,
    Hocon,
}

/// Keys under `section` that live in another file, when it's there.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Also {
    file: String,
    section: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Local {
    keys: Vec<String>,
    default: String,
    values: Vec<String>,
    files: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    /// Write the database's details (not the `local` keys) and restart first.
    #[serde(default)]
    connect_first: bool,
    /// What `export` writes, in the settings file's folder.
    #[serde(default)]
    file: Option<String>,
    #[serde(default, deserialize_with = "one_or_more")]
    export: Vec<String>,
    #[serde(default)]
    exported: Vec<String>,
    #[serde(default, deserialize_with = "one_or_more")]
    import: Vec<String>,
    #[serde(default)]
    imported: Vec<String>,
    /// The plugin's own lines that mean the move failed: only lines that also hold
    /// `tag` count, so another plugin's "does not exist" can't end it.
    #[serde(default)]
    failed: Vec<String>,
    /// What marks the plugin's own lines (`[LP]`).
    #[serde(default)]
    tag: Option<String>,
    /// The server's own answers that mean the command wasn't taken ("Unknown
    /// command"), whatever their tag.
    #[serde(default)]
    refused: Vec<String>,
}

impl Move {
    /// Whether `line` says the move failed.
    fn failed(&self, line: &str) -> bool {
        let own = self.tag.as_deref().is_none_or(|t| line.contains(t));
        (own && self.failed.iter().any(|f| line.contains(f.as_str())))
            || self.refused.iter().any(|r| line.contains(r.as_str()))
    }
}

/// A string or a list of them.
fn one_or_more<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMore {
        One(String),
        More(Vec<String>),
    }
    Ok(match OneOrMore::deserialize(d)? {
        OneOrMore::One(one) => vec![one],
        OneOrMore::More(more) => more,
    })
}

/// A value to write: text from a template, or as it is (a number, true/false).
#[derive(Debug, Clone, Copy)]
enum Value<'a> {
    Text(&'a str),
    Port,
    Bare(&'a str),
}

impl Plugin {
    fn find(id: &str) -> Option<&'static Plugin> {
        catalog().iter().find(|p| p.id == id)
    }

    /// What Raptr writes for a database of `engine`: the engine's own keys, then the
    /// `set` pairs it doesn't override, in the file's order. Nothing for an engine the
    /// plugin doesn't work with.
    fn set(&self, engine: DbEngine) -> Vec<(&str, Value<'_>)> {
        let own = self
            .engines
            .iter()
            .find(|(k, _)| k.as_str().and_then(DbEngine::from_id) == Some(engine))
            .and_then(|(_, v)| v.as_mapping());
        let Some(own) = own else {
            return Vec::new();
        };
        let mut all = pairs(own);
        for (key, value) in pairs(&self.set) {
            if !all.iter().any(|(k, _)| *k == key) {
                all.push((key, value));
            }
        }
        all
    }

    /// The engines it works with, in the list's order.
    pub(crate) fn engines(&self) -> Vec<DbEngine> {
        self.engines
            .keys()
            .filter_map(|k| k.as_str().and_then(DbEngine::from_id))
            .collect()
    }

    /// Whether `key` is one of the keys that say where it keeps its data.
    fn picks_storage(&self, key: &str) -> bool {
        self.local.keys.iter().any(|k| k == key)
    }
}

fn catalog() -> &'static [Plugin] {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Catalog {
        plugins: Vec<Plugin>,
    }
    static CATALOG: LazyLock<Vec<Plugin>> = LazyLock::new(|| {
        serde_norway::from_str::<Catalog>(include_str!("plugins-db.yaml"))
            .expect("plugins-db.yaml is valid")
            .plugins
    });
    &CATALOG
}

/// A mapping's `key: value` pairs Raptr writes, in its order.
fn pairs(m: &serde_norway::Mapping) -> Vec<(&str, Value<'_>)> {
    m.iter()
        .filter_map(|(k, v)| {
            let value = match v {
                serde_norway::Value::String(s) if s == "{port}" => Value::Port,
                serde_norway::Value::String(s) => Value::Text(s),
                serde_norway::Value::Bool(true) => Value::Bare("true"),
                serde_norway::Value::Bool(false) => Value::Bare("false"),
                _ => return None,
            };
            Some((k.as_str()?, value))
        })
        .collect()
}

// ---- Finding it on a server ----

/// Whether a jar's file name has `word` in it, not as part of a longer word: "cmi" is
/// in "CMI-9.7.jar" but not in "CMILib1.5.jar".
fn jar_matches(file_name: &str, word: &str) -> bool {
    let name = file_name.to_lowercase();
    let word = word.to_lowercase();
    if !name.ends_with(".jar") || word.is_empty() {
        return false;
    }
    let letter = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic());
    name.match_indices(&word).any(|(i, _)| {
        !letter(name[..i].chars().next_back()) && !letter(name[i + word.len()..].chars().next())
    })
}

/// The first of the plugin's installs found in the server's folder.
fn installed<'a>(plugin: &'a Plugin, folder: &Path) -> Option<&'a Install> {
    plugin.installs.iter().find(|install| {
        std::fs::read_dir(folder.join(&install.folder))
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| jar_matches(&entry.file_name().to_string_lossy(), &install.jar))
    })
}

impl Install {
    /// The settings file in the server's folder: the first that's there, else the first.
    fn settings(&self, folder: &Path) -> PathBuf {
        let found: Vec<PathBuf> = self.file.iter().map(|f| find_path(folder, f)).collect();
        found
            .iter()
            .find(|f| f.is_file())
            .or(found.first())
            .cloned()
            .unwrap_or_else(|| folder.to_path_buf())
    }
}

/// `rel` under `dir`, matching each part in any case when it isn't there as written
/// (Velocity's plugins/litebans is BungeeCord's plugins/LiteBans).
fn find_path(dir: &Path, rel: &str) -> PathBuf {
    let mut path = dir.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        let exact = path.join(part);
        let found = if exact.exists() {
            None
        } else {
            std::fs::read_dir(&path).ok().and_then(|entries| {
                entries
                    .flatten()
                    .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part))
                    .map(|e| e.path())
            })
        };
        path = found.unwrap_or(exact);
    }
    path
}

/// The value of a top-level `key: value` (or `key = value`) line, unquoted.
fn top_level_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        let rest = rest.trim_start();
        let rest = rest.strip_prefix(':').or_else(|| rest.strip_prefix('='))?;
        let rest = rest.trim();
        let end = value_end(rest);
        Some(unquote(rest[..end].trim()))
    })
}

/// The value at `key` (a path of names) in YAML text, unquoted.
fn yaml_value(text: &str, key: &str) -> Option<String> {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let names: Vec<&str> = key.split('.').collect();
    match locate(&lines, &names) {
        Spot::At(i, indent) => {
            let name = names.last()?;
            key_value(&lines[i], name, indent).map(unquote)
        }
        Spot::Missing { .. } if names.len() == 1 => top_level_value(text, key),
        Spot::Missing { .. } => None,
    }
}

fn unquote(value: &str) -> String {
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else if let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        inner.replace("\\\"", "\"")
    } else {
        value.to_string()
    }
}

/// Where the plugin keeps its data, by its settings: the first of its `local` keys
/// that's set, or its default.
fn storage(plugin: &Plugin, text: Option<&str>) -> String {
    text.and_then(|text| {
        plugin
            .local
            .keys
            .iter()
            .find_map(|k| yaml_value(text, k).filter(|v| !v.is_empty()))
    })
    .unwrap_or_else(|| plugin.local.default.clone())
}

/// Whether the plugin keeps data in its own files: its storage setting is local (or
/// unset) and one of its data files is there.
fn has_local_data(plugin: &Plugin, root: &Path, settings: &Path) -> bool {
    let text = crate::storage::files::read_inside(root, settings)
        .ok()
        .flatten();
    let method = storage(plugin, text.as_deref());
    let local = plugin
        .local
        .values
        .iter()
        .any(|v| v.eq_ignore_ascii_case(&method));
    let dir = settings.parent().unwrap_or(settings);
    local
        && plugin
            .local
            .files
            .iter()
            .any(|f| find_path(dir, f).exists())
}

/// The plugins on a server whose database settings Raptr can write: those installed,
/// and the others where the server takes plugins or mods.
pub fn on_server(core: &Core, server: &str) -> Result<Vec<p::DatabasePlugin>> {
    let folder = core.inner.paths.server(server);
    let takes_addons = core.addon_kinds(server).iter().any(|k| {
        matches!(
            k,
            crate::catalog::recipe::AddonKind::Plugin | crate::catalog::recipe::AddonKind::Mod
        )
    });
    let state = core.inner.dbs.snapshot();
    let links = state.links_of(server);
    Ok(catalog()
        .iter()
        .filter_map(|plugin| {
            let install = installed(plugin, &folder);
            if install.is_none() && !takes_addons {
                return None;
            }
            Some(p::DatabasePlugin {
                id: plugin.id.clone(),
                name: plugin.name.clone(),
                installed: install.is_some(),
                has_local_data: install
                    .is_some_and(|i| has_local_data(plugin, &folder, &i.settings(&folder))),
                can_move_data: plugin.r#move.is_some(),
                notes: plugin.notes.clone(),
                engines: plugin.engines().into_iter().map(Into::into).collect(),
                database: links
                    .iter()
                    .find(|l| l.plugins.contains(&plugin.id))
                    .map(|l| l.database.clone()),
            })
        })
        .collect())
}

// ---- Editing the settings ----

/// The text Raptr writes for a value: quoted text, or a number or true/false as is.
fn written(value: Value<'_>, connection: &Connection) -> String {
    match value {
        Value::Port => connection.port.to_string(),
        Value::Bare(v) => v.to_string(),
        Value::Text(template) => quote(
            &template
                .replace("{host}", &connection.host)
                .replace("{port}", &connection.port.to_string())
                .replace("{database}", &connection.database)
                .replace("{user}", &connection.user)
                .replace("{password}", &connection.password),
        ),
    }
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// The settings with Raptr's values written in: each of the plugin's `set` keys.
#[cfg(test)]
fn settings_text(
    plugin: &Plugin,
    engine: DbEngine,
    before: Option<&str>,
    connection: &Connection,
) -> String {
    let mut text = before.unwrap_or_default().to_string();
    for (key, value) in plugin.set(engine) {
        text = set_yaml_as(&text, key, &written(value, connection));
    }
    text
}

/// Sets `key` (a path of names: `name`, `section.name`, deeper) to `value` in YAML text,
/// line by line: comments, order and every other line stay as they are. A missing key is
/// added at the end of its section (and missing sections at the end of their parent).
/// The value is written in single quotes.
#[cfg(test)]
pub(crate) fn set_yaml(text: &str, key: &str, value: &str) -> String {
    set_yaml_as(text, key, &quote(value))
}

/// [`set_yaml`] with the value written exactly as given.
fn set_yaml_as(text: &str, key: &str, value: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let names: Vec<&str> = key.split('.').collect();
    match locate(&lines, &names) {
        Spot::At(i, indent) => {
            let name = names[names.len() - 1];
            lines[i] = replace_value(&lines[i], name, indent, value);
        }
        Spot::Missing { at, indent, from } => {
            let added = names[from..].iter().enumerate().map(|(depth, name)| {
                let pad = " ".repeat(indent + 2 * depth);
                if from + depth + 1 == names.len() {
                    format!("{pad}{name}: {value}")
                } else {
                    format!("{pad}{name}:")
                }
            });
            lines.splice(at..at, added.collect::<Vec<_>>());
        }
    }
    let mut out = lines.join(newline);
    if text.is_empty() || text.ends_with('\n') {
        out.push_str(newline);
    }
    out
}

/// Where a key is in YAML lines.
enum Spot {
    /// Its line, and how far it's indented.
    At(usize, usize),
    /// It isn't there: `names[from..]` go in at line `at`, `indent` spaces in.
    Missing {
        at: usize,
        indent: usize,
        from: usize,
    },
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A line with something on it other than a comment.
fn has_content(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && !t.starts_with('#')
}

/// Finds the key `names` (a path) in YAML lines.
fn locate(lines: &[String], names: &[&str]) -> Spot {
    // The lines of the section looked in, its header and how far its keys are indented.
    let (mut start, mut end, mut indent, mut header) = (0, lines.len(), 0, None);
    for (depth, name) in names.iter().enumerate() {
        let last = depth + 1 == names.len();
        let found = (start..end)
            .find(|&i| key_value(&lines[i], name, indent).is_some_and(|v| last || v.is_empty()));
        let Some(i) = found else {
            let at = match header {
                // At the end of the file.
                None => lines.len(),
                // After the section's last line with something on it.
                Some(h) => {
                    (h + 1..end)
                        .rev()
                        .find(|&i| has_content(&lines[i]))
                        .unwrap_or(h)
                        + 1
                }
            };
            return Spot::Missing {
                at,
                indent,
                from: depth,
            };
        };
        if last {
            return Spot::At(i, indent);
        }
        // The section runs until the next line indented no further than its header.
        header = Some(i);
        start = i + 1;
        end = (start..end)
            .find(|&j| has_content(&lines[j]) && indent_of(&lines[j]) <= indent)
            .unwrap_or(end);
        indent = (start..end)
            .map(|j| &lines[j])
            .find(|l| has_content(l))
            .map(|l| indent_of(l))
            .filter(|&n| n > indent)
            .unwrap_or(indent + 2);
    }
    Spot::Missing {
        at: lines.len(),
        indent: 0,
        from: 0,
    }
}

/// For a `name: value` line at exactly `indent` spaces, what follows the colon
/// (trimmed, comment dropped).
fn key_value<'a>(line: &'a str, name: &str, indent: usize) -> Option<&'a str> {
    let rest = line.strip_prefix(&" ".repeat(indent))?;
    let rest = rest.strip_prefix(name)?.strip_prefix(':')?;
    if !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let rest = rest.trim();
    if rest.starts_with('#') {
        return Some("");
    }
    Some(rest[..value_end(rest)].trim())
}

/// The line with its value replaced, keeping a comment after it.
fn replace_value(line: &str, name: &str, indent: usize, value: &str) -> String {
    let after = &line[indent + name.len() + 1..];
    let old = after.trim_start();
    let comment = old[value_end(old)..].trim_end();
    let comment = if comment.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", comment.trim_start())
    };
    format!("{}{name}: {value}{comment}", " ".repeat(indent))
}

/// Where a YAML scalar ends: after its closing quote, or before ` #`.
fn value_end(value: &str) -> usize {
    let bytes = value.as_bytes();
    match bytes.first() {
        Some(b'\'') => {
            let mut i = 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                        continue;
                    }
                    return i + 1;
                }
                i += 1;
            }
            value.len()
        }
        Some(b'"') => {
            let mut i = 1;
            while i < bytes.len() {
                match bytes[i] {
                    b'\\' => i += 2,
                    b'"' => return i + 1,
                    _ => i += 1,
                }
            }
            value.len()
        }
        _ => value.find(" #").unwrap_or(value.len()),
    }
}

/// The files a plugin's settings are in, as they are now: its settings file and, when
/// it's there, its `also` file. Both are in the server's folder (`root`), which the
/// server can change: they're read and written only there, never through a link
/// leading out of it.
#[derive(Debug, Clone, PartialEq)]
struct Files {
    root: PathBuf,
    files: Vec<(PathBuf, String)>,
}

impl Files {
    /// Reads them; the settings file must be there (the plugin makes it on its first
    /// start, with its defaults and comments).
    fn read(plugin: &Plugin, root: &Path, settings: &Path) -> Result<Files> {
        use crate::storage::files::read_inside;
        let text = read_inside(root, settings)?
            .ok_or_else(|| Error::io("read", settings)(std::io::ErrorKind::NotFound.into()))?;
        let mut files = vec![(settings.to_path_buf(), text)];
        if let Some(also) = &plugin.also {
            let file = find_path(settings.parent().unwrap_or(settings), &also.file);
            if file.is_file()
                && let Some(text) = read_inside(root, &file)?
            {
                files.push((file, text));
            }
        }
        Ok(Files {
            root: root.to_path_buf(),
            files,
        })
    }

    /// With the plugin's settings for `connection` written in: the keys `wanted`.
    fn with(
        &self,
        plugin: &Plugin,
        engine: DbEngine,
        connection: &Connection,
        wanted: impl Fn(&str) -> bool,
    ) -> Files {
        let mut files = self.clone();
        for (key, value) in plugin.set(engine).into_iter().filter(|(k, _)| wanted(k)) {
            let elsewhere = plugin
                .also
                .as_ref()
                .is_some_and(|a| key == a.section || key.starts_with(&format!("{}.", a.section)));
            let i = if elsewhere && files.files.len() > 1 {
                1
            } else {
                0
            };
            files.files[i].1 = set_yaml_as(&files.files[i].1, key, &written(value, connection));
        }
        files
    }

    /// Writes the ones that differ from `before`.
    fn write_over(&self, before: &Files) -> Result<()> {
        for ((file, text), (_, old)) in self.files.iter().zip(&before.files) {
            if text != old {
                crate::storage::files::write_inside(&self.root, file, text.as_bytes())?;
            }
        }
        Ok(())
    }
}

/// Writes the plugin's settings for `connection` (the keys `wanted`), keeping
/// everything else in its files. Returns the files as they were.
fn write_settings(
    plugin: &Plugin,
    engine: DbEngine,
    root: &Path,
    settings: &Path,
    connection: &Connection,
    wanted: impl Fn(&str) -> bool,
) -> Result<Files> {
    let before = Files::read(plugin, root, settings)?;
    before
        .with(plugin, engine, connection, wanted)
        .write_over(&before)?;
    Ok(before)
}

/// Puts the files back as they were.
fn restore_settings(before: &Files) -> Result<()> {
    for (file, text) in &before.files {
        crate::storage::files::write_inside(&before.root, file, text.as_bytes())?;
    }
    Ok(())
}

/// Rewrites the settings of every plugin connected to `database`, on every server it's
/// linked to (after a new password or port). `connection` is how a server reaches the
/// database. Only the plugin's connection keys change (never the ones that pick where
/// it keeps its data: a plugin switched back to its own files stays so); doing it twice
/// changes nothing.
pub(crate) fn rewrite(
    inner: &Arc<Inner>,
    database: &str,
    connection: impl Fn(&str) -> Result<Connection>,
) -> Result<()> {
    let links: Vec<super::Link> = inner
        .dbs
        .snapshot()
        .servers_of(database)
        .into_iter()
        .filter(|l| !l.plugins.is_empty())
        .cloned()
        .collect();
    let engine = engine_of(inner, database);
    let mut failed = Vec::new();
    for link in links {
        let folder = inner.paths.server(&link.server);
        for id in &link.plugins {
            let Some(plugin) = Plugin::find(id) else {
                continue;
            };
            let Some(install) = installed(plugin, &folder).filter(|i| i.format == Format::Yaml)
            else {
                continue;
            };
            let settings = install.settings(&folder);
            let written = connection(&link.server).and_then(|c| {
                write_settings(plugin, engine, &folder, &settings, &c, |k| {
                    !plugin.picks_storage(k)
                })
            });
            match written {
                Ok(_) => inner.say(
                    &link.server,
                    format!(
                        "Raptr updated {} database settings.",
                        possessive(&plugin.name)
                    ),
                ),
                Err(e) => failed.push(format!("{} on {}: {e}", plugin.name, link.server)),
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "Couldn't update the database settings of {}.",
            failed.join("; ")
        )))
    }
}

// ---- Hidden from AI tools ----

/// What AI tools see instead of a linked database's password.
pub const PASSWORD_HIDDEN: &str = "‹password hidden›";

/// The passwords of the databases linked to `server` (none for most servers).
fn linked_passwords(inner: &Inner, server: &str) -> Vec<String> {
    let state = inner.dbs.snapshot();
    let mut passwords: Vec<String> = state
        .links_of(server)
        .iter()
        .filter_map(|l| {
            super::secrets::get(&inner.paths, &super::dumps::password_key(&l.database))
                .ok()
                .flatten()
        })
        .filter(|p| !p.is_empty())
        .collect();
    passwords.sort();
    passwords.dedup();
    passwords
}

/// Where the passwords are in `text`, in order.
fn password_spots<'a>(text: &str, passwords: &'a [String]) -> Vec<(usize, &'a str)> {
    let mut spots: Vec<(usize, &str)> = passwords
        .iter()
        .flat_map(|p| text.match_indices(p.as_str()).map(|(i, _)| (i, p.as_str())))
        .collect();
    spots.sort();
    spots
}

/// `bytes` with each of `passwords` replaced by [`PASSWORD_HIDDEN`], byte for byte (a
/// file that isn't UTF-8 stays as it is around them).
fn hide_in_bytes(bytes: &[u8], passwords: &[String]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for p in passwords
        .iter()
        .map(|p| p.as_bytes())
        .filter(|p| !p.is_empty())
    {
        if !out.windows(p.len()).any(|w| w == p) {
            continue;
        }
        let mut next = Vec::with_capacity(out.len());
        let mut i = 0;
        while i < out.len() {
            if out[i..].starts_with(p) {
                next.extend_from_slice(PASSWORD_HIDDEN.as_bytes());
                i += p.len();
            } else {
                next.push(out[i]);
                i += 1;
            }
        }
        out = next;
    }
    out
}

/// Whether `head` (a file's first bytes) starts a compressed file or archive: zip,
/// gzip, bzip2, xz, zstd, 7z, rar or lz4. (A plain tar keeps its files as they are.)
fn is_packed(head: &[u8]) -> bool {
    matches!(
        head,
        [0x1f, 0x8b, ..]
            | [b'P', b'K', 3 | 5 | 7, 4 | 6 | 8, ..]
            | [b'B', b'Z', b'h', ..]
            | [0xfd, b'7', b'z', b'X', b'Z', 0, ..]
            | [0x28, 0xb5, 0x2f, 0xfd, ..]
            | [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..]
            | [b'R', b'a', b'r', b'!', ..]
            | [0x04, 0x22, 0x4d, 0x18, ..]
    )
}

/// The most an archive's content is unpacked to look for a password in it.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

/// Whether `bytes` hold one of `passwords`, looking inside zip and gzip archives (and
/// tar, which keeps its files as they are). `None`: it can't tell (another compression,
/// an encrypted or broken archive, too much to unpack).
fn holds_password(bytes: &[u8], passwords: &[String], depth: u8) -> Option<bool> {
    use std::io::Read;
    let found = |b: &[u8]| {
        passwords
            .iter()
            .map(|p| p.as_bytes())
            .any(|p| !p.is_empty() && b.windows(p.len()).any(|w| w == p))
    };
    if found(bytes) {
        return Some(true);
    }
    let unpacked = |r: &mut dyn Read| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        r.take(MAX_UNPACKED + 1).read_to_end(&mut out).ok()?;
        (out.len() as u64 <= MAX_UNPACKED).then_some(out)
    };
    match bytes {
        [0x1f, 0x8b, ..] | [b'P', b'K', 3 | 5 | 7, 4 | 6 | 8, ..] if depth >= 3 => None,
        [0x1f, 0x8b, ..] => {
            let inner = unpacked(&mut flate2::read::MultiGzDecoder::new(bytes))?;
            holds_password(&inner, passwords, depth + 1)
        }
        [b'P', b'K', 3 | 5 | 7, 4 | 6 | 8, ..] => {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
            let mut total = 0u64;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i).ok()?;
                let inner = unpacked(&mut entry)?;
                total += inner.len() as u64;
                if total > MAX_UNPACKED {
                    return None;
                }
                if holds_password(&inner, passwords, depth + 1)? {
                    return Some(true);
                }
            }
            Some(false)
        }
        // bzip2, xz, zstd, 7z, rar, lz4: packed in a way Raptr doesn't look into.
        _ if is_packed(bytes) => None,
        _ => Some(false),
    }
}

/// Whether a file on disk holds one of `passwords`, read in pieces (an archive is read
/// whole and looked into, see [`holds_password`]). `None`: it can't tell.
fn file_holds_password(path: &Path, passwords: &[String]) -> Option<bool> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 8];
    let n = file.read(&mut head).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    if is_packed(&head[..n]) {
        let mut all = Vec::new();
        file.by_ref()
            .take(MAX_UNPACKED + 1)
            .read_to_end(&mut all)
            .ok()?;
        if all.len() as u64 > MAX_UNPACKED {
            return None;
        }
        return holds_password(&all, passwords, 0);
    }
    let keep = passwords.iter().map(String::len).max().unwrap_or(0);
    let mut window: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return Some(false);
        }
        window.extend_from_slice(&buf[..n]);
        if holds_password(&window, passwords, 3) == Some(true) {
            return Some(true);
        }
        let cut = window.len().saturating_sub(keep);
        window.drain(..cut);
    }
}

impl Core {
    /// For AI tools: a file read from `server` with its linked databases' passwords shown
    /// as ‹password hidden›. Read as base64, the bytes are changed (nothing else in the
    /// file is); an archive (zip, gzip, tar.gz…) can't have them hidden inside, so one
    /// that holds a password, or one Raptr can't look into, is refused.
    ///
    /// Best effort: it keeps a linked password from being read back plainly, but a tool
    /// that can run commands or reads the database's settings in another form (split,
    /// encoded) isn't stopped by it.
    pub fn hide_database_passwords(
        &self,
        server: &str,
        mut read: crate::storage::files::FileRead,
    ) -> Result<crate::storage::files::FileRead> {
        use base64::Engine;
        let passwords = linked_passwords(&self.inner, server);
        if passwords.is_empty() {
            return Ok(read);
        }
        if read.base64 {
            let engine = base64::engine::general_purpose::STANDARD;
            let bytes = engine
                .decode(&read.content)
                .map_err(|e| Error::Other(format!("couldn't read the file: {e}")))?;
            if is_packed(&bytes) && holds_password(&bytes, &passwords, 0) != Some(false) {
                return Err(Error::InvalidState(
                    "This archive holds (or may hold) a linked database's password, which AI \
                     tools don't get to see. Read the files in it one by one instead."
                        .into(),
                ));
            }
            read.content = engine.encode(hide_in_bytes(&bytes, &passwords));
        } else {
            read.content = passwords
                .iter()
                .fold(read.content, |t, p| t.replace(p.as_str(), PASSWORD_HIDDEN));
        }
        Ok(read)
    }

    /// For AI tools: refuses to pack `names` (in `dir` of `server`) when one of them holds
    /// a linked database's password, or might (an archive Raptr can't look into): the
    /// archive could then be read without the passwords hidden. Best effort, like
    /// [`Core::hide_database_passwords`].
    pub fn refuse_packing_database_passwords(
        &self,
        server: &str,
        dir: &str,
        names: &[String],
    ) -> Result<()> {
        let passwords = linked_passwords(&self.inner, server);
        if passwords.is_empty() {
            return Ok(());
        }
        let dir = dir.trim_matches('/');
        for name in names {
            let name = crate::storage::files::check_name(name)?;
            let rel = if dir.is_empty() {
                name.to_string()
            } else {
                format!("{dir}/{name}")
            };
            let top = crate::storage::files::resolve(&self.inner.paths, server, &rel)?;
            for entry in walkdir::WalkDir::new(&top).follow_links(false) {
                let Ok(entry) = entry else { continue };
                if !entry.file_type().is_file() {
                    continue;
                }
                if file_holds_password(entry.path(), &passwords) != Some(false) {
                    let shown = entry
                        .path()
                        .strip_prefix(self.inner.paths.server(server))
                        .unwrap_or(entry.path())
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    return Err(Error::InvalidState(format!(
                        "{shown} holds (or may hold) a linked database's password, which AI \
                         tools don't get to see, so it can't be packed by one. Leave it out, \
                         or ask the person to pack it in Raptr."
                    )));
                }
            }
        }
        Ok(())
    }

    /// For AI tools: `text` to write to `rel` on `server` with each ‹password hidden› put
    /// back as the password that was there (in the same order), so a file read with them
    /// hidden can be edited and saved.
    pub fn restore_database_passwords(
        &self,
        server: &str,
        rel: &str,
        text: &str,
    ) -> Result<String> {
        let hidden = text.matches(PASSWORD_HIDDEN).count();
        if hidden == 0 {
            return Ok(text.to_string());
        }
        let passwords = linked_passwords(&self.inner, server);
        let now = crate::storage::files::read(&self.inner.paths, server, rel, false)
            .map(|r| r.content)
            .unwrap_or_default();
        let spots = password_spots(&now, &passwords);
        let mut which: Vec<&str> = spots.iter().map(|(_, p)| *p).collect();
        which.dedup();
        let fill: Vec<&str> = match which.as_slice() {
            [] => Vec::new(),
            [one] => vec![*one; hidden],
            _ if spots.len() == hidden => spots.iter().map(|(_, p)| *p).collect(),
            _ => Vec::new(),
        };
        if fill.len() != hidden {
            return Err(Error::InvalidState(format!(
                "{PASSWORD_HIDDEN} stands for a database's password, which Raptr can't tell \
                 here. Keep each one where it was in the file."
            )));
        }
        let mut out = String::with_capacity(text.len());
        let mut parts = text.split(PASSWORD_HIDDEN);
        out.push_str(parts.next().unwrap_or_default());
        for (part, password) in parts.zip(fill) {
            out.push_str(password);
            out.push_str(part);
        }
        Ok(out)
    }
}

// ---- Switching a plugin over ----

/// How long each step may take.
#[derive(Debug, Clone, Copy)]
struct Waits {
    start: Duration,
    export: Duration,
    import: Duration,
    /// For the export file to show up after the plugin says it's written.
    file: Duration,
    /// Before answering a plugin's "are you sure?".
    confirm: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(5 * 60),
            export: Duration::from_secs(15 * 60),
            import: Duration::from_secs(15 * 60),
            file: Duration::from_secs(10),
            confirm: Duration::from_millis(500),
        }
    }
}

/// What a switch does to the server, behind a trait so tests can play the server.
trait Server: Send + Sync {
    fn state(&self) -> Result<ServerState>;
    fn start(&self) -> Result<()>;
    fn stop(&self) -> Result<()>;
    /// How long a stop may take before the server is killed.
    fn stop_timeout(&self) -> Duration;
    /// Types `command` into the console and returns its lines from just before.
    fn command(&self, command: &str) -> Result<broadcast::Receiver<String>>;
    fn say(&self, text: String);
}

struct Live {
    inner: Arc<Inner>,
    id: String,
}

impl Server for Live {
    fn state(&self) -> Result<ServerState> {
        self.inner.state(&self.id)
    }
    fn start(&self) -> Result<()> {
        self.inner.start_for_job(&self.id)
    }
    fn stop(&self) -> Result<()> {
        self.inner.stop(&self.id)
    }
    fn stop_timeout(&self) -> Duration {
        self.inner.stop_of(&self.id).1
    }
    fn command(&self, command: &str) -> Result<broadcast::Receiver<String>> {
        let process = self
            .inner
            .process(&self.id)
            .ok_or_else(|| Error::InvalidState("The server isn't running.".into()))?;
        let lines = process.lines.subscribe();
        self.inner.send_command(&self.id, command)?;
        Ok(lines)
    }
    fn say(&self, text: String) {
        self.inner.say(&self.id, text);
    }
}

/// One switch: a plugin on a server to a database.
struct Switch<'a> {
    plugin: &'a Plugin,
    install: &'a Install,
    /// The server's folder, which holds the settings file.
    root: PathBuf,
    /// The plugin's settings file.
    file: PathBuf,
    /// The link's label, for what's said: "the luckperms database".
    label: String,
    /// The database's engine, which picks the settings written.
    engine: DbEngine,
    connection: Connection,
    /// Switch even when its data in its own files stays behind.
    start_empty: bool,
    waits: Waits,
}

impl Switch<'_> {
    fn command(&self, template: &str) -> String {
        template.replace("{command}", &self.install.command)
    }

    /// " (how: <notes>)", when the plugin has notes.
    fn notes(&self) -> String {
        self.plugin
            .notes
            .as_deref()
            .map(|n| format!(" (how: {n})"))
            .unwrap_or_default()
    }
}

/// Switches the plugin over, moving its data when it has some. `record` notes the
/// plugin in the link (`true`) or takes that back (`false`).
async fn switch(
    server: &impl Server,
    s: &Switch<'_>,
    record: impl Fn(bool) -> Result<()>,
) -> Result<String> {
    let name = &s.plugin.name;
    let its = possessive(name);
    let local = has_local_data(s.plugin, &s.root, &s.file);
    let moving = s.plugin.r#move.as_ref().filter(|_| local);
    if local && moving.is_none() && !s.start_empty {
        return Err(Error::InvalidState(format!(
            "{name} has data in its own files, which Raptr can't move across. Move it with \
             {its} own tools{}, or switch anyway: it starts empty in the database and its \
             old files stay.",
            s.notes()
        )));
    }
    let Some(moving) = moving else {
        let before = write_settings(s.plugin, s.engine, &s.root, &s.file, &s.connection, |_| {
            true
        })?;
        if let Err(e) = record(true) {
            let _ = restore_settings(&before);
            return Err(e);
        }
        server.say(format!("Raptr set {name} to use the {} database.", s.label));
        let running = server.state()?.can_stop();
        let left = if local {
            format!(
                " Its old data stays in its own files{}.",
                s.notes().replace(" (how:", " (to move it:")
            )
        } else {
            String::new()
        };
        return Ok(format!(
            "{name} uses the {} database from the server's next {}.{left}",
            s.label,
            if running { "restart" } else { "start" }
        ));
    };

    let was_running = server.state()?.can_stop();
    let before = Files::read(s.plugin, &s.root, &s.file)?;
    let export_file = moving.file.as_ref().map(|f| s.file.with_file_name(f));
    let exported = async {
        if moving.connect_first {
            // The database's details, while it still uses its own files.
            stop_and_wait(server).await?;
            before
                .with(s.plugin, s.engine, &s.connection, |k| {
                    !s.plugin.picks_storage(k)
                })
                .write_over(&before)?;
            server.say(format!("Starting the server to move {its} data…"));
            server.start()?;
        } else if !was_running {
            server.say(format!("Starting the server to export {its} data…"));
            server.start()?;
        }
        wait_running(server, s.waits.start).await?;
        if let Some(file) = &export_file {
            match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::io("remove", file)(e));
                }
                _ => {}
            }
        }
        if !moving.export.is_empty() {
            server.say(format!("Moving {its} data…"));
            run(
                server,
                s,
                &moving.export,
                &moving.exported,
                moving,
                s.waits.export,
            )
            .await?;
        }
        match &export_file {
            Some(file) => wait_file(file, s.waits.file).await,
            None => Ok(()),
        }
    }
    .await;
    if let Err(e) = exported {
        if !was_running {
            let _ = stop_and_wait(server).await;
        }
        let _ = restore_settings(&before);
        return Err(Error::InvalidState(format!(
            "{name} didn't move its data: {e} Nothing was changed."
        )));
    }
    stop_and_wait(server).await?;

    // Switch, then import into the database. From here a failure puts it all back.
    let moved = async {
        Files::read(s.plugin, &s.root, &s.file)?
            .with(s.plugin, s.engine, &s.connection, |_| true)
            .write_over(&before)?;
        record(true)?;
        server.say(format!("Raptr set {name} to use the {} database.", s.label));
        if was_running || !moving.import.is_empty() {
            server.start()?;
            wait_running(server, s.waits.start).await?;
        }
        if !moving.import.is_empty() {
            server.say(format!("Importing {its} data into the database…"));
            run(
                server,
                s,
                &moving.import,
                &moving.imported,
                moving,
                s.waits.import,
            )
            .await?;
            if !was_running {
                stop_and_wait(server).await?;
            }
        }
        Ok::<_, Error>(())
    }
    .await;
    if let Err(e) = moved {
        server.say(format!("Putting {its} old settings back…"));
        let _ = stop_and_wait(server).await;
        let _ = record(false);
        let restored = restore_settings(&before);
        if was_running && restored.is_ok() {
            let _ = server.start();
        }
        let back = match restored {
            Ok(()) => format!("{its} old settings are back"),
            Err(_) => format!(
                "{its} old settings couldn't be put back ({})",
                s.file.display()
            ),
        };
        let copy = match &moving.file {
            Some(file) => format!(" and in {file}"),
            None => String::new(),
        };
        return Err(Error::InvalidState(format!(
            "Couldn't move {its} data into the database: {e} {back}, and its data is \
             still in its own files{copy}."
        )));
    }
    Ok(match &moving.file {
        Some(file) => format!(
            "{name} now uses the {} database, with its data moved across (a copy is in {file}).",
            s.label
        ),
        None => format!(
            "{name} now uses the {} database, with its data moved across (its old files \
             stay as a copy).",
            s.label
        ),
    })
}

/// "LuckPerms'", "Plan's".
fn possessive(name: &str) -> String {
    if name.ends_with('s') {
        format!("{name}'")
    } else {
        format!("{name}'s")
    }
}

/// Waits for Running after a start.
async fn wait_running(server: &impl Server, timeout: Duration) -> Result<()> {
    let began = Instant::now();
    loop {
        match server.state()? {
            ServerState::Running => return Ok(()),
            ServerState::Starting => {}
            ServerState::Crashed => {
                return Err(Error::InvalidState(
                    "The server crashed while starting.".into(),
                ));
            }
            _ => {
                return Err(Error::InvalidState(
                    "The server stopped while starting.".into(),
                ));
            }
        }
        if began.elapsed() > timeout {
            return Err(Error::InvalidState(format!(
                "The server wasn't running after {} minutes.",
                timeout.as_secs().div_ceil(60)
            )));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Stops the server and waits for it to exit (it's killed after its stop timeout).
async fn stop_and_wait(server: &impl Server) -> Result<()> {
    if server.state()?.can_stop() {
        server.stop()?;
    }
    let began = Instant::now();
    let timeout = server.stop_timeout() + Duration::from_secs(15);
    loop {
        match server.state()? {
            ServerState::Offline | ServerState::Crashed | ServerState::InstallFailed => {
                return Ok(());
            }
            _ if began.elapsed() > timeout => {
                return Err(Error::InvalidState("The server didn't stop.".into()));
            }
            _ => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// Sends `commands` in order, each after the one before has asked to be confirmed
/// (a line containing the next command, like Plan's "Confirm: /plan accept"), and waits
/// for a console line containing one of `done`; one that says the move failed
/// ([`Move::failed`]) ends the wait with that line.
async fn run(
    server: &impl Server,
    s: &Switch<'_>,
    commands: &[String],
    done: &[String],
    moving: &Move,
    timeout: Duration,
) -> Result<()> {
    let commands: Vec<String> = commands.iter().map(|c| s.command(c)).collect();
    let Some((first, rest)) = commands.split_first() else {
        return Ok(());
    };
    let mut lines = server.command(first)?;
    let mut rest = rest.iter();
    let mut next = rest.next();
    let wait = async {
        loop {
            let line = match lines.recv().await {
                Ok(line) => crate::minecraft::players::strip_ansi(&line),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(Error::InvalidState("the server stopped.".into()));
                }
            };
            if next.is_none() && done.iter().any(|d| line.contains(d.as_str())) {
                return Ok(());
            }
            if moving.failed(&line) {
                return Err(Error::InvalidState(format!(
                    "the console said \"{}\".",
                    line.trim()
                )));
            }
            if let Some(command) = next.filter(|c| line.contains(&format!("/{c}"))) {
                tokio::time::sleep(s.waits.confirm).await;
                server.command(command)?;
                next = rest.next();
            }
        }
    };
    tokio::time::timeout(timeout, wait)
        .await
        .unwrap_or_else(|_| {
            Err(Error::InvalidState(format!(
                "it didn't finish in {} minutes (see the console).",
                timeout.as_secs().div_ceil(60)
            )))
        })
}

/// Waits for a file to be there and not empty.
async fn wait_file(file: &Path, timeout: Duration) -> Result<()> {
    let began = Instant::now();
    loop {
        if std::fs::metadata(file).is_ok_and(|m| m.len() > 0) {
            return Ok(());
        }
        if began.elapsed() > timeout {
            return Err(Error::InvalidState(format!(
                "it said it was done, but {} isn't there.",
                file.display()
            )));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Before a plugin's data is moved into `database` (its move replaces what's there):
/// refused when another server uses the database too, or it has tables already; else
/// its host is backed up ("Before moving <plugin>'s data").
async fn before_moving(
    inner: &Arc<Inner>,
    server: &str,
    database: &str,
    plugin: &Plugin,
) -> Result<()> {
    let state = inner.dbs.snapshot();
    let d = state
        .database(database)
        .cloned()
        .ok_or_else(|| Error::InvalidState(format!("There's no database {database}.")))?;
    let its = possessive(&plugin.name);
    let mut others: Vec<String> = state
        .servers_of(database)
        .iter()
        .filter(|l| l.server != server)
        .map(|l| {
            inner
                .config(&l.server)
                .map_or_else(|_| l.server.clone(), |c| c.name)
        })
        .collect();
    if !others.is_empty() {
        others.sort();
        return Err(Error::InvalidState(format!(
            "{} is used by {} too, and moving {its} data into it would replace what's in it. \
             Make a database for this server alone and use that.",
            d.name,
            others.join(", ")
        )));
    }
    let lock = inner.dbs.host_lock(&d.host);
    let guard = lock.lock().await;
    let result = async {
        super::host::start_locked(inner, &d.host, &|line| tracing::debug!("{line}")).await?;
        let h = super::host::host(inner, &d.host)?;
        let tables: u64 = match super::engines::table_count_sql(h.engine, &d.name) {
            Some(sql) => super::host::admin_sql(inner, &h, &sql, &[])
                .await?
                .trim()
                .parse()
                .unwrap_or(u64::MAX),
            None => 0,
        };
        if tables > 0 {
            return Err(Error::InvalidState(format!(
                "{} has tables in it already, and moving {its} data into it would replace \
                 them. Use an empty database (make a new one) instead.",
                d.name
            )));
        }
        super::dumps::dump(inner, &h, false, Some(format!("Before moving {its} data")))
            .await
            .map(|_| ())
    }
    .await;
    drop(guard);
    super::host::release(inner, &d.host);
    result
}

/// The engine of `database`'s host (MariaDB when it's gone).
fn engine_of(inner: &Inner, database: &str) -> DbEngine {
    let state = inner.dbs.snapshot();
    state
        .database(database)
        .and_then(|d| state.host(&d.host))
        .map_or(DbEngine::Mariadb, |h| h.engine)
}

/// "MariaDB, MySQL or PostgreSQL".
fn engine_names(engines: &[DbEngine]) -> String {
    let names: Vec<&str> = engines.iter().map(|e| e.name()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// A database of an engine the plugin doesn't work with is refused, saying so.
fn refuse_other_engines(inner: &Inner, database: &str, plugin: &Plugin) -> Result<DbEngine> {
    let engine = engine_of(inner, database);
    let engines = plugin.engines();
    if engines.contains(&engine) {
        return Ok(engine);
    }
    Err(Error::InvalidState(format!(
        "{} works with {} databases, and {database} is a {} one. Make a {} database for it.",
        plugin.name,
        engine_names(&engines),
        engine.name(),
        engines.first().map_or("MariaDB", |e| e.name()),
    )))
}

/// Whether Raptr can set the plugin (`luckperms`) up for a database of `engine`.
pub fn supports(id: &str, engine: DbEngine) -> bool {
    Plugin::find(id).is_some_and(|p| p.engines().contains(&engine))
}

/// The engines the plugin (`luckperms`) works with, in words: "MariaDB, MySQL or
/// PostgreSQL".
pub fn engines_in_words(id: &str) -> String {
    Plugin::find(id).map_or_else(String::new, |p| engine_names(&p.engines()))
}

impl Core {
    /// Switches a plugin on a server to a linked database, moving its data across where
    /// it can. With `start_empty`, a plugin whose data Raptr can't move is switched
    /// anyway (its old files stay). Returns what was done, in a sentence.
    pub fn use_database_for_plugin(
        &self,
        server: &str,
        database: &str,
        plugin: &str,
        start_empty: bool,
    ) -> impl Future<Output = Result<String>> + 'static {
        let ready = self.switch_ready(server, database, plugin);
        let inner = self.inner.clone();
        let (server, database) = (server.to_string(), database.to_string());
        self.spawn(async move {
            let (plugin, install, file, label, engine, connection) = ready?;
            // Its data is moved in with the plugin's own command, which replaces what's in
            // the database: only into one of this server's own, empty, and backed up first.
            let root = inner.paths.server(&server);
            if has_local_data(plugin, &root, &file) && plugin.r#move.is_some() {
                before_moving(&inner, &server, &database, plugin).await?;
            }
            let s = Switch {
                plugin,
                install,
                root,
                file,
                label,
                engine,
                connection,
                start_empty,
                waits: Waits::default(),
            };
            inner.set_busy(
                &server,
                Some(format!("Moving {} to its database…", plugin.name)),
            )?;
            let record = links_recorder(&inner, &server, &database, &plugin.id);
            let live = Live {
                inner: inner.clone(),
                id: server.clone(),
            };
            let done = switch(&live, &s, record).await;
            let _ = inner.set_busy(&server, None);
            done
        })
    }

    /// The checks before a switch, and what it needs.
    #[allow(clippy::type_complexity)]
    fn switch_ready(
        &self,
        server: &str,
        database: &str,
        plugin: &str,
    ) -> Result<(
        &'static Plugin,
        &'static Install,
        PathBuf,
        String,
        DbEngine,
        Connection,
    )> {
        self.inner.config(server)?;
        let plugin = Plugin::find(plugin).ok_or_else(|| {
            Error::InvalidState(format!("Raptr can't set up \"{plugin}\" for a database."))
        })?;
        let label = self
            .inner
            .dbs
            .snapshot()
            .links_of(server)
            .into_iter()
            .find(|l| l.database == database)
            .map(|l| l.label.clone())
            .ok_or_else(|| {
                Error::InvalidState(format!("Link the database {database} to {server} first."))
            })?;
        let engine = refuse_other_engines(&self.inner, database, plugin)?;
        let folder = self.inner.paths.server(server);
        let install = installed(plugin, &folder).ok_or_else(|| {
            Error::InvalidState(format!(
                "{} isn't installed on {server}. Install it first.",
                plugin.name
            ))
        })?;
        let file = install.settings(&folder);
        if install.format != Format::Yaml {
            return Err(Error::InvalidState(format!(
                "Raptr can't write {}'s settings on this platform yet. Put the database's \
                 details (Databases tab) in {} yourself.",
                plugin.name, install.file[0]
            )));
        }
        if !file.is_file() {
            return Err(Error::InvalidState(format!(
                "{} hasn't made its settings file yet. Start the server once, then try again.",
                plugin.name
            )));
        }
        let connection = self.database_connection(database, Some(server))?;
        Ok((plugin, install, file, label, engine, connection))
    }
}

/// Notes the plugin in the server's link to `database` (and takes it off its other
/// links), or puts the links' plugins back as they were.
fn links_recorder(
    inner: &Arc<Inner>,
    server: &str,
    database: &str,
    plugin: &str,
) -> impl Fn(bool) -> Result<()> + use<> {
    let before: HashMap<String, Vec<String>> = inner
        .dbs
        .snapshot()
        .links_of(server)
        .into_iter()
        .map(|l| (l.database.clone(), l.plugins.clone()))
        .collect();
    let (inner, server, database, plugin) = (
        inner.clone(),
        server.to_string(),
        database.to_string(),
        plugin.to_string(),
    );
    move |connect| {
        inner.dbs.modify(&inner.paths, |state| {
            for link in state.links.iter_mut().filter(|l| l.server == server) {
                if connect {
                    link.plugins.retain(|p| *p != plugin);
                    if link.database == database {
                        link.plugins.push(plugin.clone());
                    }
                } else if let Some(plugins) = before.get(&link.database) {
                    link.plugins = plugins.clone();
                }
            }
            Ok(())
        })?;
        inner.emit(Event::DatabasesChanged);
        Ok(())
    }
}

// ---- For blueprints ----

/// Whether Raptr can set up this plugin (`luckperms`) for a database.
pub fn known(id: &str) -> bool {
    Plugin::find(id).is_some()
}

/// The plugins Raptr can set up, by id.
pub fn known_ids() -> Vec<String> {
    catalog().iter().map(|p| p.id.clone()).collect()
}

/// Every settings file a plugin may keep its database password in, relative to the
/// server's folder (each platform's, and its `also` file).
pub(crate) fn settings_files(id: &str) -> Vec<String> {
    let Some(plugin) = Plugin::find(id) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for file in plugin.installs.iter().flat_map(|i| &i.file) {
        files.push(file.clone());
        if let Some(also) = &plugin.also {
            match file.rsplit_once('/') {
                Some((dir, _)) => files.push(format!("{dir}/{}", also.file)),
                None => files.push(also.file.clone()),
            }
        }
    }
    files.dedup();
    files
}

/// Whether a plugin can be set up on a server without asking: only writing its
/// settings, no data of its own to move (which needs the server running).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ready {
    /// Its settings can be written now.
    Write,
    NotInstalled,
    /// Its settings are in a format Raptr doesn't write yet.
    CantWrite,
    /// It has no settings file yet: it makes one on its first start.
    NoSettings,
    /// It has data in its own files: "Use for …" on the Databases tab moves it.
    HasData,
}

pub(crate) fn ready(folder: &Path, id: &str) -> Ready {
    let Some(plugin) = Plugin::find(id) else {
        return Ready::NotInstalled;
    };
    match installed(plugin, folder) {
        None => Ready::NotInstalled,
        Some(i) if i.format != Format::Yaml => Ready::CantWrite,
        Some(i) if !i.settings(folder).is_file() => Ready::NoSettings,
        Some(i) if has_local_data(plugin, folder, &i.settings(folder)) => Ready::HasData,
        Some(_) => Ready::Write,
    }
}

/// The plugin's name ("LuckPerms").
pub(crate) fn name_of(id: &str) -> String {
    Plugin::find(id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| id.to_string())
}

/// Sets a plugin up to use a linked database by writing its settings, when that's
/// all it takes ([`ready`] says [`Ready::Write`]); noted in the link like "Use for …".
pub(crate) fn connect(inner: &Arc<Inner>, server: &str, database: &str, id: &str) -> Result<()> {
    let folder = inner.paths.server(server);
    let plugin = Plugin::find(id)
        .ok_or_else(|| Error::InvalidState(format!("Raptr can't set up \"{id}\".")))?;
    let install = installed(plugin, &folder)
        .filter(|i| i.format == Format::Yaml)
        .ok_or_else(|| Error::InvalidState(format!("{} isn't installed.", plugin.name)))?;
    let settings = install.settings(&folder);
    if !settings.is_file() {
        return Err(Error::InvalidState(format!(
            "{} has no settings yet: start the server once, then try again.",
            plugin.name
        )));
    }
    let engine = refuse_other_engines(inner, database, plugin)?;
    let connection = super::api::connection(inner, database, Some(server))?;
    let before = write_settings(plugin, engine, &folder, &settings, &connection, |_| true)?;
    if let Err(e) = links_recorder(inner, server, database, id)(true) {
        let _ = restore_settings(&before);
        return Err(e);
    }
    Ok(())
}

/// A plugin's settings file with Raptr's values as blueprint templates
/// (`{{db.luckperms.password}}`), for Save as blueprint: what's in the file stays,
/// the database's details don't. Only keys already in the file change (a plugin whose
/// settings span two files has each file's own). `None` when `rel` isn't a settings
/// file Raptr writes.
pub(crate) fn templated(
    id: &str,
    engine: DbEngine,
    rel: &str,
    text: &str,
    label: &str,
) -> Option<String> {
    let plugin = Plugin::find(id)?;
    let is_settings = |f: &str| f.eq_ignore_ascii_case(rel);
    let ours = plugin
        .installs
        .iter()
        .any(|i| i.format == Format::Yaml && i.file.iter().any(|f| is_settings(f)))
        || settings_files(id).iter().any(|f| is_settings(f));
    if !ours {
        return None;
    }
    let connection = Connection {
        host: format!("{{{{db.{label}.host}}}}"),
        port: 0,
        database: format!("{{{{db.{label}.name}}}}"),
        user: format!("{{{{db.{label}.user}}}}"),
        password: format!("{{{{db.{label}.password}}}}"),
    };
    let mut out = text.to_string();
    for (key, value) in plugin.set(engine) {
        if yaml_value(&out, key).is_none() {
            continue;
        }
        let port = format!("{{{{db.{label}.port}}}}");
        let written = match value {
            Value::Port => port,
            // The port is a number in the connection: its template goes in as text.
            Value::Text(t) => written(Value::Text(&t.replace("{port}", &port)), &connection),
            other => written(other, &connection),
        };
        out = set_yaml_as(&out, key, &written);
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests;

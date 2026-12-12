//! "Use for LuckPerms": plugins whose database settings Raptr can write (the list is
//! `plugins-db.yaml`), whether one already has data in its own files, moving that data
//! across (LuckPerms: `/lp export`, switch, `/lp import`), and keeping the settings in
//! step when the password or port changes.
//!
//! The settings file is edited line by line ([`set_yaml`]), so its comments and every
//! other setting stay as they were. The password is written there (the plugin needs it)
//! and nowhere else: never in console lines, errors or logs.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::broadcast;

use super::Connection;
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
    /// Key (`name` or `section.name`) → value template, in the file's order.
    set: serde_norway::Mapping,
    local: Local,
    #[serde(default)]
    r#move: Option<Move>,
}

/// One way the plugin can be installed (a platform).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Install {
    folder: String,
    jar: String,
    file: String,
    format: Format,
    command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Yaml,
    Hocon,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Local {
    key: String,
    default: String,
    values: Vec<String>,
    files: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    file: String,
    export: String,
    exported: Vec<String>,
    import: String,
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

impl Plugin {
    fn find(id: &str) -> Option<&'static Plugin> {
        catalog().iter().find(|p| p.id == id)
    }

    /// The `set` pairs, in the file's order.
    fn set(&self) -> impl Iterator<Item = (&str, &str)> {
        self.set
            .iter()
            .filter_map(|(k, v)| Some((k.as_str()?, v.as_str()?)))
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

// ---- Finding it on a server ----

/// The first of the plugin's installs found in the server's folder.
fn installed<'a>(plugin: &'a Plugin, folder: &Path) -> Option<&'a Install> {
    plugin.installs.iter().find(|install| {
        std::fs::read_dir(folder.join(&install.folder))
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                name.ends_with(".jar") && name.contains(&install.jar.to_lowercase())
            })
    })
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

fn unquote(value: &str) -> String {
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else if let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        inner.replace("\\\"", "\"")
    } else {
        value.to_string()
    }
}

/// Whether the plugin keeps data in its own files: its storage setting is local (or
/// unset) and one of its data files is there.
fn has_local_data(plugin: &Plugin, settings: &Path) -> bool {
    let method = std::fs::read_to_string(settings)
        .ok()
        .and_then(|text| top_level_value(&text, &plugin.local.key))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| plugin.local.default.clone());
    let local = plugin
        .local
        .values
        .iter()
        .any(|v| v.eq_ignore_ascii_case(&method));
    let dir = settings.parent().unwrap_or(settings);
    local && plugin.local.files.iter().any(|f| dir.join(f).exists())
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
                    .is_some_and(|i| has_local_data(plugin, &folder.join(&i.file))),
                can_move_data: plugin.r#move.is_some(),
                database: links
                    .iter()
                    .find(|l| l.plugins.contains(&plugin.id))
                    .map(|l| l.database.clone()),
            })
        })
        .collect())
}

// ---- Editing the settings ----

/// The settings with Raptr's values written in: each of the plugin's `set` keys.
fn settings_text(plugin: &Plugin, before: Option<&str>, connection: &Connection) -> String {
    let mut text = before.unwrap_or_default().to_string();
    for (key, template) in plugin.set() {
        let value = template
            .replace("{host}", &connection.host)
            .replace("{port}", &connection.port.to_string())
            .replace("{database}", &connection.database)
            .replace("{user}", &connection.user)
            .replace("{password}", &connection.password);
        text = set_yaml(&text, key, &value);
    }
    text
}

/// Sets `key` (`name`, or `section.name` one level down) to `value` in YAML text, line
/// by line: comments, order and every other line stay as they are. A missing key is
/// added at the end of its section (and a missing section at the end of the file). The
/// value is written in single quotes.
pub(crate) fn set_yaml(text: &str, key: &str, value: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let quoted = format!("'{}'", value.replace('\'', "''"));
    let (section, name) = match key.split_once('.') {
        Some((section, name)) => (Some(section), name),
        None => (None, key),
    };

    match section {
        None => {
            if let Some(i) = lines.iter().position(|l| key_value(l, name, 0).is_some()) {
                lines[i] = replace_value(&lines[i], name, 0, &quoted);
            } else {
                lines.push(format!("{name}: {quoted}"));
            }
        }
        Some(section) => {
            let header = lines
                .iter()
                .position(|l| key_value(l, section, 0).is_some_and(|v| v.is_empty()));
            match header {
                None => {
                    lines.push(format!("{section}:"));
                    lines.push(format!("  {name}: {quoted}"));
                }
                Some(header) => {
                    // The section runs until the next line at the top level.
                    let end = lines[header + 1..]
                        .iter()
                        .position(|l| !l.trim().is_empty() && !l.starts_with([' ', '\t', '#']))
                        .map_or(lines.len(), |i| header + 1 + i);
                    let indent = lines[header + 1..end]
                        .iter()
                        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                        .map(|l| l.len() - l.trim_start().len())
                        .next()
                        .unwrap_or(2);
                    let found =
                        (header + 1..end).find(|&i| key_value(&lines[i], name, indent).is_some());
                    match found {
                        Some(i) => lines[i] = replace_value(&lines[i], name, indent, &quoted),
                        None => {
                            // After the section's last line with something on it.
                            let last = (header..end)
                                .rev()
                                .find(|&i| !lines[i].trim().is_empty())
                                .unwrap_or(header);
                            lines.insert(
                                last + 1,
                                format!("{}{name}: {quoted}", " ".repeat(indent)),
                            );
                        }
                    }
                }
            }
        }
    }
    let mut out = lines.join(newline);
    if text.is_empty() || text.ends_with('\n') {
        out.push_str(newline);
    }
    out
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
fn replace_value(line: &str, name: &str, indent: usize, quoted: &str) -> String {
    let after = &line[indent + name.len() + 1..];
    let value = after.trim_start();
    let comment = value[value_end(value)..].trim_end();
    let comment = if comment.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", comment.trim_start())
    };
    format!("{}{name}: {quoted}{comment}", " ".repeat(indent))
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

/// Writes the plugin's settings for `connection`, keeping everything else in the file.
fn write_settings(plugin: &Plugin, file: &Path, connection: &Connection) -> Result<()> {
    let before = read_settings(file)?;
    let after = settings_text(plugin, before.as_deref(), connection);
    if before.as_deref() == Some(after.as_str()) {
        return Ok(());
    }
    put_settings(file, &after)
}

fn read_settings(file: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", file)(e)),
    }
}

fn put_settings(file: &Path, text: &str) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(Error::io("create folder", dir))?;
    }
    crate::storage::store::write_atomic(file, text.as_bytes())
}

/// Puts the settings file back as it was (removing it if there was none).
fn restore_settings(file: &Path, before: Option<&str>) -> Result<()> {
    match before {
        Some(text) => put_settings(file, text),
        None => match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::io("remove", file)(e)),
            _ => Ok(()),
        },
    }
}

/// Rewrites the settings of every plugin connected to `database`, on every server it's
/// linked to (after a new password or port). `connection` is how a server reaches the
/// database. Only the plugin's own keys change; doing it twice changes nothing.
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
            let written = connection(&link.server)
                .and_then(|c| write_settings(plugin, &folder.join(&install.file), &c));
            match written {
                Ok(()) => inner.say(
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

// ---- Switching a plugin over ----

/// How long each step may take.
#[derive(Debug, Clone, Copy)]
struct Waits {
    start: Duration,
    export: Duration,
    import: Duration,
    /// For the export file to show up after the plugin says it's written.
    file: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(5 * 60),
            export: Duration::from_secs(5 * 60),
            import: Duration::from_secs(15 * 60),
            file: Duration::from_secs(10),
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
    /// The plugin's settings file.
    file: PathBuf,
    /// The link's label, for what's said: "the luckperms database".
    label: String,
    connection: Connection,
    waits: Waits,
}

impl Switch<'_> {
    fn command(&self, template: &str) -> String {
        template.replace("{command}", &self.install.command)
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
    let local = has_local_data(s.plugin, &s.file);
    let moving = s.plugin.r#move.as_ref().filter(|_| local);
    if local && moving.is_none() {
        return Err(Error::InvalidState(format!(
            "{name} has data in its own files, which Raptr can't move across. Move it with \
             {its} own tools first."
        )));
    }
    let Some(moving) = moving else {
        let before = read_settings(&s.file)?;
        write_settings(s.plugin, &s.file, &s.connection)?;
        if let Err(e) = record(true) {
            let _ = restore_settings(&s.file, before.as_deref());
            return Err(e);
        }
        server.say(format!("Raptr set {name} to use the {} database.", s.label));
        let running = server.state()?.can_stop();
        return Ok(format!(
            "{name} uses the {} database from the server's next {}.",
            s.label,
            if running { "restart" } else { "start" }
        ));
    };

    let was_running = server.state()?.can_stop();
    let export_file = s.file.with_file_name(&moving.file);
    let exported = async {
        if !was_running {
            server.say(format!("Starting the server to export {its} data…"));
            server.start()?;
        }
        wait_running(server, s.waits.start).await?;
        // Export while it still uses its own files.
        match std::fs::remove_file(&export_file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Error::io("remove", &export_file)(e));
            }
            _ => {}
        }
        server.say(format!("Exporting {its} data…"));
        let lines = server.command(&s.command(&moving.export))?;
        wait_line(lines, &moving.exported, moving, s.waits.export).await?;
        wait_file(&export_file, s.waits.file).await
    }
    .await;
    if let Err(e) = exported {
        if !was_running {
            let _ = stop_and_wait(server).await;
        }
        return Err(Error::InvalidState(format!(
            "{name} didn't export its data: {e} Nothing was changed."
        )));
    }
    stop_and_wait(server).await?;

    // Switch, then import into the database. From here a failure puts it all back.
    let before = read_settings(&s.file)?;
    write_settings(s.plugin, &s.file, &s.connection)?;
    let moved = async {
        record(true)?;
        server.say(format!("Raptr set {name} to use the {} database.", s.label));
        server.start()?;
        wait_running(server, s.waits.start).await?;
        server.say(format!("Importing {its} data into the database…"));
        let lines = server.command(&s.command(&moving.import))?;
        wait_line(lines, &moving.imported, moving, s.waits.import).await?;
        if !was_running {
            stop_and_wait(server).await?;
        }
        Ok::<_, Error>(())
    }
    .await;
    if let Err(e) = moved {
        server.say(format!("Putting {its} old settings back…"));
        let _ = stop_and_wait(server).await;
        let _ = record(false);
        let restored = restore_settings(&s.file, before.as_deref());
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
        return Err(Error::InvalidState(format!(
            "Couldn't move {its} data into the database: {e} {back}, and its data is \
             still in its own files and in {}.",
            moving.file
        )));
    }
    Ok(format!(
        "{name} now uses the {} database, with its data moved across (a copy is in {}).",
        s.label, moving.file
    ))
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

/// Waits for a console line containing one of `done`; one that says the move failed
/// ([`Move::failed`]) ends the wait with that line.
async fn wait_line(
    mut lines: broadcast::Receiver<String>,
    done: &[String],
    moving: &Move,
    timeout: Duration,
) -> Result<()> {
    let wait = async {
        loop {
            match lines.recv().await {
                Ok(line) if done.iter().any(|d| line.contains(d.as_str())) => return Ok(()),
                Ok(line) if moving.failed(&line) => {
                    return Err(Error::InvalidState(format!(
                        "the console said \"{}\".",
                        line.trim()
                    )));
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(Error::InvalidState("the server stopped.".into()));
                }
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

impl Core {
    /// Switches a plugin on a server to a linked database, moving its data across where
    /// it can. Returns what was done, in a sentence.
    pub fn use_database_for_plugin(
        &self,
        server: &str,
        database: &str,
        plugin: &str,
    ) -> impl Future<Output = Result<String>> + 'static {
        let ready = self.switch_ready(server, database, plugin);
        let inner = self.inner.clone();
        let (server, database) = (server.to_string(), database.to_string());
        self.spawn(async move {
            let (plugin, install, label, connection) = ready?;
            let s = Switch {
                plugin,
                install,
                file: inner.paths.server(&server).join(&install.file),
                label,
                connection,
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
    fn switch_ready(
        &self,
        server: &str,
        database: &str,
        plugin: &str,
    ) -> Result<(&'static Plugin, &'static Install, String, Connection)> {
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
        let install = installed(plugin, &self.inner.paths.server(server)).ok_or_else(|| {
            Error::InvalidState(format!(
                "{} isn't installed on {server}. Install it first.",
                plugin.name
            ))
        })?;
        if install.format != Format::Yaml {
            return Err(Error::InvalidState(format!(
                "Raptr can't write {}'s settings on this platform yet. Put the database's \
                 details (Databases tab) in {} yourself.",
                plugin.name, install.file
            )));
        }
        let connection = self.database_connection(database, Some(server))?;
        Ok((plugin, install, label, connection))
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
/// server's folder (one per platform).
pub(crate) fn settings_files(id: &str) -> Vec<String> {
    Plugin::find(id)
        .map(|p| p.installs.iter().map(|i| i.file.clone()).collect())
        .unwrap_or_default()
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
        Some(i) if has_local_data(plugin, &folder.join(&i.file)) => Ready::HasData,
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
    let connection = super::api::connection(inner, database, Some(server))?;
    let file = folder.join(&install.file);
    let before = read_settings(&file)?;
    write_settings(plugin, &file, &connection)?;
    if let Err(e) = links_recorder(inner, server, database, id)(true) {
        let _ = restore_settings(&file, before.as_deref());
        return Err(e);
    }
    Ok(())
}

/// A plugin's settings file with Raptr's values as blueprint templates
/// (`{{db.luckperms.password}}`), for Save as blueprint: what's in the file stays,
/// the database's details don't. `None` when `rel` isn't a settings file Raptr writes.
pub(crate) fn templated(id: &str, rel: &str, text: &str, label: &str) -> Option<String> {
    let plugin = Plugin::find(id)?;
    plugin
        .installs
        .iter()
        .find(|i| i.file == rel && i.format == Format::Yaml)?;
    let mut out = text.to_string();
    for (key, template) in plugin.set() {
        let value = template
            .replace("{host}", &format!("{{{{db.{label}.host}}}}"))
            .replace("{port}", &format!("{{{{db.{label}.port}}}}"))
            .replace("{database}", &format!("{{{{db.{label}.name}}}}"))
            .replace("{user}", &format!("{{{{db.{label}.user}}}}"))
            .replace("{password}", &format!("{{{{db.{label}.password}}}}"));
        out = set_yaml(&out, key, &value);
    }
    Some(out)
}

#[cfg(test)]
mod tests;

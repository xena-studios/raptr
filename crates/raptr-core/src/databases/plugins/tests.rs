use std::sync::Mutex;

use super::*;

/// The part of LuckPerms' own config.yml (Bukkit) that matters, comments and all.
const LUCKPERMS: &str = "\
# The name of the server, used for server specific permissions.
server: global

# - A H2 database is the default option.
storage-method: h2

# The following block defines the settings for remote database storage methods.
data:

  # Define the address and port for the database.
  # - Specify as \"host:port\" if differs
  address: localhost

  # The name of the database to store LuckPerms data in.
  database: minecraft

  # Credentials for the database.
  username: root
  password: ''

  # These settings apply to the MySQL connection pool.
  pool-settings:
    maximum-pool-size: 10
    properties:
      useUnicode: true

  table-prefix: 'luckperms_'

split-storage:
  enabled: false

redis:
  enabled: false
  address: localhost
  username: ''
  password: ''
";

fn connection() -> Connection {
    Connection {
        host: "127.0.0.1".into(),
        port: 13306,
        database: "survival_luckperms".into(),
        user: "survival_luckperms".into(),
        password: "s3cret'pw".into(),
    }
}

fn luckperms() -> &'static Plugin {
    Plugin::find("luckperms").unwrap()
}

#[test]
fn the_list_is_valid() {
    let known = ["{host}", "{port}", "{database}", "{user}", "{password}"];
    for plugin in catalog() {
        assert!(!plugin.installs.is_empty(), "{}", plugin.id);
        assert!(
            plugin.installs.iter().all(|i| !i.file.is_empty()),
            "{}",
            plugin.id
        );
        // Its engines are ones Raptr runs, with SQL (Valkey's keys aren't a plugin's
        // database here), each with a mapping of its own keys.
        assert!(!plugin.engines().is_empty(), "{}", plugin.id);
        assert_eq!(
            plugin.engines().len(),
            plugin.engines.len(),
            "{}",
            plugin.id
        );
        assert!(
            plugin.engines.values().all(serde_norway::Value::is_mapping),
            "{}",
            plugin.id
        );
        assert!(
            !plugin.engines().contains(&DbEngine::Valkey),
            "{}",
            plugin.id
        );
        // Every plugin that speaks MySQL's protocol takes MariaDB and MySQL alike.
        assert!(
            plugin.engines().contains(&DbEngine::Mariadb)
                && plugin.engines().contains(&DbEngine::Mysql),
            "{}",
            plugin.id
        );
        assert!(plugin.set(DbEngine::Valkey).is_empty());
        for engine in plugin.engines() {
            let own = plugin
                .engines
                .iter()
                .find(|(k, _)| k.as_str() == Some(engine.id()))
                .and_then(|(_, v)| v.as_mapping())
                .map_or(0, serde_norway::Mapping::len);
            assert!(
                plugin.set(engine).len() >= plugin.set.len()
                    && plugin.set(engine).len() <= plugin.set.len() + own,
                "{}: set is text or true/false",
                plugin.id
            );
            for (key, value) in plugin.set(engine) {
                assert!(!key.split('.').any(str::is_empty), "{}: {key}", plugin.id);
                let Value::Text(value) = value else { continue };
                let mut rest = value.to_string();
                for k in known {
                    rest = rest.replace(k, "");
                }
                assert!(
                    !rest.contains('{'),
                    "{}: unknown placeholder in {value}",
                    plugin.id
                );
            }
            // The keys that pick its storage are among those written.
            for key in &plugin.local.keys {
                assert!(
                    plugin.set(engine).iter().any(|(k, _)| k == key),
                    "{}: {key}",
                    plugin.id
                );
            }
        }
        if let Some(m) = &plugin.r#move {
            assert!(
                !m.export.is_empty() || !m.import.is_empty(),
                "{}",
                plugin.id
            );
            assert_eq!(m.export.is_empty(), m.exported.is_empty(), "{}", plugin.id);
            assert_eq!(m.import.is_empty(), m.imported.is_empty(), "{}", plugin.id);
            assert!(m.file.is_none() || !m.export.is_empty(), "{}", plugin.id);
        } else {
            assert!(plugin.notes.is_some(), "{}: say how to move it", plugin.id);
        }
        if let Some(notes) = &plugin.notes {
            assert!(notes.starts_with("https://"), "{}", plugin.id);
        }
    }
    let ids: Vec<&str> = catalog().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "luckperms",
            "coreprotect",
            "litebans",
            "plan",
            "advancedban",
            "cmi"
        ]
    );
}

#[test]
fn writes_luckperms_settings_keeping_the_rest() {
    let out = settings_text(
        luckperms(),
        DbEngine::Mariadb,
        Some(LUCKPERMS),
        &connection(),
    );
    let expected = LUCKPERMS
        .replace("storage-method: h2", "storage-method: 'MariaDB'")
        .replace(
            "  address: localhost\n\n  # The name",
            "  address: '127.0.0.1:13306'\n\n  # The name",
        )
        .replace("database: minecraft", "database: 'survival_luckperms'")
        .replace("username: root", "username: 'survival_luckperms'")
        .replacen("  password: ''", "  password: 's3cret''pw'", 1);
    assert_eq!(out, expected);
    // Redis' own address and password are untouched.
    assert!(out.ends_with("  address: localhost\n  username: ''\n  password: ''\n"));
    // It reads back as YAML with the right values.
    let value: serde_norway::Value = serde_norway::from_str(&out).unwrap();
    assert_eq!(value["storage-method"].as_str(), Some("MariaDB"));
    assert_eq!(value["data"]["password"].as_str(), Some("s3cret'pw"));
    assert_eq!(
        value["data"]["pool-settings"]["maximum-pool-size"].as_i64(),
        Some(10)
    );
    // Twice is the same as once.
    assert_eq!(
        settings_text(luckperms(), DbEngine::Mariadb, Some(&out), &connection()),
        out
    );
}

#[test]
fn missing_keys_and_sections_are_added() {
    let text = "storage-method: h2\ndata:\n  address: x\n  pool-settings:\n    size: 1\nother: 1\n";
    let out = set_yaml(text, "data.password", "p");
    assert_eq!(
        out,
        "storage-method: h2\ndata:\n  address: x\n  pool-settings:\n    size: 1\n  password: 'p'\nother: 1\n"
    );
    assert_eq!(
        set_yaml("a: 1\n", "data.address", "h"),
        "a: 1\ndata:\n  address: 'h'\n"
    );
    assert_eq!(set_yaml("a: 1", "b", "2"), "a: 1\nb: '2'");
    let fresh = settings_text(luckperms(), DbEngine::Mariadb, None, &connection());
    let value: serde_norway::Value = serde_norway::from_str(&fresh).unwrap();
    assert_eq!(value["data"]["address"].as_str(), Some("127.0.0.1:13306"));
}

#[test]
fn edits_keep_comments_quotes_and_line_endings() {
    assert_eq!(
        set_yaml("method: 'a # b' # why\r\nx: 1\r\n", "method", "c"),
        "method: 'c' # why\r\nx: 1\r\n"
    );
    // A key that only starts the same isn't it.
    assert_eq!(
        set_yaml("storage-method-x: 1\n", "storage-method", "m"),
        "storage-method-x: 1\nstorage-method: 'm'\n"
    );
    assert_eq!(
        top_level_value("a: 1\nstorage-method: 'H2' # x\n", "storage-method").as_deref(),
        Some("H2")
    );
    assert_eq!(
        top_level_value("storage-method = \"sqlite\"\n", "storage-method").as_deref(),
        Some("sqlite")
    );
}

#[test]
fn finds_the_install_and_local_data() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    assert!(installed(luckperms(), folder).is_none());
    std::fs::create_dir_all(folder.join("plugins")).unwrap();
    std::fs::write(folder.join("plugins/LuckPerms-Velocity-5.4.141.jar"), "").unwrap();
    assert_eq!(installed(luckperms(), folder).unwrap().command, "lpv");
    std::fs::remove_file(folder.join("plugins/LuckPerms-Velocity-5.4.141.jar")).unwrap();
    std::fs::write(folder.join("plugins/LuckPerms-Bukkit-5.4.141.jar"), "").unwrap();
    let install = installed(luckperms(), folder).unwrap();
    assert_eq!(
        (install.command.as_str(), install.format),
        ("lp", Format::Yaml)
    );

    let file = install.settings(folder);
    assert!(!has_local_data(luckperms(), folder, &file));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file.with_file_name("luckperms-h2-v2.mv.db"), "x").unwrap();
    // No config yet: H2 is the default.
    assert!(has_local_data(luckperms(), folder, &file));
    std::fs::write(&file, LUCKPERMS).unwrap();
    assert!(has_local_data(luckperms(), folder, &file));
    std::fs::write(
        &file,
        LUCKPERMS.replace("storage-method: h2", "storage-method: MariaDB"),
    )
    .unwrap();
    assert!(!has_local_data(luckperms(), folder, &file));
}

/// LuckPerms on a server, played: answers export and import like the real one.
struct Fake {
    state: Mutex<ServerState>,
    lines: broadcast::Sender<String>,
    file: PathBuf,
    commands: Mutex<Vec<String>>,
    said: Mutex<Vec<String>>,
    /// Exports, or stays silent.
    exports: bool,
    /// What it says after an import.
    import_says: &'static str,
    /// The storage method the config had when the import ran.
    import_saw: Mutex<Option<String>>,
}

impl Fake {
    fn new(file: PathBuf, state: ServerState) -> Self {
        Self {
            state: Mutex::new(state),
            lines: broadcast::channel(16).0,
            file,
            commands: Mutex::default(),
            said: Mutex::default(),
            exports: true,
            import_says: "[LP] Import > COMPLETED - took 0.1 seconds",
            import_saw: Mutex::default(),
        }
    }
    fn state_now(&self) -> ServerState {
        *self.state.lock().unwrap()
    }
}

impl Server for Fake {
    fn state(&self) -> Result<ServerState> {
        Ok(self.state_now())
    }
    fn start(&self) -> Result<()> {
        *self.state.lock().unwrap() = ServerState::Running;
        Ok(())
    }
    fn stop(&self) -> Result<()> {
        *self.state.lock().unwrap() = ServerState::Offline;
        Ok(())
    }
    fn stop_timeout(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn command(&self, command: &str) -> Result<broadcast::Receiver<String>> {
        assert_eq!(self.state_now(), ServerState::Running, "{command}");
        let rx = self.lines.subscribe();
        self.commands.lock().unwrap().push(command.to_string());
        let _ = self.lines.send(format!("echo: {command}"));
        if command == "lp export raptr-move" && self.exports {
            std::fs::write(self.file.with_file_name("raptr-move.json.gz"), "data").unwrap();
            let _ = self.lines.send("[LP] Export > Starting.".into());
            let _ = self
                .lines
                .send("[LP] Successfully exported to raptr-move.json.gz".into());
        }
        if command == "lp import raptr-move.json.gz" {
            let text = std::fs::read_to_string(&self.file).unwrap_or_default();
            *self.import_saw.lock().unwrap() = top_level_value(&text, "storage-method");
            let _ = self.lines.send(self.import_says.into());
        }
        // Plan: asks first, then copies into the database in its settings.
        if command == "plan db move sqlite mysql" {
            let _ = self
                .lines
                .send("You are about to overwrite data in Plan MySQL with data in SQLite".into());
            let _ = self
                .lines
                .send("Confirm: \u{1b}[0;32;1m/plan accept \u{1b}[0;31;1m/plan cancel".into());
        }
        if command == "plan accept" {
            let text = std::fs::read_to_string(&self.file).unwrap_or_default();
            *self.import_saw.lock().unwrap() = yaml_value(&text, "Database.Type")
                .zip(yaml_value(&text, "Database.MySQL.Host"))
                .map(|(t, h)| format!("{t} {h}"));
            let _ = self.lines.send("Writing to MySQL..".into());
            let _ = self.lines.send(self.import_says.into());
        }
        Ok(rx)
    }
    fn say(&self, text: String) {
        self.said.lock().unwrap().push(text);
    }
}

/// A server folder with LuckPerms (Bukkit), its config and H2 data when `data`.
fn luckperms_server(data: bool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let lp = dir.path().join("plugins/LuckPerms");
    std::fs::create_dir_all(&lp).unwrap();
    std::fs::write(dir.path().join("plugins/LuckPerms-Bukkit-5.4.141.jar"), "").unwrap();
    std::fs::write(lp.join("config.yml"), LUCKPERMS).unwrap();
    if data {
        std::fs::write(lp.join("luckperms-h2-v2.mv.db"), "x").unwrap();
    }
    let file = lp.join("config.yml");
    (dir, file)
}

fn switch_for<'a>(root: &Path, file: &Path, install: &'a Install) -> Switch<'a> {
    Switch {
        plugin: luckperms(),
        install,
        root: root.to_path_buf(),
        file: file.to_path_buf(),
        label: "luckperms".into(),
        engine: DbEngine::Mariadb,
        connection: connection(),
        start_empty: false,
        waits: waits(),
    }
}

fn waits() -> Waits {
    Waits {
        start: Duration::from_secs(5),
        export: Duration::from_millis(300),
        import: Duration::from_millis(300),
        file: Duration::from_millis(300),
        confirm: Duration::from_millis(1),
    }
}

fn recorder() -> (Arc<Mutex<Vec<bool>>>, impl Fn(bool) -> Result<()>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    (calls, move |connect| {
        seen.lock().unwrap().push(connect);
        Ok(())
    })
}

#[tokio::test]
async fn without_data_it_only_writes_the_settings() {
    let (dir, file) = luckperms_server(false);
    let install = installed(luckperms(), dir.path()).unwrap();
    let fake = Fake::new(file.clone(), ServerState::Offline);
    let (calls, record) = recorder();
    let said = switch(&fake, &switch_for(dir.path(), &file, install), record)
        .await
        .unwrap();
    assert_eq!(
        said,
        "LuckPerms uses the luckperms database from the server's next start."
    );
    assert_eq!(*calls.lock().unwrap(), [true]);
    assert!(fake.commands.lock().unwrap().is_empty());
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        top_level_value(&text, "storage-method").as_deref(),
        Some("MariaDB")
    );
    // The password is in the file, and in nothing Raptr said.
    assert!(text.contains("s3cret''pw"));
    assert!(
        fake.said
            .lock()
            .unwrap()
            .iter()
            .all(|s| !s.contains("s3cret"))
    );
    assert_eq!(
        fake.said.lock().unwrap().as_slice(),
        ["Raptr set LuckPerms to use the luckperms database."]
    );
}

#[tokio::test]
async fn moves_data_from_a_stopped_server_and_stops_it_again() {
    let (dir, file) = luckperms_server(true);
    let install = installed(luckperms(), dir.path()).unwrap();
    let fake = Fake::new(file.clone(), ServerState::Offline);
    let (calls, record) = recorder();
    let said = switch(&fake, &switch_for(dir.path(), &file, install), record)
        .await
        .unwrap();
    assert!(
        said.starts_with("LuckPerms now uses the luckperms database"),
        "{said}"
    );
    assert_eq!(
        *fake.commands.lock().unwrap(),
        ["lp export raptr-move", "lp import raptr-move.json.gz"]
    );
    // The import ran with the new settings, and the server is stopped as it was.
    assert_eq!(fake.import_saw.lock().unwrap().as_deref(), Some("MariaDB"));
    assert_eq!(fake.state_now(), ServerState::Offline);
    assert_eq!(*calls.lock().unwrap(), [true]);
    assert!(
        fake.said
            .lock()
            .unwrap()
            .iter()
            .all(|s| !s.contains("s3cret"))
    );
}

#[tokio::test]
async fn a_running_server_stays_running() {
    let (dir, file) = luckperms_server(true);
    let install = installed(luckperms(), dir.path()).unwrap();
    let fake = Fake::new(file.clone(), ServerState::Running);
    let (_, record) = recorder();
    switch(&fake, &switch_for(dir.path(), &file, install), record)
        .await
        .unwrap();
    assert_eq!(fake.state_now(), ServerState::Running);
}

#[tokio::test]
async fn a_failed_import_puts_the_old_settings_back() {
    let (dir, file) = luckperms_server(true);
    let install = installed(luckperms(), dir.path()).unwrap();
    let mut fake = Fake::new(file.clone(), ServerState::Running);
    fake.import_says = "[LP] File raptr-move.json.gz does not exist";
    let (calls, record) = recorder();
    let e = switch(&fake, &switch_for(dir.path(), &file, install), record)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("does not exist") && e.contains("old settings are back"),
        "{e}"
    );
    assert!(!e.contains("s3cret"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), LUCKPERMS);
    assert_eq!(*calls.lock().unwrap(), [true, false]);
    // It was running, so it's started again on its old settings.
    assert_eq!(fake.state_now(), ServerState::Running);
}

#[tokio::test]
async fn an_export_that_never_finishes_changes_nothing() {
    let (dir, file) = luckperms_server(true);
    let install = installed(luckperms(), dir.path()).unwrap();
    let mut fake = Fake::new(file.clone(), ServerState::Offline);
    fake.exports = false;
    let (calls, record) = recorder();
    let e = switch(&fake, &switch_for(dir.path(), &file, install), record)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("didn't move its data") && e.contains("Nothing was changed"),
        "{e}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), LUCKPERMS);
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(fake.state_now(), ServerState::Offline);
}

/// A core with one server (`s`) linked to `mariadb/s_luckperms` (with `plugins`) and
/// to `mariadb/s_other`, and LuckPerms installed on it.
pub(crate) fn core_with_link(plugins: &[&str]) -> (tempfile::TempDir, Core) {
    use crate::storage::paths::Paths;
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let config = crate::ServerConfig {
        extra: Default::default(),
        id: "s".into(),
        name: "S".into(),
        recipe: "missing".into(),
        version: String::new(),
        values: Default::default(),
        eula_accepted: false,
        installed: Some(crate::Installed::default()),
        auto_restart: false,
        upnp: false,
        backend: Default::default(),
        autostart: false,
        restart_at: None,
        group: None,
        schedules: Vec::new(),
        modpack: None,
        loader_version: None,
        stop_when_empty_minutes: None,
        domain: None,
        backups: Default::default(),
        install_pending: None,
        blueprint: None,
        java: None,
        ask_before_start: false,
        protected: false,
    };
    crate::storage::store::save(&paths, &config).unwrap();
    let link = |database: &str, label: &str, plugins: &[&str]| super::super::Link {
        database: database.into(),
        server: "s".into(),
        label: label.into(),
        plugins: plugins.iter().map(|p| p.to_string()).collect(),
    };
    super::super::store::Dbs::load(&paths)
        .unwrap()
        .modify(&paths, |s| {
            s.links
                .push(link("mariadb/s_other", "other", &["luckperms"]));
            s.links
                .push(link("mariadb/s_luckperms", "luckperms", plugins));
            Ok(())
        })
        .unwrap();
    let folder = paths.server("s");
    std::fs::create_dir_all(folder.join("plugins/LuckPerms")).unwrap();
    std::fs::write(folder.join("plugins/LuckPerms-Bukkit-5.4.141.jar"), "").unwrap();
    std::fs::write(folder.join("plugins/LuckPerms/config.yml"), LUCKPERMS).unwrap();
    let core = Core::new(paths).unwrap();
    (dir, core)
}

#[test]
fn lists_the_plugins_on_a_server() {
    let (_dir, core) = core_with_link(&[]);
    let list = on_server(&core, "s").unwrap();
    assert_eq!(list.len(), 1);
    let lp = &list[0];
    assert_eq!(
        (lp.id.as_str(), lp.installed, lp.has_local_data),
        ("luckperms", true, false)
    );
    assert!(lp.can_move_data);
    assert_eq!(lp.database.as_deref(), Some("mariadb/s_other"));
}

#[test]
fn a_switch_needs_a_link_and_the_plugin() {
    let (_dir, core) = core_with_link(&[]);
    let e = core.block_on(core.use_database_for_plugin("s", "mariadb/nope", "luckperms", false));
    assert!(e.unwrap_err().to_string().contains("Link the database"));
    let e = core.block_on(core.use_database_for_plugin("s", "mariadb/s_luckperms", "nope", false));
    assert!(e.unwrap_err().to_string().contains("can't set up"));
    // A database of an engine the plugin doesn't work with is refused, saying so.
    core.inner
        .dbs
        .modify(&core.inner.paths, |s| {
            s.hosts.push(crate::databases::DbHost {
                name: "Valkey".into(),
                engine: crate::databases::DbEngine::Valkey,
                version: "8.1".into(),
                port: 16379,
                ..crate::databases::DbHost::test()
            });
            s.databases.push(crate::databases::Database {
                id: "mariadb/s_luckperms".into(),
                host: "mariadb".into(),
                name: "s_luckperms".into(),
                user: "s_luckperms".into(),
                created: String::new(),
            });
            Ok(())
        })
        .unwrap();
    let e =
        core.block_on(core.use_database_for_plugin("s", "mariadb/s_luckperms", "luckperms", false));
    let e = e.unwrap_err().to_string();
    assert!(
        e.contains("LuckPerms works with MariaDB, MySQL, PostgreSQL or MongoDB databases")
            && e.contains("a Valkey one"),
        "{e}"
    );
}

#[test]
fn recording_moves_the_plugin_between_links_and_back() {
    let (_dir, core) = core_with_link(&[]);
    let record = links_recorder(&core.inner, "s", "mariadb/s_luckperms", "luckperms");
    let plugins = |core: &Core| {
        core.inner
            .dbs
            .snapshot()
            .links
            .iter()
            .map(|l| l.plugins.clone())
            .collect::<Vec<_>>()
    };
    record(true).unwrap();
    assert_eq!(plugins(&core), [vec![], vec!["luckperms".to_string()]]);
    record(false).unwrap();
    assert_eq!(plugins(&core), [vec!["luckperms".to_string()], vec![]]);
}

#[test]
fn rewrite_updates_connected_plugins() {
    let (_dir, core) = core_with_link(&["luckperms"]);
    let file = core
        .inner
        .paths
        .server("s")
        .join("plugins/LuckPerms/config.yml");
    let mut c = connection();
    rewrite(&core.inner, "mariadb/s_luckperms", |_| Ok(c.clone())).unwrap();
    let once = std::fs::read_to_string(&file).unwrap();
    assert!(once.contains("password: 's3cret''pw'"));
    // Only how to connect: where it keeps its data (switched back to its own files
    // here) stays as it is.
    assert!(once.contains("storage-method: h2\n"), "{once}");
    c.password = "new".into();
    c.port = 13307;
    rewrite(&core.inner, "mariadb/s_luckperms", |_| Ok(c.clone())).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("  password: 'new'\n") && text.contains("address: '127.0.0.1:13307'"));
    // A database with no connected plugins touches nothing.
    rewrite(&core.inner, "mariadb/none", |_| panic!("not asked")).unwrap();
}

/// Only LuckPerms' own lines (or the server refusing the command) can fail a move:
/// another plugin saying "does not exist" mid-import doesn't undo it.
#[test]
fn only_the_plugins_own_lines_fail_a_move() {
    let moving = Plugin::find("luckperms").unwrap().r#move.as_ref().unwrap();
    assert!(moving.failed("[12:00:01 INFO]: [LP] The file raptr-move.json.gz does not exist"));
    assert!(!moving.failed("[12:00:01 WARN]: [Essentials] World 'nether' does not exist"));
    assert!(moving.failed("[12:00:01 INFO]: Unknown command. Type \"/help\" for help."));
    assert!(!moving.failed("[12:00:01 INFO]: [LP] Import > COMPLETED - took 1.2 seconds"));
}

// ---- The other plugins, from their own default settings (trimmed) ----

/// CoreProtect 24's config.yml (it writes the file itself, from Config.java).
const COREPROTECT_24: &str = "\
# CoreProtect Config

# CoreProtect is donationware. Obtain a donation key from coreprotect.net/donate/
donation-key: 

# MySQL is optional and not required.
# If you prefer to use MySQL, enable the following and fill out the fields.
use-mysql: false
table-prefix: co_
mysql-host: 127.0.0.1
mysql-port: 3306
mysql-database: database
mysql-username: root
mysql-password: 

# If enabled, CoreProtect will check for updates when your server starts up.
# If an update is available, you'll be notified via your server console.
check-updates: true
";

/// CoreProtect 25's: `database-type` picks the database (DuckDB for new installs).
const COREPROTECT_25: &str = "\
# CoreProtect Config

# Database engine used by CoreProtect. Valid values are duckdb, clickhouse, sqlite, and mysql.
# Run /co reload or restart the server after changing the database engine or connection target.
database-type: duckdb
table-prefix: co_

# Connection settings for MySQL.
mysql-host: 127.0.0.1
mysql-port: 3306
mysql-database: database
mysql-username: root
mysql-password: 
";

/// LiteBans' config.yml (gitlab.com/ruany/LiteBans, master).
const LITEBANS: &str = "\
# LiteBans config.yml generated by version 2.18.0

sql:
  # H2, MySQL, MariaDB, and PostgreSQL are supported database drivers.
  driver: H2

  ## MySQL/PostgreSQL settings ##
  # If using H2, the database will be stored in the LiteBans plugin folder,
  # and most of these settings won't apply.

  # Database server address.
  address: localhost:3306

  # Database name, username and password.
  database: 'litebans'
  username: ''
  password: ''

  pool:
    min_connections: 1
    max_connections: 10

  # Database engine. Only applies to MySQL & MariaDB.
  engine: InnoDB

  options: 'useSSL=false&serverTimezone=UTC'

  table_prefix: 'litebans_'

import:
  from: vanilla
  sqlite: true
  import_mysql_address: localhost:3306
  import_mysql_username: ''
  import_mysql_password: ''
";

/// Plan's config.yml (Plan/common/src/main/resources/assets/plan/config.yml).
const PLAN: &str = "\
# -----------------------------------------------------
# Plan Bukkit Configuration file
# -----------------------------------------------------
Server:
  ServerName: Plan
# -----------------------------------------------------
# Supported databases: SQLite, MySQL
# -----------------------------------------------------
Database:
  Type: SQLite
  MySQL:
    Host: localhost
    Port: 3306
    User: root
    Password: minecraft
    Database: Plan
    # Launch options to append after mysql driver address
    Launch_options: \"?rewriteBatchedStatements=true&serverTimezone=UTC\"
    Max_connections: 8
    Max_Lifetime:
      Time: 25
      Unit: MINUTES
# -----------------------------------------------------
Webserver:
  Port: 8804
";

/// AdvancedBan's config.yml (core/src/main/resources/config.yml).
const ADVANCEDBAN: &str = "\
# AdvancedBan v2 - Coded by Leoko

# If set to false all bans will be saved locally in a HSQLDB-Database
UseMySQL: false

MySQL:
  IP: localhost
  DB-Name: database-name
  Username: admin
  Password: superSecret
  Port: 3306
  Properties: 'verifyServerCertificate=false&useSSL=false&useUnicode=true&characterEncoding=utf8'

# Set to false if you want to have only short messages in the console
DetailedEnableMessage: true

MuteCommands:
- 'me'
- 'say'
";

/// CMI's Settings/DataBaseInfo.yml.
const CMI: &str = "\
storage:
  # storage method, can be MySQL or sqlite
  # ATTENTION! DON'T USE SAME DATABASE TABLES FOR MORE THEN ONE SERVER, YOU WILL HAVE UNEXPECTED ISSUES. EACH SERVER SHOULD HAVE ITS OWN DATABASE TABLE SETUP
  method: SqLite
mysql:
  # Requires Mysql.
  username: root
  password: ''
  hostname: localhost:3306
  database: minecraft
  tablePrefix: CMI_
  # If you have no clue what these values do, then keep it at default values
  autoReconnect: true
  useSSL: false
  verifyServerCertificate: false
# Auto save interval in seconds
AutoSaveInterval: 15
";

/// A plugin as installed: its jar, its settings (`file`, relative to the server's
/// folder) and a file of its own data.
struct Case {
    id: &'static str,
    jar: &'static str,
    file: &'static str,
    text: &'static str,
    data: &'static str,
    /// A comment that must still be there after Raptr writes.
    comment: &'static str,
    /// Where each value went: (key path, what it reads as).
    expect: &'static [(&'static str, &'static str)],
}

const CASES: &[Case] = &[
    Case {
        id: "coreprotect",
        jar: "plugins/CoreProtect-CE-24.1.jar",
        file: "plugins/CoreProtect/config.yml",
        text: COREPROTECT_24,
        data: "database.db",
        comment: "# If you prefer to use MySQL, enable the following and fill out the fields.",
        expect: &[
            ("use-mysql", "true"),
            ("database-type", "mysql"),
            ("mysql-host", "127.0.0.1"),
            ("mysql-port", "13306"),
            ("mysql-database", "survival_luckperms"),
            ("mysql-username", "survival_luckperms"),
            ("mysql-password", "s3cret'pw"),
            ("table-prefix", "co_"),
        ],
    },
    Case {
        id: "coreprotect",
        jar: "plugins/CoreProtect-25.0.jar",
        file: "plugins/CoreProtect/config.yml",
        text: COREPROTECT_25,
        data: "database.duckdb",
        comment: "# Connection settings for MySQL.",
        expect: &[
            ("database-type", "mysql"),
            ("use-mysql", "true"),
            ("mysql-port", "13306"),
            ("mysql-password", "s3cret'pw"),
        ],
    },
    Case {
        id: "litebans",
        jar: "plugins/LiteBans.jar",
        file: "plugins/LiteBans/config.yml",
        text: LITEBANS,
        data: "litebans.mv.db",
        comment: "  # Database name, username and password.",
        expect: &[
            ("sql.driver", "MariaDB"),
            ("sql.address", "127.0.0.1:13306"),
            ("sql.database", "survival_luckperms"),
            ("sql.username", "survival_luckperms"),
            ("sql.password", "s3cret'pw"),
            ("sql.table_prefix", "litebans_"),
            ("import.import_mysql_password", ""),
        ],
    },
    Case {
        id: "plan",
        jar: "plugins/Plan-5.6-build-2965.jar",
        file: "plugins/Plan/config.yml",
        text: PLAN,
        data: "database.db",
        comment: "    # Launch options to append after mysql driver address",
        expect: &[
            ("Database.Type", "MySQL"),
            ("Database.MySQL.Host", "127.0.0.1"),
            ("Database.MySQL.Port", "13306"),
            ("Database.MySQL.User", "survival_luckperms"),
            ("Database.MySQL.Password", "s3cret'pw"),
            ("Database.MySQL.Database", "survival_luckperms"),
            ("Database.MySQL.Max_Lifetime.Time", "25"),
            ("Webserver.Port", "8804"),
        ],
    },
    Case {
        id: "advancedban",
        jar: "plugins/AdvancedBan-Bundle-2.3.0-RELEASE.jar",
        file: "plugins/AdvancedBan/config.yml",
        text: ADVANCEDBAN,
        data: "data/storage.script",
        comment: "# If set to false all bans will be saved locally in a HSQLDB-Database",
        expect: &[
            ("UseMySQL", "true"),
            ("MySQL.IP", "127.0.0.1"),
            ("MySQL.DB-Name", "survival_luckperms"),
            ("MySQL.Username", "survival_luckperms"),
            ("MySQL.Password", "s3cret'pw"),
            ("MySQL.Port", "13306"),
        ],
    },
    Case {
        id: "cmi",
        jar: "plugins/CMI-9.7.14.3.jar",
        file: "plugins/CMI/Settings/DataBaseInfo.yml",
        text: CMI,
        data: "../cmi.sqlite.db",
        comment: "  # storage method, can be MySQL or sqlite",
        expect: &[
            ("storage.method", "MySQL"),
            ("mysql.hostname", "127.0.0.1:13306"),
            ("mysql.database", "survival_luckperms"),
            ("mysql.username", "survival_luckperms"),
            ("mysql.password", "s3cret'pw"),
            ("mysql.tablePrefix", "CMI_"),
        ],
    },
];

/// The value at a key path in parsed YAML, as text.
fn parsed(text: &str, key: &str) -> String {
    let mut value: serde_norway::Value = serde_norway::from_str(text).unwrap();
    for name in key.split('.') {
        value = value[name].clone();
    }
    match value {
        serde_norway::Value::String(s) => s,
        serde_norway::Value::Null => String::new(),
        serde_norway::Value::Bool(b) => b.to_string(),
        serde_norway::Value::Number(n) => n.to_string(),
        other => panic!("{key}: {other:?}"),
    }
}

/// A server folder with the case's plugin, its settings and its own data.
fn server_with(case: &Case) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join(case.jar);
    std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
    std::fs::write(&jar, "").unwrap();
    let file = dir.path().join(case.file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, case.text).unwrap();
    let data = file.parent().unwrap().join(case.data);
    std::fs::create_dir_all(data.parent().unwrap()).unwrap();
    std::fs::write(&data, "x").unwrap();
    (dir, file)
}

#[test]
fn each_plugin_is_found_switched_and_rotated() {
    for case in CASES {
        let plugin = Plugin::find(case.id).unwrap();
        let (dir, file) = server_with(case);
        let install = installed(plugin, dir.path()).unwrap_or_else(|| panic!("{}", case.jar));
        assert_eq!(install.settings(dir.path()), file, "{}", case.id);
        assert!(
            has_local_data(plugin, dir.path(), &file),
            "{}: local data",
            case.jar
        );

        write_settings(
            plugin,
            DbEngine::Mariadb,
            dir.path(),
            &file,
            &connection(),
            |_| true,
        )
        .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        for (key, want) in case.expect {
            assert_eq!(parsed(&text, key), *want, "{}: {key}\n{text}", case.jar);
        }
        assert!(text.contains(case.comment), "{}: comment\n{text}", case.jar);
        assert!(
            !has_local_data(plugin, dir.path(), &file),
            "{}: still local",
            case.jar
        );
        // Its own data stays where it was.
        assert!(file.parent().unwrap().join(case.data).exists());

        // A new password changes the password's line and nothing else.
        let mut c = connection();
        c.password = "Rotated42".into();
        write_settings(plugin, DbEngine::Mariadb, dir.path(), &file, &c, |_| true).unwrap();
        let rotated = std::fs::read_to_string(&file).unwrap();
        let changed: Vec<(&str, &str)> = text
            .lines()
            .zip(rotated.lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(changed.len(), 1, "{}: {changed:?}", case.jar);
        assert!(changed[0].1.contains("'Rotated42'"), "{}", case.jar);
        assert_eq!(text.lines().count(), rotated.lines().count());
        // Twice is the same as once.
        write_settings(plugin, DbEngine::Mariadb, dir.path(), &file, &c, |_| true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), rotated);
    }
}

#[test]
fn plugin_files_are_found_in_any_case_and_jars_as_words() {
    assert!(jar_matches("CMI-9.7.14.3.jar", "cmi"));
    assert!(!jar_matches("CMILib1.5.2.0.jar", "cmi"));
    assert!(jar_matches("Plan-5.6-build-2965.jar", "plan"));
    assert!(!jar_matches("Airplane.jar", "plan"));
    assert!(!jar_matches("LiteBans.zip", "litebans"));
    assert!(jar_matches(
        "LuckPerms-Velocity-5.4.141.jar",
        "luckperms-velocity"
    ));

    // CMILib alone isn't CMI.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
    std::fs::write(dir.path().join("plugins/CMILib1.5.2.0.jar"), "").unwrap();
    assert!(installed(Plugin::find("cmi").unwrap(), dir.path()).is_none());

    // Velocity keeps LiteBans in plugins/litebans.
    let (dir, _) = server_with(&CASES[2]);
    let plugins = dir.path().join("plugins");
    std::fs::rename(plugins.join("LiteBans"), plugins.join("lb")).unwrap();
    std::fs::rename(plugins.join("lb"), plugins.join("litebans")).unwrap();
    let install = installed(Plugin::find("litebans").unwrap(), dir.path()).unwrap();
    let file = install.settings(dir.path());
    assert!(file.is_file(), "{}", file.display());
    assert!(has_local_data(
        Plugin::find("litebans").unwrap(),
        dir.path(),
        &file
    ));

    // Older CMI keeps dataBaseInfo.yml in its own folder.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("plugins/CMI")).unwrap();
    std::fs::write(dir.path().join("plugins/CMI-9.0.jar"), "").unwrap();
    std::fs::write(dir.path().join("plugins/CMI/dataBaseInfo.yml"), CMI).unwrap();
    let install = installed(Plugin::find("cmi").unwrap(), dir.path()).unwrap();
    assert!(
        install
            .settings(dir.path())
            .ends_with("plugins/CMI/dataBaseInfo.yml")
    );
}

#[test]
fn coreprotect_before_25_keeps_data_by_use_mysql() {
    let cp = Plugin::find("coreprotect").unwrap();
    assert_eq!(storage(cp, Some(COREPROTECT_24)), "false");
    assert_eq!(storage(cp, Some(COREPROTECT_25)), "duckdb");
    let mysql = COREPROTECT_24.replace("use-mysql: false", "use-mysql: true");
    assert_eq!(storage(cp, Some(&mysql)), "true");
    // 25 decides by database-type, whatever use-mysql says.
    let both = format!("{COREPROTECT_25}use-mysql: true\n");
    assert_eq!(storage(cp, Some(&both)), "duckdb");
}

#[test]
fn advancedban_writes_mysql_yml_when_it_has_one() {
    let ab = Plugin::find("advancedban").unwrap();
    let (dir, file) = server_with(&CASES[4]);
    let old = "MySQL:\n  IP: localhost\n  DB-Name: bans\n  Username: root\n  Password: ''\n  Port: 3306\n";
    let mysql = file.with_file_name("MySQL.yml");
    std::fs::write(&mysql, old).unwrap();
    write_settings(
        ab,
        DbEngine::Mariadb,
        dir.path(),
        &file,
        &connection(),
        |_| true,
    )
    .unwrap();
    let config = std::fs::read_to_string(&file).unwrap();
    let mysql = std::fs::read_to_string(&mysql).unwrap();
    assert_eq!(parsed(&config, "UseMySQL"), "true");
    // config.yml's own MySQL section is left alone: AdvancedBan reads MySQL.yml's.
    assert_eq!(parsed(&config, "MySQL.Password"), "superSecret");
    assert_eq!(parsed(&mysql, "MySQL.Password"), "s3cret'pw");
    assert_eq!(parsed(&mysql, "MySQL.Port"), "13306");
    assert_eq!(parsed(&mysql, "MySQL.DB-Name"), "survival_luckperms");
    drop(dir);
}

#[test]
fn deeper_keys_are_found_and_added() {
    assert_eq!(
        yaml_value(PLAN, "Database.MySQL.Max_Lifetime.Unit").as_deref(),
        Some("MINUTES")
    );
    assert_eq!(yaml_value(PLAN, "Database.Type").as_deref(), Some("SQLite"));
    // Webserver.Port isn't Database.MySQL.Port.
    assert_eq!(yaml_value(PLAN, "Webserver.Port").as_deref(), Some("8804"));
    assert_eq!(yaml_value(PLAN, "Database.Nope"), None);
    let out = set_yaml(PLAN, "Database.MySQL.Pool.Size", "4");
    assert_eq!(parsed(&out, "Database.MySQL.Pool.Size"), "4");
    assert_eq!(parsed(&out, "Database.MySQL.Max_Lifetime.Time"), "25");
    assert!(out.contains("      Unit: MINUTES\n    Pool:\n      Size: '4'\n# ---"));
    assert_eq!(
        set_yaml("a: 1\n", "b.c.d", "x"),
        "a: 1\nb:\n  c:\n    d: 'x'\n"
    );
}

fn switch_of<'a>(plugin: &'a Plugin, root: &Path, file: &Path, install: &'a Install) -> Switch<'a> {
    Switch {
        plugin,
        install,
        root: root.to_path_buf(),
        file: file.to_path_buf(),
        label: "stats".into(),
        engine: DbEngine::Mariadb,
        connection: connection(),
        start_empty: false,
        waits: waits(),
    }
}

#[tokio::test]
async fn data_raptr_cant_move_needs_start_empty_and_stays() {
    let cp = Plugin::find("coreprotect").unwrap();
    let (dir, file) = server_with(&CASES[0]);
    let install = installed(cp, dir.path()).unwrap();
    let fake = Fake::new(file.clone(), ServerState::Offline);
    let mut s = switch_of(cp, dir.path(), &file, install);
    let (calls, record) = recorder();
    let e = switch(&fake, &s, &record).await.unwrap_err().to_string();
    assert!(
        e.contains("can't move") && e.contains("docs/database-migration.md"),
        "{e}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), COREPROTECT_24);
    assert!(calls.lock().unwrap().is_empty());

    s.start_empty = true;
    let said = switch(&fake, &s, &record).await.unwrap();
    assert!(
        said.contains("from the server's next start") && said.contains("old data stays"),
        "{said}"
    );
    assert!(fake.commands.lock().unwrap().is_empty());
    assert!(file.with_file_name("database.db").exists());
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(parsed(&text, "use-mysql"), "true");
}

#[tokio::test]
async fn plan_moves_its_data_with_its_own_command_before_switching() {
    let plan = Plugin::find("plan").unwrap();
    let (dir, file) = server_with(&CASES[3]);
    let install = installed(plan, dir.path()).unwrap();
    let mut fake = Fake::new(file.clone(), ServerState::Running);
    fake.import_says = "\u{1b}[0;32;1m> Success!\u{1b}[m";
    let (calls, record) = recorder();
    let said = switch(&fake, &switch_of(plan, dir.path(), &file, install), record)
        .await
        .unwrap();
    assert!(
        said.starts_with("Plan now uses the stats database"),
        "{said}"
    );
    assert_eq!(
        *fake.commands.lock().unwrap(),
        ["plan db move sqlite mysql", "plan accept"]
    );
    // The move ran with the database's details in, but still on SQLite.
    assert_eq!(
        fake.import_saw.lock().unwrap().as_deref(),
        Some("SQLite 127.0.0.1")
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(parsed(&text, "Database.Type"), "MySQL");
    assert_eq!(fake.state_now(), ServerState::Running);
    assert_eq!(*calls.lock().unwrap(), [true]);
    assert!(file.with_file_name("database.db").exists());
    assert!(
        fake.said
            .lock()
            .unwrap()
            .iter()
            .all(|s| !s.contains("s3cret"))
    );
}

#[tokio::test]
async fn a_failed_plan_move_changes_nothing() {
    let plan = Plugin::find("plan").unwrap();
    let (dir, file) = server_with(&CASES[3]);
    let install = installed(plan, dir.path()).unwrap();
    let mut fake = Fake::new(file.clone(), ServerState::Offline);
    fake.import_says = "> Something went wrong: Access denied for user";
    let (calls, record) = recorder();
    let e = switch(&fake, &switch_of(plan, dir.path(), &file, install), record)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("Access denied") && e.contains("Nothing was changed"),
        "{e}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), PLAN);
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(fake.state_now(), ServerState::Offline);
}

#[test]
fn a_switch_needs_the_plugins_own_settings_file() {
    let (_dir, core) = core_with_link(&[]);
    let file = core
        .inner
        .paths
        .server("s")
        .join("plugins/LuckPerms/config.yml");
    std::fs::remove_file(&file).unwrap();
    let e =
        core.block_on(core.use_database_for_plugin("s", "mariadb/s_luckperms", "luckperms", false));
    assert!(
        e.unwrap_err().to_string().contains("Start the server once"),
        "settings file"
    );
    assert!(!file.exists());
}

#[test]
fn ai_tools_see_linked_passwords_hidden() {
    use base64::Engine;
    let (_dir, core) = core_with_link(&["luckperms"]);
    let paths = &core.inner.paths;
    super::super::secrets::set(
        paths,
        &super::super::dumps::password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    super::super::secrets::set(
        paths,
        &super::super::dumps::password_key("mariadb/s_other"),
        "OtherPass9",
    )
    .unwrap();
    let text = "a: 'LpPass123'\nb: OtherPass9\nc: LpPass123\n";
    std::fs::write(paths.server("s").join("x.yml"), text).unwrap();

    let read = core.read_file("s", "x.yml", false).unwrap();
    let hidden = core.hide_database_passwords("s", read).unwrap().content;
    assert_eq!(
        hidden,
        "a: '‹password hidden›'\nb: ‹password hidden›\nc: ‹password hidden›\n"
    );
    let read = core.read_file("s", "x.yml", true).unwrap();
    let hidden64 = core.hide_database_passwords("s", read).unwrap().content;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(hidden64)
        .unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), hidden);

    // Written back with the markers where they were, the passwords come back.
    let edited = hidden.replace("c:", "d:");
    assert_eq!(
        core.restore_database_passwords("s", "x.yml", &edited)
            .unwrap(),
        text.replace("c:", "d:")
    );
    // One marker too many can't be told apart.
    let e = core
        .restore_database_passwords("s", "x.yml", &format!("{hidden}e: ‹password hidden›\n"))
        .unwrap_err();
    assert!(e.to_string().contains("Keep each one"), "{e}");
    // With one password in the file, every marker is that one.
    std::fs::write(paths.server("s").join("y.yml"), "p: LpPass123\n").unwrap();
    assert_eq!(
        core.restore_database_passwords(
            "s",
            "y.yml",
            "p: ‹password hidden›\nq: ‹password hidden›\n"
        )
        .unwrap(),
        "p: LpPass123\nq: LpPass123\n"
    );
    // A server with no linked databases reads as it is.
    let plain = crate::storage::files::FileRead {
        content: "LpPass123".into(),
        size: 9,
        modified: None,
        binary: false,
        base64: false,
    };
    assert_eq!(
        core.hide_database_passwords("t", plain).unwrap().content,
        "LpPass123"
    );
}

/// Base64 reads have the passwords hidden in the bytes (the rest kept as it is, even
/// when it isn't UTF-8), and an archive that holds one, or can't be looked into, isn't
/// read at all; nor packed by an AI tool.
#[test]
fn ai_tools_cant_read_passwords_through_archives() {
    use base64::Engine;
    use std::io::Write;
    let engine = base64::engine::general_purpose::STANDARD;
    let (_dir, core) = core_with_link(&["luckperms"]);
    let paths = &core.inner.paths;
    super::super::secrets::set(
        paths,
        &super::super::dumps::password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    let folder = paths.server("s");
    let read64 = |rel: &str| {
        let read = core.read_file("s", rel, true).unwrap();
        core.hide_database_passwords("s", read)
            .map(|r| engine.decode(r.content).unwrap())
    };

    // Not UTF-8: only the password changes.
    let mut raw = vec![0xff, 0xfe, 0x00];
    raw.extend_from_slice(b"pw=LpPass123;");
    raw.push(0x80);
    std::fs::write(folder.join("raw.bin"), &raw).unwrap();
    let mut want = vec![0xff, 0xfe, 0x00];
    want.extend_from_slice("pw=‹password hidden›;".as_bytes());
    want.push(0x80);
    assert_eq!(read64("raw.bin").unwrap(), want);

    // A zip or gzip holding it is refused; one without it reads as it is.
    let zip_of = |text: &str| {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("config.yml", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    };
    let gz_of = |bytes: &[u8]| {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(bytes).unwrap();
        gz.finish().unwrap()
    };
    std::fs::write(folder.join("a.zip"), zip_of("password: LpPass123\n")).unwrap();
    std::fs::write(folder.join("b.zip"), zip_of("password: other\n")).unwrap();
    std::fs::write(folder.join("c.tar.gz"), gz_of(b"x password: LpPass123")).unwrap();
    // A zip in a gzip.
    std::fs::write(folder.join("d.gz"), gz_of(&zip_of("password: LpPass123\n"))).unwrap();
    std::fs::write(folder.join("e.gz"), gz_of(b"nothing")).unwrap();
    std::fs::write(folder.join("f.bz2"), b"BZh91AY&SY...").unwrap();
    for refused in ["a.zip", "c.tar.gz", "d.gz", "f.bz2"] {
        let e = read64(refused).unwrap_err().to_string();
        assert!(e.contains("archive holds"), "{refused}: {e}");
    }
    assert_eq!(read64("b.zip").unwrap(), zip_of("password: other\n"));
    assert_eq!(read64("e.gz").unwrap(), gz_of(b"nothing"));
    // Another server's (no linked databases) archives read as they are.
    let plain = crate::storage::files::FileRead {
        content: engine.encode(zip_of("password: LpPass123\n")),
        size: 0,
        modified: None,
        binary: true,
        base64: true,
    };
    assert!(core.hide_database_passwords("t", plain).is_ok());

    // Packing: refused when a file in it holds the password (deep in a folder too), or
    // is an archive that does; fine otherwise.
    std::fs::create_dir_all(folder.join("plugins/X/deep")).unwrap();
    std::fs::write(folder.join("plugins/X/deep/c.yml"), "p: LpPass123").unwrap();
    std::fs::write(folder.join("plugins/X/ok.yml"), "p: other").unwrap();
    let pack = |dir: &str, names: &[&str]| {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        core.refuse_packing_database_passwords("s", dir, &names)
    };
    let e = pack("", &["plugins"]).unwrap_err().to_string();
    assert!(e.contains("plugins/X/deep/c.yml"), "{e}");
    assert!(pack("plugins/X", &["ok.yml"]).is_ok());
    assert!(pack("", &["a.zip"]).is_err());
    assert!(pack("", &["b.zip", "e.gz"]).is_ok());
    assert!(pack("", &["../x"]).is_err());
    // A password split across the pieces a big file is read in is still found.
    let mut big = vec![b'a'; 1024 * 1024 - 4];
    big.extend_from_slice(b"LpPass123");
    std::fs::write(folder.join("big.log"), &big).unwrap();
    assert!(pack("", &["big.log"]).is_err());
}

/// Moving a plugin's data replaces what's in the database: never into one another
/// server uses too (refused before anything starts or changes).
#[test]
fn data_is_never_moved_into_a_shared_database() {
    let (_dir, core) = core_with_link(&[]);
    let paths = core.inner.paths.clone();
    core.inner
        .dbs
        .modify(&paths, |s| {
            s.hosts.push(crate::databases::DbHost {
                created: String::new(),
                ..crate::databases::DbHost::test()
            });
            s.databases.push(crate::databases::Database {
                id: "mariadb/s_luckperms".into(),
                host: "mariadb".into(),
                name: "s_luckperms".into(),
                user: "s_luckperms".into(),
                created: String::new(),
            });
            s.links.push(super::super::Link {
                database: "mariadb/s_luckperms".into(),
                server: "t".into(),
                label: "luckperms".into(),
                plugins: Vec::new(),
            });
            Ok(())
        })
        .unwrap();
    super::super::secrets::set(
        &paths,
        &super::super::dumps::password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    let folder = paths.server("s").join("plugins/LuckPerms");
    std::fs::write(folder.join("luckperms-h2-v2.mv.db"), "data").unwrap();
    let e = core
        .block_on(core.use_database_for_plugin("s", "mariadb/s_luckperms", "luckperms", false))
        .unwrap_err()
        .to_string();
    assert!(e.contains("used by t too") && e.contains("replace"), "{e}");
    assert_eq!(
        std::fs::read_to_string(folder.join("config.yml")).unwrap(),
        LUCKPERMS
    );
}

#[test]
fn each_engine_gets_its_own_driver() {
    let mut pg = connection();
    pg.port = 15432;
    let lp = |engine, c: &Connection| {
        let out = settings_text(luckperms(), engine, Some(LUCKPERMS), c);
        let v: serde_norway::Value = serde_norway::from_str(&out).unwrap();
        (
            v["storage-method"].as_str().unwrap().to_string(),
            v["data"]["address"].as_str().unwrap().to_string(),
        )
    };
    assert_eq!(lp(DbEngine::Mariadb, &connection()).0, "MariaDB");
    assert_eq!(lp(DbEngine::Mysql, &connection()).0, "MySQL");
    assert_eq!(
        lp(DbEngine::Postgres, &pg),
        ("PostgreSQL".to_string(), "127.0.0.1:15432".to_string())
    );
    // Switching engines rewrites the driver, and twice is the same as once.
    let mysql = settings_text(luckperms(), DbEngine::Mysql, Some(LUCKPERMS), &connection());
    let back = settings_text(luckperms(), DbEngine::Mariadb, Some(&mysql), &connection());
    assert_eq!(
        back,
        settings_text(
            luckperms(),
            DbEngine::Mariadb,
            Some(LUCKPERMS),
            &connection()
        )
    );

    let lb = Plugin::find("litebans").unwrap();
    for (engine, driver) in [
        (DbEngine::Mariadb, "MariaDB"),
        (DbEngine::Mysql, "MySQL"),
        (DbEngine::Postgres, "PostgreSQL"),
    ] {
        let out = settings_text(lb, engine, Some(LITEBANS), &pg);
        assert_eq!(parsed(&out, "sql.driver"), driver, "{engine:?}");
        assert_eq!(parsed(&out, "sql.address"), "127.0.0.1:15432");
    }

    // The MySQL-protocol ones write the same for MariaDB and MySQL, and nothing else.
    for id in ["coreprotect", "plan", "advancedban", "cmi"] {
        let plugin = Plugin::find(id).unwrap();
        assert_eq!(
            plugin.engines(),
            [DbEngine::Mariadb, DbEngine::Mysql],
            "{id}"
        );
        let keys = |e| {
            plugin
                .set(e)
                .iter()
                .map(|(k, _)| k.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(DbEngine::Mariadb), keys(DbEngine::Mysql), "{id}");
        assert!(plugin.set(DbEngine::Postgres).is_empty(), "{id}");
        assert!(!supports(id, DbEngine::Postgres) && supports(id, DbEngine::Mysql));
    }
    for id in ["luckperms", "litebans"] {
        assert!(supports(id, DbEngine::Postgres), "{id}");
    }
    assert_eq!(engines_in_words("litebans"), "MariaDB, MySQL or PostgreSQL");
    assert_eq!(
        engines_in_words("luckperms"),
        "MariaDB, MySQL, PostgreSQL or MongoDB"
    );
}

#[test]
fn a_mysql_database_is_used_for_a_plugin() {
    let (_dir, core) = core_with_link(&[]);
    let paths = core.inner.paths.clone();
    // The linked database's host is MySQL: LuckPerms gets its MySQL driver.
    core.inner
        .dbs
        .modify(&paths, |s| {
            s.hosts.push(crate::databases::DbHost {
                id: "mariadb".into(),
                name: "MySQL".into(),
                engine: DbEngine::Mysql,
                version: "8.4".into(),
                port: 14306,
                ..crate::databases::DbHost::test()
            });
            s.databases.push(crate::databases::Database {
                id: "mariadb/s_luckperms".into(),
                host: "mariadb".into(),
                name: "s_luckperms".into(),
                user: "s_luckperms".into(),
                created: String::new(),
            });
            Ok(())
        })
        .unwrap();
    super::super::secrets::set(
        &paths,
        &super::super::dumps::password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    let plugins = on_server(&core, "s").unwrap();
    let lp = plugins.iter().find(|p| p.id == "luckperms").unwrap();
    assert_eq!(
        lp.engines,
        [
            crate::protocol::DbEngine::Mariadb,
            crate::protocol::DbEngine::Mysql,
            crate::protocol::DbEngine::Postgres,
            crate::protocol::DbEngine::Mongodb
        ]
    );
    let folder = core.inner.paths.server("s");
    let settings = folder.join("plugins/LuckPerms/config.yml");
    connect(&core.inner, "s", "mariadb/s_luckperms", "luckperms").unwrap();
    let text = std::fs::read_to_string(&settings).unwrap();
    assert_eq!(parsed(&text, "storage-method"), "MySQL");
    assert_eq!(parsed(&text, "data.address"), "127.0.0.1:14306");
    // CoreProtect would be refused on a Valkey one; on MySQL it's welcome.
    assert!(supports("coreprotect", DbEngine::Mysql));
}

#[test]
fn templates_keep_the_engines_driver() {
    let mysql = settings_text(luckperms(), DbEngine::Mysql, Some(LUCKPERMS), &connection());
    let t = templated(
        "luckperms",
        DbEngine::Mysql,
        "plugins/LuckPerms/config.yml",
        &mysql,
        "lp",
    )
    .unwrap();
    assert_eq!(parsed(&t, "storage-method"), "MySQL");
    assert_eq!(parsed(&t, "data.password"), "{{db.lp.password}}");
}

#[test]
fn luckperms_takes_a_mongodb_database_and_no_other_plugin_does() {
    let (_dir, core) = core_with_link(&[]);
    let paths = core.inner.paths.clone();
    core.inner
        .dbs
        .modify(&paths, |s| {
            s.hosts.push(crate::databases::DbHost {
                id: "mariadb".into(),
                name: "MongoDB".into(),
                engine: DbEngine::Mongodb,
                version: "8.0".into(),
                port: 19017,
                ..crate::databases::DbHost::test()
            });
            s.databases.push(crate::databases::Database {
                id: "mariadb/s_luckperms".into(),
                host: "mariadb".into(),
                name: "s_luckperms".into(),
                user: "s_luckperms".into(),
                created: String::new(),
            });
            Ok(())
        })
        .unwrap();
    super::super::secrets::set(
        &paths,
        &super::super::dumps::password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    let folder = core.inner.paths.server("s");
    let settings = folder.join("plugins/LuckPerms/config.yml");
    connect(&core.inner, "s", "mariadb/s_luckperms", "luckperms").unwrap();
    let text = std::fs::read_to_string(&settings).unwrap();
    assert_eq!(parsed(&text, "storage-method"), "MongoDB");
    assert_eq!(parsed(&text, "data.address"), "127.0.0.1:19017");
    assert_eq!(parsed(&text, "data.database"), "s_luckperms");
    for p in catalog().iter().filter(|p| p.id != "luckperms") {
        assert!(!supports(&p.id, DbEngine::Mongodb), "{}", p.id);
    }
    // Saved as a blueprint, it keeps its MongoDB storage.
    let t = templated(
        "luckperms",
        DbEngine::Mongodb,
        "plugins/LuckPerms/config.yml",
        &text,
        "lp",
    )
    .unwrap();
    assert_eq!(parsed(&t, "storage-method"), "MongoDB");
    assert_eq!(parsed(&t, "data.password"), "{{db.lp.password}}");
}

/// "Use for LuckPerms" reads and writes the plugin's settings only inside the server's
/// folder: a plugin folder (or settings file) the server made a link to somewhere else
/// is refused, and nothing there is read or changed.
#[cfg(unix)]
#[test]
fn plugin_settings_behind_a_link_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("server");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(root.join("plugins")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(root.join("plugins/LuckPerms-Bukkit-5.4.141.jar"), "").unwrap();
    std::fs::write(outside.join("config.yml"), LUCKPERMS).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("plugins/LuckPerms")).unwrap();
    let install = installed(luckperms(), &root).unwrap();
    let file = install.settings(&root);
    assert!(
        write_settings(
            luckperms(),
            DbEngine::Mariadb,
            &root,
            &file,
            &connection(),
            |_| true
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("config.yml")).unwrap(),
        LUCKPERMS
    );
    // A settings file that's a link out is refused too.
    std::fs::remove_file(root.join("plugins/LuckPerms")).unwrap();
    std::fs::create_dir_all(root.join("plugins/LuckPerms")).unwrap();
    std::os::unix::fs::symlink(outside.join("config.yml"), &file).unwrap();
    assert!(
        write_settings(
            luckperms(),
            DbEngine::Mariadb,
            &root,
            &file,
            &connection(),
            |_| true
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("config.yml")).unwrap(),
        LUCKPERMS
    );
}

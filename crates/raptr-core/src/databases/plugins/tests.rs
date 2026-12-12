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
        assert_eq!(
            plugin.set().count(),
            plugin.set.len(),
            "{}: set is text",
            plugin.id
        );
        for (key, value) in plugin.set() {
            assert!(
                key.matches('.').count() <= 1,
                "{}: {key} is too deep",
                plugin.id
            );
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
        if let Some(m) = &plugin.r#move {
            assert!(!m.exported.is_empty() && !m.imported.is_empty());
        }
    }
}

#[test]
fn writes_luckperms_settings_keeping_the_rest() {
    let out = settings_text(luckperms(), Some(LUCKPERMS), &connection());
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
    assert_eq!(settings_text(luckperms(), Some(&out), &connection()), out);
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
    let fresh = settings_text(luckperms(), None, &connection());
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

    let file = folder.join(&install.file);
    assert!(!has_local_data(luckperms(), &file));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file.with_file_name("luckperms-h2-v2.mv.db"), "x").unwrap();
    // No config yet: H2 is the default.
    assert!(has_local_data(luckperms(), &file));
    std::fs::write(&file, LUCKPERMS).unwrap();
    assert!(has_local_data(luckperms(), &file));
    std::fs::write(
        &file,
        LUCKPERMS.replace("storage-method: h2", "storage-method: MariaDB"),
    )
    .unwrap();
    assert!(!has_local_data(luckperms(), &file));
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
        if command == "lp export raptr-move.json.gz" && self.exports {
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

fn switch_for<'a>(file: &Path, install: &'a Install) -> Switch<'a> {
    Switch {
        plugin: luckperms(),
        install,
        file: file.to_path_buf(),
        label: "luckperms".into(),
        connection: connection(),
        waits: Waits {
            start: Duration::from_secs(5),
            export: Duration::from_millis(300),
            import: Duration::from_millis(300),
            file: Duration::from_millis(300),
        },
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
    let said = switch(&fake, &switch_for(&file, install), record)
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
    let said = switch(&fake, &switch_for(&file, install), record)
        .await
        .unwrap();
    assert!(
        said.starts_with("LuckPerms now uses the luckperms database"),
        "{said}"
    );
    assert_eq!(
        *fake.commands.lock().unwrap(),
        [
            "lp export raptr-move.json.gz",
            "lp import raptr-move.json.gz"
        ]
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
    switch(&fake, &switch_for(&file, install), record)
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
    let e = switch(&fake, &switch_for(&file, install), record)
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
    let e = switch(&fake, &switch_for(&file, install), record)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("didn't export") && e.contains("Nothing was changed"),
        "{e}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), LUCKPERMS);
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(fake.state_now(), ServerState::Offline);
}

/// A core with one server (`s`) linked to `mariadb/s_luckperms` (with `plugins`) and
/// to `mariadb/s_other`, and LuckPerms installed on it.
fn core_with_link(plugins: &[&str]) -> (tempfile::TempDir, Core) {
    use crate::storage::paths::Paths;
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let config = crate::ServerConfig {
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
    let e = core.block_on(core.use_database_for_plugin("s", "mariadb/nope", "luckperms"));
    assert!(e.unwrap_err().to_string().contains("Link the database"));
    let e = core.block_on(core.use_database_for_plugin("s", "mariadb/s_luckperms", "nope"));
    assert!(e.unwrap_err().to_string().contains("can't set up"));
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

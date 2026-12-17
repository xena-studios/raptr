//! "Use for a plugin" against real plugins on a real Paper server (decision 0010): Raptr
//! runs Paper in a container, the plugins make their own settings and data on a first
//! start, and then Raptr connects each to a MariaDB, MySQL, PostgreSQL or MongoDB database
//! through the same code path as the Databases tab (moving LuckPerms' and Plan's data
//! across with their own commands), starts the server, and the test reads the console
//! and the database to see each plugin connected and made its tables.
//!
//! Slow (a Minecraft server's first start, plugins fetching their drivers) and it needs
//! the internet, so it runs only with both `RAPTR_DOCKER_TESTS=1` and
//! `RAPTR_PLUGIN_TESTS=1`. The jars are pinned by SHA-256 and kept between runs in
//! Cargo's test folder. Minecraft's EULA is accepted in the test's own server folder
//! only. Everything it makes in the container engine is removed at the end.
//!
//! The free plugins are verified live: LuckPerms, CoreProtect, Plan and AdvancedBan.
//! LiteBans and CMI are paid, so they can't be downloaded here: their settings are
//! checked against their documentation only (`plugins/tests.rs`).

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use raptr_core::databases::{DbEngine, host};
use raptr_core::model::BackendKind;
use raptr_core::storage::paths::Paths;
use raptr_core::storage::store;
use raptr_core::{Core, Event, Installed, ServerConfig, ServerState};
use sha2::{Digest as _, Sha256};

/// A jar the test downloads, pinned by its SHA-256. All released before 2026-11-28.
struct Jar {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
}

/// Paper 26.2 build 135 (2026-10-25), the newest Minecraft CoreProtect CE 24.1 runs on.
const PAPER: Jar = Jar {
    file: "paper-26.2-135.jar",
    url: "https://fill-data.papermc.io/v1/objects/ef3dbc68b013deafdbbee3bebf1ba351671ebcda94a8f136809b7532d5ba2fe1/paper-26.2-135.jar",
    sha256: "ef3dbc68b013deafdbbee3bebf1ba351671ebcda94a8f136809b7532d5ba2fe1",
};

const PLUGINS: [(&str, Jar); 4] = [
    (
        "luckperms",
        Jar {
            file: "LuckPerms-Bukkit-5.5.93.jar",
            url: "https://download.luckperms.net/1680/bukkit/loader/LuckPerms-Bukkit-5.5.93.jar",
            sha256: "3084c03798b6a994eb2b49ed80948fc6e2e7b17286876c150be629aa22ba7747",
        },
    ),
    (
        "coreprotect",
        Jar {
            file: "CoreProtect-CE-24.1.jar",
            url: "https://cdn.modrinth.com/data/Lu3KuzdV/versions/3sehX6Sg/CoreProtect-CE-24.1.jar",
            sha256: "a2acef7c06ef201355cef07d591a6055dfed358ad768faaaaaf4e276865ecc97",
        },
    ),
    (
        "plan",
        Jar {
            file: "Plan-5.9-build-3904.jar",
            url: "https://github.com/plan-player-analytics/Plan/releases/download/5.9.3904/Plan-5.9-build-3904.jar",
            sha256: "f7d18cdf1f8000724dd766d95680c1f6d2f0f8e6acaf5c7c5753446692d907ff",
        },
    ),
    (
        "advancedban",
        Jar {
            file: "AdvancedBan-Bundle-2.3.0-RELEASE.jar",
            url: "https://github.com/DevLeoko/AdvancedBan/releases/download/v2.3.0/AdvancedBan-Bundle-2.3.0-RELEASE.jar",
            sha256: "7b4965adab8a8110e28fcc14603be7148273c2e543014d915ddf44a639031dd8",
        },
    ),
];

/// Java 25 in Pterodactyl's yolk (2026-11-22), whose entrypoint runs the egg's startup.
const JAVA_IMAGE: &str = "ghcr.io/pterodactyl/yolks:java_25@sha256:49181f05f6ad6de4009c287a44b3a34ff4759f638f120354a835622308f5da39";

/// Lines that mean a plugin didn't reach its database.
const FAILURES: [&str; 9] = [
    "Failed to init storage implementation",
    "Unable to connect to MySQL",
    "Failed enabling database-manager",
    "An unexpected error has occurred connecting to the database",
    "Public Key Retrieval is not allowed",
    "Access denied for user",
    "Communications link failure",
    "password authentication failed",
    "Error occurred while enabling",
];

fn wanted() -> bool {
    let on = |k: &str| std::env::var(k).as_deref() == Ok("1");
    if on("RAPTR_DOCKER_TESTS") && on("RAPTR_PLUGIN_TESTS") {
        return true;
    }
    panic!(
        "Set RAPTR_DOCKER_TESTS=1 and RAPTR_PLUGIN_TESTS=1 to run the real plugin tests (they need Docker)"
    );
}

fn docker(args: &[&str]) -> Output {
    Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs")
}

/// Removes this data folder's database containers, volumes and networks, and the
/// servers' containers, when dropped.
struct Cleanup {
    scope: String,
    servers: Vec<String>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for s in &self.servers {
            docker(&["rm", "-f", &format!("raptr-{s}")]);
        }
        let label = format!("label=raptr.data={}", self.scope);
        let ids = |args: &[&str]| -> Vec<String> {
            String::from_utf8_lossy(&docker(args).stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        };
        for c in ids(&["ps", "-aq", "--filter", &label]) {
            docker(&["rm", "-f", &c]);
        }
        for v in ids(&["volume", "ls", "-q", "--filter", &label]) {
            docker(&["volume", "rm", "-f", &v]);
        }
        for n in ids(&["network", "ls", "-q", "--filter", &label]) {
            docker(&["network", "rm", &n]);
        }
    }
}

/// The jar, downloaded once into Cargo's test folder and checked by its SHA-256. One
/// download at a time: the tests run side by side in one process and want the same
/// jars, and two of them writing and renaming one `.part` file lose it.
fn fetch(jar: &Jar) -> PathBuf {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("raptr-plugin-jars");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(jar.file);
    let sha = |p: &Path| hex::encode(Sha256::digest(std::fs::read(p).unwrap_or_default()));
    if path.is_file() && sha(&path) == jar.sha256 {
        return path;
    }
    let part = dir.join(format!("{}.{}.part", jar.file, std::process::id()));
    let out = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "-o"])
        .arg(&part)
        .arg(jar.url)
        .output()
        .expect("curl runs");
    assert!(
        out.status.success(),
        "couldn't download {}: {}",
        jar.url,
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sha(&part), jar.sha256, "{} isn't the pinned file", jar.url);
    std::fs::rename(&part, &path).unwrap();
    path
}

/// Every console line of every server, as (server, line).
type Console = Arc<Mutex<Vec<(String, String)>>>;

fn listen(core: &Core) -> Console {
    let console: Console = Arc::default();
    let into = console.clone();
    core.set_event_tap(Some(Arc::new(move |e: &Event| {
        if let Event::Console { id, line } = e {
            into.lock().unwrap().push((id.clone(), line.text.clone()));
        }
    })));
    console
}

fn lines_of(console: &Console, server: &str, from: usize) -> Vec<String> {
    console
        .lock()
        .unwrap()
        .iter()
        .filter(|(s, _)| s == server)
        .skip(from)
        .map(|(_, l)| l.clone())
        .collect()
}

fn count_of(console: &Console, server: &str) -> usize {
    lines_of(console, server, 0).len()
}

/// Waits for `want` (up to `limit`), failing with the console when the server crashes.
fn wait_state(core: &Core, console: &Console, id: &str, want: ServerState, limit: Duration) {
    let start = Instant::now();
    loop {
        let state = core.server(id).expect("the server is there").state;
        if state == want {
            return;
        }
        let tail = || lines_of(console, id, 0).join("\n");
        assert!(
            state != ServerState::Crashed,
            "{id} crashed waiting for {want:?}:\n{}",
            tail()
        );
        assert!(
            start.elapsed() < limit,
            "{id}: still {state:?}, not {want:?}:\n{}",
            tail()
        );
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Waits for a console line holding `text` after line `from`.
fn wait_line(console: &Console, id: &str, from: usize, text: &str, limit: Duration) {
    let start = Instant::now();
    while !lines_of(console, id, from).iter().any(|l| l.contains(text)) {
        assert!(
            start.elapsed() < limit,
            "{id}: no line with {text:?}:\n{}",
            lines_of(console, id, from).join("\n")
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A container server running Paper from `paper.jar`, its folder ready.
fn paper_server(paths: &Paths, id: &str) {
    let egg = paths.eggs().join("paper-test");
    std::fs::create_dir_all(&egg).unwrap();
    std::fs::write(
        egg.join("egg.yaml"),
        format!(
            "meta:\n  version: RPTR_v2\nname: Paper (test)\ndocker_images:\n  Java 25: {JAVA_IMAGE}\n\
             startup: java -Xms512M -Xmx1536M -Dterminal.jline=false -jar paper.jar --nogui\n\
             config:\n  startup:\n    done: ')! For help, type '\n  stop: stop\n"
        ),
    )
    .unwrap();
    let config = ServerConfig {
        extra: Default::default(),
        id: id.into(),
        name: id.into(),
        recipe: "paper-test".into(),
        version: String::new(),
        values: BTreeMap::from([("PORT".into(), common::free_port().to_string())]),
        eula_accepted: false,
        installed: Some(Installed::default()),
        auto_restart: false,
        upnp: false,
        backend: BackendKind::Docker,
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
    store::save(paths, &config).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        // Raptr's own settings are the new server's.
        if name == store::CONFIG_FILE {
            continue;
        }
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&path, &to.join(&name));
        } else {
            std::fs::copy(&path, to.join(&name)).unwrap();
        }
    }
}

/// A Paper server with the four plugins, started once so each made its settings and
/// keeps data in its own files (a LuckPerms group made too), then stopped.
fn first_start(core: &Core, console: &Console, paths: &Paths, id: &str) {
    let folder = paths.server(id);
    std::fs::create_dir_all(folder.join("plugins")).unwrap();
    std::fs::copy(fetch(&PAPER), folder.join("paper.jar")).unwrap();
    for (_, jar) in &PLUGINS {
        std::fs::copy(fetch(jar), folder.join("plugins").join(jar.file)).unwrap();
    }
    // For this test's own server only.
    std::fs::write(folder.join("eula.txt"), "eula=true\n").unwrap();
    std::fs::write(
        folder.join("server.properties"),
        "online-mode=false\nlevel-type=minecraft\\:flat\ngenerate-structures=false\n\
         view-distance=2\nsimulation-distance=2\nspawn-protection=0\nserver-port=25565\n",
    )
    .unwrap();
    core.start(id).unwrap();
    wait_state(
        core,
        console,
        id,
        ServerState::Running,
        Duration::from_secs(15 * 60),
    );
    let from = count_of(console, id);
    core.send_command(id, "lp creategroup raptrtest").unwrap();
    wait_line(console, id, from, "raptrtest", Duration::from_secs(60));
    core.stop(id).unwrap();
    wait_state(
        core,
        console,
        id,
        ServerState::Offline,
        Duration::from_secs(120),
    );
}

fn names(tables: &[raptr_core::protocol::DbTable]) -> Vec<String> {
    tables.iter().map(|t| t.name.to_lowercase()).collect()
}

fn first_value(core: &Core, id: &str, sql: &str) -> String {
    let out = core
        .block_on(core.query_database(id, sql, Default::default()))
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    out.results
        .iter()
        .find_map(|r| r.rows.first()?.first()?.clone())
        .unwrap_or_default()
}

/// Connects each plugin that works with `engine` to a database of its own on a copy of
/// the first-started server, starts it, and checks the console and the databases.
fn plugins_on(engine: DbEngine) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let template = format!("tpl-{}", engine.id());
    let id = format!("paper-{}", engine.id());
    paper_server(&paths, &template);
    paper_server(&paths, &id);
    let core = Core::new(paths.clone()).unwrap();
    let _cleanup = Cleanup {
        scope: host::scope(&paths),
        servers: vec![template.clone(), id.clone()],
    };
    let console = listen(&core);
    first_start(&core, &console, &paths, &template);
    copy_dir(&paths.server(&template), &paths.server(&id));

    // Each plugin has data in its own files now.
    let found = raptr_core::databases::plugins::on_server(&core, &id).unwrap();
    for (plugin, _) in &PLUGINS {
        let p = found.iter().find(|p| p.id == *plugin).unwrap();
        assert!(p.installed && p.has_local_data, "{p:?}");
    }

    let works = |plugin: &str| raptr_core::databases::plugins::supports(plugin, engine);
    let mut databases = BTreeMap::new();
    for (plugin, _) in &PLUGINS {
        let db = core
            .block_on(core.create_database_with(Some(engine), None, plugin, Some(id.clone())))
            .unwrap();
        databases.insert(*plugin, db.id);
    }
    // Those Raptr can't move first (they start empty), then Plan (connect first and its
    // own `plan db move`), then LuckPerms (`lp export`, switch, `lp import`).
    for plugin in ["coreprotect", "advancedban", "plan", "luckperms"] {
        let start_empty = matches!(plugin, "coreprotect" | "advancedban");
        let said = core.block_on(core.use_database_for_plugin(
            &id,
            &databases[plugin],
            plugin,
            start_empty,
        ));
        if works(plugin) {
            let said = said.unwrap_or_else(|e| {
                panic!(
                    "{plugin} on {engine:?}: {e}\n{}",
                    lines_of(&console, &id, 0).join("\n")
                )
            });
            eprintln!("{plugin} on {engine:?}: {said}");
        } else {
            let e = said.unwrap_err().to_string();
            assert!(e.contains("works with MariaDB"), "{plugin}: {e}");
        }
    }

    // A clean start on the databases.
    if core.server(&id).unwrap().state != ServerState::Offline {
        core.stop(&id).unwrap();
        wait_state(
            &core,
            &console,
            &id,
            ServerState::Offline,
            Duration::from_secs(120),
        );
    }
    let from = count_of(&console, &id);
    core.start(&id).unwrap();
    wait_state(
        &core,
        &console,
        &id,
        ServerState::Running,
        Duration::from_secs(10 * 60),
    );
    // Plan connects in the background.
    std::thread::sleep(Duration::from_secs(10));
    core.stop(&id).unwrap();
    wait_state(
        &core,
        &console,
        &id,
        ServerState::Offline,
        Duration::from_secs(120),
    );
    let run = lines_of(&console, &id, from);
    let text = run.join("\n");
    for failure in FAILURES {
        assert!(
            !text.contains(failure),
            "{engine:?}: {failure:?} in\n{text}"
        );
    }
    let provider = match engine {
        DbEngine::Mysql => "[MYSQL]",
        DbEngine::Postgres => "[POSTGRESQL]",
        DbEngine::Mongodb => "[MONGODB]",
        _ => "[MARIADB]",
    };
    assert!(
        text.contains(&format!("Loading storage provider... {provider}")),
        "{text}"
    );
    if works("coreprotect") {
        assert!(text.contains("Using MySQL for data storage"), "{text}");
        assert!(
            text.contains("MySQL-database connection established"),
            "{text}"
        );
    }

    // Each database holds its plugin's tables, and the moved data.
    let tables = |plugin: &str| {
        names(
            &core
                .block_on(core.database_tables(&databases[plugin], false))
                .unwrap(),
        )
    };
    let lp = tables("luckperms");
    if engine == DbEngine::Mongodb {
        // LuckPerms' collections (no prefix by default), the group moved in by its _id.
        for t in ["groups", "users", "uuid"] {
            assert!(lp.contains(&t.to_string()), "{engine:?}: {lp:?}");
        }
        let found = core
            .block_on(core.find_database_documents(
                &databases["luckperms"],
                "groups",
                raptr_core::databases::browse::FindOptions {
                    filter: Some("{\"_id\": \"raptrtest\"}".into()),
                    ..Default::default()
                },
            ))
            .unwrap();
        assert_eq!(
            found.documents.len(),
            1,
            "LuckPerms' group didn't move to MongoDB"
        );
    } else {
        for t in [
            "luckperms_groups",
            "luckperms_user_permissions",
            "luckperms_players",
        ] {
            assert!(lp.contains(&t.to_string()), "{engine:?}: {lp:?}");
        }
        let groups = first_value(
            &core,
            &databases["luckperms"],
            "SELECT COUNT(*) FROM luckperms_groups WHERE name = 'raptrtest'",
        );
        assert_eq!(groups, "1", "LuckPerms' group didn't move to {engine:?}");
    }
    if works("coreprotect") {
        let co = tables("coreprotect");
        for t in ["co_block", "co_user", "co_world"] {
            assert!(co.contains(&t.to_string()), "{engine:?}: {co:?}");
        }
        let ab = tables("advancedban");
        for t in ["punishments", "punishmenthistory"] {
            assert!(ab.contains(&t.to_string()), "{engine:?}: {ab:?}");
        }
        let plan = tables("plan");
        for t in ["plan_servers", "plan_users", "plan_sessions"] {
            assert!(plan.contains(&t.to_string()), "{engine:?}: {plan:?}");
        }
        // Moved from its SQLite file by `plan db move`.
        let servers = first_value(
            &core,
            &databases["plan"],
            "SELECT COUNT(*) FROM plan_servers",
        );
        assert!(servers.parse::<u32>().unwrap_or(0) >= 1, "{servers}");
        assert!(
            lines_of(&console, &id, 0)
                .iter()
                .any(|l| l.contains("Success!")),
            "Plan's move didn't say it worked"
        );
    } else {
        // Nothing of theirs on an engine they don't work with.
        for plugin in ["coreprotect", "advancedban", "plan"] {
            assert!(tables(plugin).is_empty(), "{plugin}");
        }
    }
}

#[test]
#[ignore = "needs Docker and plugin downloads: RAPTR_DOCKER_TESTS=1 RAPTR_PLUGIN_TESTS=1 cargo test -- --ignored"]
fn real_plugins_on_mariadb() {
    if wanted() {
        plugins_on(DbEngine::Mariadb);
    }
}

#[test]
#[ignore = "needs Docker and plugin downloads: RAPTR_DOCKER_TESTS=1 RAPTR_PLUGIN_TESTS=1 cargo test -- --ignored"]
fn real_plugins_on_mysql() {
    if wanted() {
        plugins_on(DbEngine::Mysql);
    }
}

#[test]
#[ignore = "needs Docker and plugin downloads: RAPTR_DOCKER_TESTS=1 RAPTR_PLUGIN_TESTS=1 cargo test -- --ignored"]
fn real_plugins_on_mongodb() {
    if wanted() {
        plugins_on(DbEngine::Mongodb);
    }
}

#[test]
#[ignore = "needs Docker and plugin downloads: RAPTR_DOCKER_TESTS=1 RAPTR_PLUGIN_TESTS=1 cargo test -- --ignored"]
fn real_plugins_on_postgres() {
    if wanted() {
        plugins_on(DbEngine::Postgres);
    }
}

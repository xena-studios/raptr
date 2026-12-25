use std::collections::BTreeSet;
use std::path::Path;

use super::apply::{self, ChangeKind, Options, State, Target, What};
use super::*;

mod templates;

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap()
}

const BLUEPRINT: &str = r#"
format = 1
name = "Test"

[layers.backend]
merge = [{ file = "config/backend/server.properties", into = "server.properties", create = true }]

[servers.game]
egg = "minecraft/paper"
version = "26.3"
layers = ["backend"]
files = { copy = "server/files", seed = [{ file = "maps/spawn.schem", into = "plugins/WorldEdit/schematics/" }], remove = ["old.txt"] }
plugins = ["core"]
secrets = ["DB_PASSWORD"]

[plugins.core]
path = "jars/Core.jar"
replaces = ["Core-*.jar"]

[secrets]
DB_PASSWORD = { ask = "The database password" }
"#;

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    std::fs::create_dir(r.join(".git")).unwrap();
    write(r, FILE, BLUEPRINT);
    write(
        r,
        "config/backend/server.properties",
        "view-distance=8\nmax-players=50\n",
    );
    write(
        r,
        "server/files/bukkit.yml",
        "spawn-limits:\n  monsters: 10\n",
    );
    write(
        r,
        "server/files/plugins/Core/config.yml.tmpl",
        "db: '${DB_PASSWORD}'\n",
    );
    write(r, "maps/spawn.schem", "schematic");
    write(r, "jars/Core.jar", "core v1");
    dir
}

async fn plan_for(
    loaded: &Loaded,
    folder: &Path,
    old: &State,
    take: &[&str],
) -> crate::Result<apply::Plan> {
    let values = |name: &str| (name == "DB_PASSWORD").then(|| "hunter2".to_string());
    let (plugin_dir, fit) = loaded.fit("game");
    apply::plan(
        &reqwest::Client::new(),
        &loaded.root,
        &loaded.blueprint,
        &loaded.lock,
        &Target {
            name: "game",
            folder,
            plugin_dir,
            fit,
        },
        old,
        &Options {
            cache: folder.parent().unwrap().join("cache"),
            github_token: None,
            commit: None,
            locked: false,
            dev: false,
            take: take.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>(),
            values: Some(&values),
            known: Default::default(),
        },
    )
    .await
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_blueprint_applies_resyncs_and_undoes() {
    let repo = repo();
    let loaded = Loaded::read(&find(repo.path()).unwrap()).unwrap();
    let server = tempfile::tempdir().unwrap();
    let folder = server.path().join("game");
    std::fs::create_dir_all(folder.join("plugins")).unwrap();
    write(
        &folder,
        "server.properties",
        "# made by the game\nmotd=Hi\nview-distance=10\n",
    );
    write(&folder, "old.txt", "by hand");
    write(&folder, "plugins/Core-0.9.jar", "old core");
    write(&folder, "world/level.dat", "the world");
    let rt = rt();

    // First sync.
    let plan = rt
        .block_on(plan_for(&loaded, &folder, &State::default(), &[]))
        .unwrap();
    let paths: Vec<(&str, ChangeKind)> = plan
        .changes
        .iter()
        .map(|c| (c.path.as_str(), c.change))
        .collect();
    assert!(
        paths.contains(&("server.properties", ChangeKind::Update)),
        "{paths:?}"
    );
    assert!(paths.contains(&("plugins/Core.jar", ChangeKind::Add)));
    assert!(paths.contains(&("plugins/Core/config.yml", ChangeKind::Add)));
    assert!(paths.contains(&("plugins/Core-0.9.jar", ChangeKind::Remove)));
    assert!(paths.contains(&("old.txt", ChangeKind::Remove)));
    let undo = server.path().join("undo1");
    apply::apply(&plan, &folder, Some(&undo)).unwrap();
    let state = plan.state.clone();

    assert_eq!(
        read(&folder, "server.properties"),
        "# made by the game\nmotd=Hi\nview-distance=8\nmax-players=50\n"
    );
    assert_eq!(
        read(&folder, "bukkit.yml"),
        "spawn-limits:\n  monsters: 10\n"
    );
    assert_eq!(read(&folder, "plugins/Core/config.yml"), "db: 'hunter2'\n");
    assert!(!folder.join("plugins/Core/config.yml.tmpl").exists());
    assert_eq!(
        read(&folder, "plugins/WorldEdit/schematics/spawn.schem"),
        "schematic"
    );
    assert_eq!(read(&folder, "plugins/Core.jar"), "core v1");
    assert!(!folder.join("plugins/Core-0.9.jar").exists());
    assert!(!folder.join("old.txt").exists());
    assert_eq!(read(&folder, "world/level.dat"), "the world");
    // Merged files and seeds belong to the server.
    assert!(!state.owned.contains_key("server.properties"));
    assert!(
        !state
            .owned
            .contains_key("plugins/WorldEdit/schematics/spawn.schem")
    );
    assert!(state.owned.contains_key("bukkit.yml"));

    // Nothing changed: nothing to do.
    let again = rt
        .block_on(plan_for(&loaded, &folder, &state, &[]))
        .unwrap();
    assert!(again.is_empty(), "{:?}", again.changes);

    // The server changes a synced file and a seed; the repo moves on.
    write(&folder, "bukkit.yml", "spawn-limits:\n  monsters: 70\n");
    write(
        &folder,
        "plugins/WorldEdit/schematics/spawn.schem",
        "edited in game",
    );
    write(
        repo.path(),
        "server/files/bukkit.yml",
        "spawn-limits:\n  monsters: 5\n",
    );
    write(repo.path(), "jars/Core.jar", "core v2");
    std::fs::remove_file(
        repo.path()
            .join("server/files/plugins/Core/config.yml.tmpl"),
    )
    .unwrap();
    let plan = rt
        .block_on(plan_for(&loaded, &folder, &state, &[]))
        .unwrap();
    let bukkit = plan
        .changes
        .iter()
        .find(|c| c.path == "bukkit.yml")
        .unwrap();
    assert_eq!(bukkit.change, ChangeKind::ChangedOnServer);
    assert!(
        plan.changes
            .iter()
            .any(|c| c.path == "plugins/Core.jar" && c.change == ChangeKind::Update)
    );
    // The template left the blueprint, and so do the files it made.
    assert!(
        plan.changes
            .iter()
            .any(|c| c.path == "plugins/Core/config.yml" && c.change == ChangeKind::Remove)
    );
    let undo2 = server.path().join("undo2");
    apply::apply(&plan, &folder, Some(&undo2)).unwrap();
    assert_eq!(
        read(&folder, "bukkit.yml"),
        "spawn-limits:\n  monsters: 70\n"
    );
    assert_eq!(
        read(&folder, "plugins/WorldEdit/schematics/spawn.schem"),
        "edited in game"
    );
    assert_eq!(read(&folder, "plugins/Core.jar"), "core v2");
    assert!(!folder.join("plugins/Core/config.yml").exists());

    // Still flagged next time; taking the blueprint's replaces it.
    let plan = rt
        .block_on(plan_for(&loaded, &folder, &plan.state, &["bukkit.yml"]))
        .unwrap();
    assert!(
        plan.changes
            .iter()
            .any(|c| c.path == "bukkit.yml" && c.change == ChangeKind::Update)
    );
    apply::apply(&plan, &folder, None).unwrap();
    assert_eq!(
        read(&folder, "bukkit.yml"),
        "spawn-limits:\n  monsters: 5\n"
    );

    // Undo the second sync: v1 and the template's file are back.
    apply::undo(&folder, &undo2).unwrap();
    assert_eq!(read(&folder, "plugins/Core.jar"), "core v1");
    assert_eq!(read(&folder, "plugins/Core/config.yml"), "db: 'hunter2'\n");
    // Undo the first: as it was before any sync.
    apply::undo(&folder, &undo).unwrap();
    assert_eq!(read(&folder, "plugins/Core-0.9.jar"), "old core");
    assert_eq!(read(&folder, "old.txt"), "by hand");
    assert!(!folder.join("plugins/Core.jar").exists());
    assert_eq!(
        read(&folder, "server.properties"),
        "# made by the game\nmotd=Hi\nview-distance=10\n"
    );
}

#[test]
fn missing_values_are_all_named() {
    let repo = repo();
    write(
        repo.path(),
        "server/files/a.yml.tmpl",
        "${TOKEN} ${DB_PASSWORD}",
    );
    let loaded = Loaded::read(&find(repo.path()).unwrap()).unwrap();
    let server = tempfile::tempdir().unwrap();
    let folder = server.path().join("game");
    std::fs::create_dir_all(&folder).unwrap();
    let none = |_: &str| None;
    let (plugin_dir, fit) = loaded.fit("game");
    let err = rt()
        .block_on(apply::plan(
            &reqwest::Client::new(),
            &loaded.root,
            &loaded.blueprint,
            &loaded.lock,
            &Target {
                name: "game",
                folder: &folder,
                plugin_dir,
                fit,
            },
            &State::default(),
            &Options {
                cache: server.path().join("cache"),
                github_token: None,
                commit: None,
                locked: false,
                dev: false,
                take: BTreeSet::new(),
                values: Some(&none),
                known: Default::default(),
            },
        ))
        .unwrap_err()
        .to_string();
    assert!(err.contains("DB_PASSWORD (for "), "{err}");
    assert!(err.contains("TOKEN (for a.yml.tmpl)"), "{err}");
}

#[test]
fn checks_name_every_problem() {
    let dir = tempfile::tempdir().unwrap();
    let text = r#"
format = 2
[servers.Game]
egg = "minecraft/nope"
layers = ["missing"]
plugins = ["x", "y"]
secrets = ["NOPE"]
after = ["Game", "other"]
files = { copy = "../outside", merge = [{ file = "a.conf", into = "a.conf" }], remove = ["raptr.toml"] }
java = { heap = "lots" }

[plugins.x]
modrinth = "a"
url = "https://b"

[plugins.y]
github = "nope"
release = "server"
"#;
    let b = Blueprint::parse(text).unwrap();
    let problems: Vec<String> = b
        .check(dir.path(), egg_exists)
        .iter()
        .map(|p| p.to_string())
        .collect();
    let has = |needle: &str| {
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "no {needle:?} in {problems:#?}"
        );
    };
    has("format: is 2");
    has("servers.Game: names use lowercase");
    has("isn't an egg in Raptr's library");
    has("\"missing\" isn't one of the [layers]");
    has("\"NOPE\" isn't one of the [secrets]");
    has("can't be after itself");
    has("\"other\" isn't one of the servers");
    has("must be a path inside the repo");
    has("\"a.conf\" isn't in the repo");
    has("can't tell \"a.conf\"'s format");
    has("raptr.toml is Raptr's own settings");
    has("isn't a share");
    has("more than one of modrinth");
    has("should be \"owner/name\"");
    has("a release needs `asset`");
}

#[test]
fn databases_are_read_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let good = Blueprint::parse(
        r#"
format = 1
[databases.luckperms]
plugins = ["luckperms"]
[databases.stats]
engine = "mariadb"
[databases.plan]
engine = "postgres"
plugins = ["luckperms", "litebans"]
[databases.logs]
engine = "mysql"
plugins = ["coreprotect", "plan"]
[databases.cache]
engine = "valkey"
[servers.survival]
egg = "minecraft/paper"
databases = ["luckperms", "stats", "plan", "logs", "cache"]
"#,
    )
    .unwrap();
    assert!(good.check(dir.path(), egg_exists).is_empty());
    let lp = &good.databases["luckperms"];
    assert_eq!(lp.engine(), Some(crate::databases::DbEngine::Mariadb));
    assert_eq!(lp.plugins, ["luckperms"]);
    assert_eq!(
        good.servers["survival"].databases,
        ["luckperms", "stats", "plan", "logs", "cache"]
    );
    assert_eq!(
        good.databases["logs"].engine(),
        Some(crate::databases::DbEngine::Mysql)
    );
    assert_eq!(
        good.databases["plan"].engine(),
        Some(crate::databases::DbEngine::Postgres)
    );
    assert_eq!(
        good.databases["cache"].engine(),
        Some(crate::databases::DbEngine::Valkey)
    );

    let bad = Blueprint::parse(
        r#"
format = 1
[databases.Luck-Perms]
[databases.cache]
engine = "cassandra"
[databases.docs]
engine = "mongodb"
plugins = ["luckperms"]
[databases.bans]
engine = "mongodb"
plugins = ["litebans"]
[databases.redis]
engine = "valkey"
plugins = ["luckperms"]
[databases.blocks]
engine = "postgres"
plugins = ["coreprotect"]
[databases.lp]
plugins = ["nope", "luckperms", "luckperms"]
[servers.survival]
egg = "minecraft/paper"
databases = ["lp", "missing", "lp"]
"#,
    )
    .unwrap();
    let problems: Vec<String> = bad
        .check(dir.path(), egg_exists)
        .iter()
        .map(|p| p.to_string())
        .collect();
    let has = |needle: &str| {
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "no {needle:?} in {problems:#?}"
        );
    };
    has("databases.Luck-Perms: database names are like luckperms");
    has("databases.cache.engine: \"cassandra\" isn't an engine this Raptr runs");
    // LuckPerms takes MongoDB; other plugins don't.
    has(
        "databases.bans.plugins: LiteBans works with MariaDB, MySQL or PostgreSQL databases, not MongoDB",
    );
    assert!(
        !problems.iter().any(|p| p.contains("databases.docs")),
        "{problems:#?}"
    );
    has("databases.lp.plugins: Raptr can't set up \"nope\" for a database (it knows luckperms");
    has("databases.lp.plugins: \"luckperms\" is listed twice");
    has(
        "databases.redis.plugins: LuckPerms works with MariaDB, MySQL, PostgreSQL or MongoDB databases, not Valkey",
    );
    has(
        "databases.blocks.plugins: CoreProtect works with MariaDB or MySQL databases, not PostgreSQL",
    );
    has("servers.survival.databases: \"missing\" isn't one of the [databases]");
    has("servers.survival.databases: \"lp\" is listed twice");
    // An unknown key in a database says where.
    let err = Blueprint::parse("format = 1\n[databases.lp]\npassword = \"x\"\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("password") && err.contains("line 3"), "{err}");
}

/// A file that isn't a blueprint (or a broken one) is never quoted in the error: only
/// where the problem is, and what.
#[test]
fn parse_errors_say_where_without_quoting_the_file() {
    let passwd = "root:x:0:0:root:/root:/bin/bash\nsteve:hunter2:1000\n";
    let err = Blueprint::parse(passwd).unwrap_err().to_string();
    assert!(err.starts_with("line 1, column "), "{err}");
    assert!(!err.contains("root:x") && !err.contains("hunter2"), "{err}");
    let err = Blueprint::parse("format = 1\n\nsecret = hunter2 here\n")
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("line 3, column "), "{err}");
    assert!(!err.contains("hunter2"), "{err}");
    let err = lock::Lock::parse("[plugins\nkey = \"hunter2\"\n").unwrap_err();
    assert!(!err.contains("hunter2"), "{err}");
}

#[test]
fn databases_never_go_in_the_lock() {
    let text = "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nplugins = [\"core\"]\n[plugins.core]\npath = \"jars/Core.jar\"\n";
    let plain = Blueprint::parse(text).unwrap();
    let with = Blueprint::parse(&text.replace(
        "plugins = [\"core\"]",
        "plugins = [\"core\"]\ndatabases = [\"lp\"]\n[databases.lp]",
    ))
    .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let http = reqwest::Client::new();
    let fit = |_: &str| Fit::default();
    let (a, _) = rt
        .block_on(lock::lock(&http, &plain, &Lock::default(), fit, false))
        .unwrap();
    let (b, _) = rt
        .block_on(lock::lock(&http, &with, &Lock::default(), fit, false))
        .unwrap();
    assert_eq!(a, b);
    assert!(!b.to_text().contains("lp"));
}

#[test]
fn unknown_keys_say_where() {
    let err = Blueprint::parse("format = 1\n[servers.a]\negg = \"minecraft/paper\"\nmemmory = 4\n")
        .unwrap_err()
        .to_string();
    assert!(err.contains("memmory") && err.contains("line 4"), "{err}");
}

#[test]
fn a_profile_changes_only_what_it_names() {
    let text = r#"
format = 1
[servers.game]
egg = "minecraft/paper"
memory = 8192
port = 25565
java = { heap = "80%", flags = "-Dprod=1" }
variables = { A = "1", B = "2" }

[servers.proxy]
egg = "minecraft/velocity"
java = { flags = "-Dauth=prod" }

[profiles.local.servers.game]
memory = 2048
java = { heap = "1024" }
variables = { B = "local" }

[profiles.local.servers.proxy]
java = { flags = "" }
port = 25577
"#;
    let b = Blueprint::parse(text).unwrap();
    assert!(b.check(Path::new("."), egg_exists).is_empty());

    // No profile: as written.
    let plain = b.clone().with_profile(None).unwrap();
    assert_eq!(plain.servers["game"].memory, Some(8192));

    let local = b.clone().with_profile(Some("local")).unwrap();
    let game = &local.servers["game"];
    assert_eq!(game.memory, Some(2048));
    assert_eq!(game.port, Some(25565), "left out: the blueprint's");
    let java = game.java.as_ref().unwrap();
    assert_eq!(java.heap.as_deref(), Some("1024"));
    assert_eq!(
        java.flags.as_deref(),
        Some("-Dprod=1"),
        "flags left out stay"
    );
    assert_eq!(game.variables["A"], "1");
    assert_eq!(game.variables["B"], "local");
    let proxy = &local.servers["proxy"];
    assert_eq!(proxy.port, Some(25577));
    assert_eq!(
        proxy.java.as_ref().unwrap().flags.as_deref(),
        Some(""),
        "empty flags take the server's away"
    );

    let err = b.with_profile(Some("staging")).unwrap_err();
    assert!(
        err.contains("no profile \"staging\"") && err.contains("local"),
        "{err}"
    );
}

#[test]
fn profiles_are_checked() {
    let text = r#"
format = 1
[servers.game]
egg = "minecraft/paper"
secrets = ["KEY"]

[secrets]
KEY = { generate = true }

[profiles.Local.servers.game]
memory = 0
java = { heap = "lots" }
variables = { KEY = "x", "bad name" = "y" }

[profiles.other.servers.nope]
memory = 1024
"#;
    let b = Blueprint::parse(text).unwrap();
    let problems: Vec<String> = b
        .check(Path::new("."), egg_exists)
        .iter()
        .map(|p| p.to_string())
        .collect();
    let has = |needle: &str| {
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "no {needle:?} in {problems:#?}"
        );
    };
    has("profiles.Local: names use lowercase");
    has("profiles.Local.servers.game.memory: can't be 0");
    has("profiles.Local.servers.game.java.heap: \"lots\" isn't a share");
    has("profiles.Local.servers.game.variables.KEY: is a secret");
    has("variable names are letters");
    has("profiles.other.servers.nope: \"nope\" isn't one of the servers");
    // An unknown key in a profile is refused like any other.
    assert!(
        Blueprint::parse("format = 1\n[servers.a]\negg = \"minecraft/paper\"\n[profiles.p.servers.a]\nversion = \"1\"\n")
            .is_err()
    );
}

#[test]
fn circles_in_after_are_found() {
    let b = Blueprint::parse(
        "format = 1\n[servers.a]\negg = \"minecraft/paper\"\nafter = [\"b\"]\n[servers.b]\negg = \"minecraft/paper\"\nafter = [\"a\"]\n",
    )
    .unwrap();
    let problems = b.check(Path::new("."), egg_exists);
    assert!(
        problems.iter().any(|p| p.message.contains("a → b → a")),
        "{problems:?}"
    );
}

#[test]
fn plugin_folders_come_from_the_egg() {
    let paper = crate::catalog::library::recipe("minecraft/paper").unwrap();
    let (dir, fit) = fit_of(Some(&paper), "26.3".into());
    assert_eq!(dir, "plugins");
    assert!(
        fit.loaders.contains(&"paper".to_string()),
        "{:?}",
        fit.loaders
    );
    let fabric = crate::catalog::library::recipe("minecraft/fabric").unwrap();
    assert_eq!(fit_of(Some(&fabric), String::new()).0, "mods");
}

#[test]
fn what_is_serialized_for_previews() {
    let w = serde_json::to_value(What::Plugin {
        name: "core".into(),
        version: Some("1".into()),
    })
    .unwrap();
    assert_eq!(w["kind"], "plugin");
}

/// `schemas/raptr-blueprint.schema.json` is generated: `RAPTR_WRITE_SCHEMA=1 cargo test
/// -p raptr-core schema` rewrites it.
#[test]
fn the_published_blueprint_schema_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/raptr-blueprint.schema.json");
    let current = schema();
    if std::env::var_os("RAPTR_WRITE_SCHEMA").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &current).unwrap();
    }
    let saved = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        saved == current,
        "schemas/raptr-blueprint.schema.json is out of date: run RAPTR_WRITE_SCHEMA=1 cargo test -p raptr-core schema"
    );
}

/// The schema offers every engine Raptr runs for `[databases.<label>] engine`, so an
/// editor checking a blueprint against it takes each one.
#[test]
fn the_schema_offers_every_engine() {
    fn find_engine_enum(v: &serde_json::Value) -> Option<Vec<String>> {
        match v {
            serde_json::Value::Object(map) => {
                if let Some(list) = map
                    .get("engine")
                    .and_then(|e| e.get("enum"))
                    .and_then(|e| e.as_array())
                {
                    return Some(
                        list.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect(),
                    );
                }
                map.values().find_map(find_engine_enum)
            }
            serde_json::Value::Array(items) => items.iter().find_map(find_engine_enum),
            _ => None,
        }
    }
    let schema: serde_json::Value = serde_json::from_str(&schema()).unwrap();
    let offered = find_engine_enum(&schema).expect("the engine's list");
    for engine in [
        crate::databases::DbEngine::Mariadb,
        crate::databases::DbEngine::Mysql,
        crate::databases::DbEngine::Postgres,
        crate::databases::DbEngine::Valkey,
        crate::databases::DbEngine::Mongodb,
    ] {
        assert!(
            offered.iter().any(|e| e == engine.id()),
            "{engine:?}: {offered:?}"
        );
    }
}

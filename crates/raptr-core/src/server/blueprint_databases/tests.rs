//! A blueprint's databases on a network of two servers, without a container engine:
//! databases are "made" straight into Raptr's state (as a host whose volume was never
//! made), so nothing here touches Docker.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::databases::dumps::password_key;
use crate::databases::{Database, DbHost, secrets};
use crate::model::BlueprintLink;
use crate::server::blueprint;
use crate::storage::{paths::Paths, store};
use crate::{Core, Installed, ServerConfig, ServerState};

const PASSWORD: &str = "Pw0rdFromTheEngine0123456789abcd";

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const BLUEPRINT: &str = r#"
format = 1
name = "Anchored"

[databases.luckperms]
plugins = ["luckperms"]

[servers.survival]
egg = "minecraft/paper"
files = { copy = "files" }
plugins = ["luckperms"]
databases = ["luckperms"]

[servers.lobby]
egg = "minecraft/paper"
plugins = ["luckperms"]
databases = ["luckperms"]

[plugins.luckperms]
path = "jars/LuckPerms-Bukkit-5.5.0.jar"
"#;

/// A data folder with two servers (`survival`, `lobby`) of an egg that's never
/// started, each linked to the blueprint in `repo/`.
fn network() -> (tempfile::TempDir, Core) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = Paths::at(root.to_path_buf());
    write(
        &paths.eggs().join("fake"),
        "egg.yaml",
        "meta:\n  version: RPTR_v2\nname: Fake\nnative:\n  game: Test\n  startup:\n    command: 'true'\n    done: [\"Done (\"]\n    stop: stop\n  addons:\n  - kind: plugin\n    loaders: [paper]\n",
    );
    let repo = root.join("repo");
    write(&repo, "raptr-blueprint.toml", BLUEPRINT);
    write(
        &repo,
        "files/db.yml.tmpl",
        "address: '{{db.luckperms.host}}:{{db.luckperms.port}}'\npassword: '{{db.luckperms.password}}'\n",
    );
    write(&repo, "jars/LuckPerms-Bukkit-5.5.0.jar", "luckperms");
    for (id, server) in [("survival", "survival"), ("lobby", "lobby")] {
        let config = ServerConfig {
            id: id.into(),
            name: format!("Anchored {server}"),
            recipe: "fake-native".into(),
            version: String::new(),
            values: [("PORT".to_string(), "30000".to_string())].into(),
            eula_accepted: true,
            installed: Some(Installed::default()),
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
            blueprint: Some(BlueprintLink {
                repo: repo.display().to_string(),
                r#ref: None,
                path: None,
                server: server.into(),
                sync_before_start: false,
                sync_at_next_start: false,
                synced: None,
                pinned: None,
                auto: Default::default(),
                latest: None,
                dev: false,
            }),
            java: None,
        };
        store::save(&paths, &config).unwrap();
        // LuckPerms made its settings on a first start (Raptr writes only into those).
        write(
            &paths.server(id),
            "plugins/LuckPerms/config.yml",
            "storage-method: h2\ndata:\n  address: localhost\n  password: ''\n",
        );
    }
    let core = Core::new(paths).unwrap();
    for id in ["survival", "lobby"] {
        core.inner.set_state(id, ServerState::Offline, None);
    }
    (dir, core)
}

/// Makes a database in Raptr's state only, counting how many it made.
fn fake_make(
    made: &AtomicUsize,
) -> impl Fn(Arc<Inner>, DbEngine, String) -> std::future::Ready<Result<String>> + '_ {
    move |inner, engine, name| {
        made.fetch_add(1, Ordering::SeqCst);
        let id = format!("mariadb/{name}");
        let done = inner.dbs.modify(&inner.paths, |s| {
            if s.hosts.is_empty() {
                s.hosts.push(DbHost {
                    id: "mariadb".into(),
                    name: "MariaDB".into(),
                    engine,
                    version: "11.4".into(),
                    image: String::new(),
                    volume: None,
                    previous: None,
                    port: 13306,
                    memory_mb: 512,
                    keep_running: false,
                    volume_mark: Some("test-never-made".into()),
                    setup_mark: None,
                    data_gone: false,
                    created: String::new(),
                });
            }
            s.databases.push(Database {
                id: id.clone(),
                host: "mariadb".into(),
                name: name.clone(),
                user: name.clone(),
                created: String::new(),
            });
            Ok(())
        });
        let done = done.and_then(|()| secrets::set(&inner.paths, &password_key(&id), PASSWORD));
        std::future::ready(done.map(|()| id))
    }
}

fn sync(core: &Core, id: &str, made: &AtomicUsize) -> Result<blueprint::SyncOutcome> {
    core.block_on(blueprint::sync_claimed_with(
        &core.inner,
        id,
        BTreeSet::new(),
        false,
        fake_make(made),
    ))
}

fn read(core: &Core, id: &str, rel: &str) -> String {
    std::fs::read_to_string(core.paths().server(id).join(rel)).unwrap()
}

#[test]
fn a_network_makes_one_database_and_shares_it() {
    let (_dir, core) = network();
    let made = AtomicUsize::new(0);

    // The preview says what's coming.
    let preview = core.block_on(core.blueprint_preview("survival")).unwrap();
    let kinds: Vec<&str> = preview.databases.iter().map(|d| d.kind.as_str()).collect();
    assert_eq!(kinds, ["make", "plugin"], "{:?}", preview.databases);
    assert!(preview.databases[0].text.contains("anchored_luckperms"));
    assert!(
        preview
            .notes
            .iter()
            .any(|n| n.contains("filled in when it syncs")),
        "{:?}",
        preview.notes
    );

    // Both servers sync at once: one database, made once.
    let (a, b) = core.block_on(async {
        tokio::join!(
            blueprint::sync_claimed_with(
                &core.inner,
                "survival",
                BTreeSet::new(),
                false,
                fake_make(&made)
            ),
            blueprint::sync_claimed_with(
                &core.inner,
                "lobby",
                BTreeSet::new(),
                false,
                fake_make(&made)
            ),
        )
    });
    a.unwrap();
    b.unwrap();
    assert_eq!(made.load(Ordering::SeqCst), 1);
    let state = core.inner.dbs.snapshot();
    assert_eq!(state.databases.len(), 1);
    let id = "mariadb/anchored_luckperms";
    let links = state.servers_of(id);
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|l| l.label == "luckperms"));
    // LuckPerms is set up on both.
    assert!(
        links.iter().all(|l| l.plugins == ["luckperms"]),
        "{links:?}"
    );
    let lp = read(&core, "lobby", "plugins/LuckPerms/config.yml");
    assert!(lp.contains(&format!("password: '{PASSWORD}'")), "{lp}");
    assert!(lp.contains("storage-method: 'MariaDB'"), "{lp}");
    // Templates got the database's details.
    assert_eq!(
        read(&core, "survival", "db.yml"),
        format!("address: '127.0.0.1:13306'\npassword: '{PASSWORD}'\n")
    );
    // Remembered, and shown in its settings.
    let shown = core.blueprint_databases("lobby");
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].database, id);
    assert_eq!(shown[0].shared_with, ["Anchored survival"]);
    assert!(
        read_state(&core.inner.paths, "survival")
            .secret_files
            .contains("db.yml")
    );

    // Synced again: nothing about databases changes.
    let preview = core.block_on(core.blueprint_preview("lobby")).unwrap();
    assert!(preview.databases.is_empty(), "{:?}", preview.databases);
    sync(&core, "lobby", &made).unwrap();
    assert_eq!(made.load(Ordering::SeqCst), 1);
}

#[test]
fn leaving_the_blueprint_unlinks_and_never_deletes() {
    let (dir, core) = network();
    let made = AtomicUsize::new(0);
    sync(&core, "survival", &made).unwrap();
    sync(&core, "lobby", &made).unwrap();

    // The lobby no longer lists it.
    let repo = dir.path().join("repo");
    let text = BLUEPRINT.replacen(
        "plugins = [\"luckperms\"]\ndatabases = [\"luckperms\"]\n\n[plugins",
        "plugins = [\"luckperms\"]\n\n[plugins",
        1,
    );
    assert_ne!(text, BLUEPRINT);
    write(&repo, "raptr-blueprint.toml", &text);
    let preview = core.block_on(core.blueprint_preview("lobby")).unwrap();
    assert_eq!(preview.databases.len(), 1);
    assert_eq!(preview.databases[0].kind, "unlink");
    sync(&core, "lobby", &made).unwrap();
    let state = core.inner.dbs.snapshot();
    assert_eq!(state.databases.len(), 1, "never deleted");
    assert!(state.links_of("lobby").is_empty());
    assert_eq!(state.links_of("survival").len(), 1);
    assert!(core.blueprint_databases("lobby").is_empty());
    assert!(read_state(&core.inner.paths, "lobby").databases.is_empty());
}

#[test]
fn a_server_with_its_own_database_keeps_it() {
    let (_dir, core) = network();
    // Survival was linked by hand before the blueprint had databases.
    let made = AtomicUsize::new(0);
    let own = core
        .block_on(fake_make(&made)(
            core.inner.clone(),
            DbEngine::Mariadb,
            "survival_luckperms".into(),
        ))
        .unwrap();
    link(&core.inner, &own, "survival", "luckperms").unwrap();
    let preview = core.block_on(core.blueprint_preview("survival")).unwrap();
    assert_eq!(preview.databases[0].kind, "keep");
    sync(&core, "survival", &made).unwrap();
    sync(&core, "lobby", &made).unwrap();
    // No new one: the lobby gets survival's.
    assert_eq!(made.load(Ordering::SeqCst), 1);
    assert_eq!(core.inner.dbs.snapshot().servers_of(&own).len(), 2);
}

#[test]
fn a_saved_blueprint_never_holds_a_password() {
    let (dir, core) = network();
    let made = AtomicUsize::new(0);
    sync(&core, "survival", &made).unwrap();
    let folder = core.paths().server("survival");
    // The jar would be looked up on Modrinth: not needed here.
    std::fs::remove_file(folder.join("plugins/LuckPerms-Bukkit-5.5.0.jar")).unwrap();
    // The password, also somewhere Raptr didn't write it.
    write(
        &folder,
        "plugins/Other/config.yml",
        &format!(
            "url: 'mysql://anchored_luckperms:{PASSWORD}@127.0.0.1:13306/anchored_luckperms'\nnote: '{PASSWORD}'\n"
        ),
    );
    write(&folder, "server.properties", "motd=Hi\n");

    let out = dir.path().join("saved");
    let saved = core
        .block_on(core.blueprint_save("survival", out.clone(), true, false))
        .unwrap();
    for entry in walkdir::WalkDir::new(&out).into_iter().flatten() {
        if entry.file_type().is_file() {
            let text = String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()).into_owned();
            assert!(
                !text.contains(PASSWORD),
                "{} holds the password",
                entry.path().display()
            );
        }
    }
    let text = std::fs::read_to_string(out.join("raptr-blueprint.toml")).unwrap();
    assert!(text.contains("databases = [\"luckperms\"]"), "{text}");
    assert!(
        text.contains("[databases.luckperms]\nplugins = [\"luckperms\"]"),
        "{text}"
    );
    let lp = std::fs::read_to_string(out.join("server/files/plugins/LuckPerms/config.yml.tmpl"))
        .unwrap();
    assert!(lp.contains("password: '{{db.luckperms.password}}'"), "{lp}");
    assert!(
        lp.contains("address: '{{db.luckperms.host}}:{{db.luckperms.port}}'"),
        "{lp}"
    );
    let other =
        std::fs::read_to_string(out.join("server/files/plugins/Other/config.yml.tmpl")).unwrap();
    assert_eq!(
        other,
        "url: '{{db.luckperms.url}}'\nnote: '{{db.luckperms.password}}'\n"
    );
    // A database's password isn't a secret to ask for: the database is linked.
    assert!(saved.secrets.is_empty(), "{:?}", saved.secrets);

    // Linked to it, the server keeps its database and the files fill in the same.
    let preview = core.block_on(core.blueprint_preview("survival")).unwrap();
    assert_eq!(preview.databases.len(), 1, "{:?}", preview.databases);
    assert_eq!(preview.databases[0].kind, "keep");
    sync(&core, "survival", &made).unwrap();
    assert_eq!(made.load(Ordering::SeqCst), 1);
    let lp = read(&core, "survival", "plugins/LuckPerms/config.yml");
    assert!(lp.contains(&format!("password: '{PASSWORD}'")), "{lp}");
}

//! What the integration tests share: a data folder in a temp dir with the fake server
//! as a recipe (`raptr-fake-server`, so nothing is downloaded), free ports, and
//! waiting for states. Each test gets its own folder and port, so tests can run in
//! parallel and in any order.

// Each test file uses a different part of this.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::time::Duration;

use raptr_core::storage::paths::Paths;
use raptr_core::storage::store;
use raptr_core::{Core, Event, Installed, ServerConfig, ServerState};

/// The fake server as an egg that runs on this computer (`eggs/fake/egg.yaml`): started
/// with a port, stops on `stop`, and answers the backup pause commands like Minecraft.
pub fn write_fake_recipe(paths: &Paths) {
    let dir = paths.eggs().join("fake");
    std::fs::create_dir_all(&dir).unwrap();
    // YAML single quotes keep backslashes (Windows paths) as they are.
    let exe = env!("CARGO_BIN_EXE_raptr-fake-server");
    std::fs::write(
        dir.join("egg.yaml"),
        format!(
            r#"meta:
  version: RPTR_v2
name: Fake
native:
  game: Test
  startup:
    command: '"{exe}" --port {{{{PORT}}}}'
    done: ["Done ("]
    stop: stop
  variables:
  - key: PORT
    label: Port
    type: port
    default: '25565'
  config_files:
  - path: server.properties
    format: properties
    set:
      server-port: '{{{{PORT}}}}'
  addons:
  - kind: plugin
    loaders: [paper]
  backup:
    pause: [save-off, save-all flush]
    wait_for: Saved the game
    resume: [save-on]
"#
        ),
    )
    .unwrap();
}

/// A data folder with no servers yet, and a core on it.
pub fn setup_empty() -> (tempfile::TempDir, Core) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    write_fake_recipe(&paths);
    let core = Core::new(paths).unwrap();
    (dir, core)
}

/// A data folder with one installed fake server (`fake`) on a free port.
pub fn setup() -> (tempfile::TempDir, Core, String) {
    setup_with_egg(|egg| egg)
}

/// [`setup`], with the fake egg changed first (`stop: stop` → `stop: ^SIGTERM`).
pub fn setup_with_egg(edit: impl Fn(String) -> String) -> (tempfile::TempDir, Core, String) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    write_fake_recipe(&paths);
    let file = paths.eggs().join("fake").join("egg.yaml");
    let egg = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, edit(egg)).unwrap();
    let config = ServerConfig {
        extra: Default::default(),
        id: "fake".into(),
        name: "Fake".into(),
        recipe: "fake-native".into(),
        version: String::new(),
        values: BTreeMap::from([("PORT".into(), free_port().to_string())]),
        eula_accepted: false,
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
        blueprint: None,
        java: None,
        ask_before_start: false,
        protected: false,
    };
    store::save(&paths, &config).unwrap();
    let core = Core::new(paths).unwrap();
    (dir, core, "fake".into())
}

/// A port nothing is using, so tests running side by side don't collide.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Waits for the server to reach `state`, collecting console text on the way.
pub fn wait_for(core: &Core, state: ServerState, console: &mut Vec<String>) {
    let events = core.events();
    core.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                match events.recv().await.unwrap() {
                    Event::StateChanged { state: s, .. } if s == state => return,
                    Event::Console { line, .. } => console.push(line.text),
                    _ => {}
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {state:?}; console: {console:#?}"))
    });
}

/// Lets a client in `container` reach this computer as `host.docker.internal`, the
/// "other computer" of the reach tests. Docker Desktop and OrbStack already answer that
/// name; Docker Engine on Linux doesn't, so there it goes in the container's hosts file
/// as the gateway of the container's network, which is this computer. Run again after
/// the container is made anew.
pub fn name_this_computer(container: &str) {
    use std::process::Command;
    let out = Command::new("docker")
        .args([
            "inspect",
            "-f",
            "{{range .NetworkSettings.Networks}}{{.Gateway}} {{end}}",
            container,
        ])
        .output()
        .expect("docker runs");
    assert!(out.status.success(), "{out:?}");
    let gateways = String::from_utf8_lossy(&out.stdout).into_owned();
    let gateway = gateways
        .split_whitespace()
        .next()
        .unwrap_or_else(|| panic!("{container} has no network gateway"));
    let out = Command::new("docker")
        .args(["exec", "-u", "0", container, "sh", "-c"])
        .arg(
            "getent hosts host.docker.internal >/dev/null \
             || echo \"$1 host.docker.internal\" >> /etc/hosts",
        )
        .args(["sh", gateway])
        .output()
        .expect("docker runs");
    assert!(out.status.success(), "{out:?}");
}

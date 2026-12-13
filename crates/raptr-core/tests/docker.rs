//! The Docker backend, when Docker is available (skips itself otherwise).

mod common;

use std::collections::BTreeMap;
use std::time::Duration;

use raptr_core::model::BackendKind;
use raptr_core::storage::paths::Paths;
use raptr_core::storage::store;
use raptr_core::{Core, Event, Installed, ServerConfig, ServerState};

use common::*;

/// Runs only when Docker is available: a shell-script "server" in a container.
#[test]
fn docker_backend_runs_a_container() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let probe = Core::new(paths.clone()).unwrap();
    if let Err(e) = probe.block_on(probe.docker_info()) {
        assert!(
            std::env::var_os("RAPTR_REQUIRE_CONTAINERS").is_none(),
            "no container engine answered: {e}"
        );
        eprintln!("No container engine is running; skipping");
        return;
    }
    // Eggs are Linux containers. Docker on GitHub's Windows runners runs Windows ones only.
    let os = probe.block_on(async {
        let (docker, _) = raptr_core::runtime::docker::engine::connect_any().await?;
        docker.info().await.ok()?.os_type
    });
    if os.as_deref() != Some("linux") {
        assert!(
            std::env::var_os("RAPTR_REQUIRE_CONTAINERS").is_none(),
            "the container engine runs {os:?} containers, not Linux ones"
        );
        eprintln!("The container engine runs {os:?} containers, not Linux ones; skipping");
        return;
    }
    drop(probe);
    // An egg, run the way every egg runs in a container: the image's entrypoint
    // evaluates STARTUP (Pterodactyl's Debian yolk; Raptr's aren't published yet).
    std::fs::create_dir_all(paths.eggs().join("box")).unwrap();
    std::fs::write(
        paths.eggs().join("box/egg.yaml"),
        r#"meta:
  version: RPTR_v2
name: Box
docker_images:
  Debian: ghcr.io/pterodactyl/yolks:debian
startup: sh /home/container/fake.sh
config:
  startup:
    done: Done (
"#,
    )
    .unwrap();
    let config = ServerConfig {
        id: "box".into(),
        name: "Box".into(),
        recipe: "box".into(),
        version: String::new(),
        // A free port: something on this computer may already have the default 25565.
        values: BTreeMap::from([("PORT".to_string(), free_port().to_string())]),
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
    };
    store::save(&paths, &config).unwrap();
    std::fs::write(
        paths.server("box").join("fake.sh"),
        "echo \"Done (0.1s)! ready\"\nwhile read line; do\n  if [ \"$line\" = stop ]; then echo bye; exit 0; fi\n  echo \"echo: $line\"\ndone\n",
    )
    .unwrap();
    let core = Core::new(paths).unwrap();
    let mut console = Vec::new();
    core.start("box").unwrap();
    let events = core.events();
    core.block_on(async {
        tokio::time::timeout(Duration::from_secs(120), async {
            loop {
                match events.recv().await.unwrap() {
                    Event::StateChanged {
                        state: ServerState::Running,
                        ..
                    } => return,
                    Event::StateChanged {
                        state: ServerState::Crashed,
                        error,
                        ..
                    } => panic!("crashed: {error:?}"),
                    Event::Console { line, .. } => console.push(line.text),
                    _ => {}
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("container never got ready: {console:#?}"))
    });
    core.send_command("box", "hello").unwrap();
    core.stop("box").unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    assert!(console.iter().any(|l| l == "echo: hello"), "{console:#?}");
    assert!(console.iter().any(|l| l == "bye"), "{console:#?}");
}

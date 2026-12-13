use std::path::{Path, PathBuf};

use bollard::models::{HostConfig, ProgressDetail};

use crate::catalog::recipe::Protocol;
use crate::runtime::backend::Launch;

use super::container::*;
use super::image::*;
use super::*;

#[test]
fn progress_bars_keep_their_last_drawing() {
    assert_eq!(
        last_redraw("  0%\r 50%\r100% done\r\n").as_deref(),
        Some("100% done")
    );
    assert_eq!(last_redraw("plain\n").as_deref(), Some("plain"));
    assert_eq!(last_redraw("\r\n"), None);
}

#[test]
fn images_split_into_name_and_tag() {
    assert_eq!(
        split_image("ghcr.io/pterodactyl/yolks:java_21"),
        ("ghcr.io/pterodactyl/yolks", "java_21")
    );
    assert_eq!(split_image("debian"), ("debian", "latest"));
    assert_eq!(
        split_image("localhost:5000/img"),
        ("localhost:5000/img", "latest")
    );
    // Pinned images pull by digest.
    assert_eq!(
        split_image("ghcr.io/a/b:java_17@sha256:abc"),
        ("ghcr.io/a/b", "sha256:abc")
    );
    assert_eq!(split_image("debian@sha256:abc"), ("debian", "sha256:abc"));
    assert_eq!(
        canonical_image("localhost:5000/a:1@sha256:abc"),
        "localhost:5000/a@sha256:abc"
    );
    assert_eq!(canonical_image("a:1"), "a:1");
}

#[test]
fn intel_only_eggs_run_emulated_on_arm() {
    let x86 = archs(&["amd64"]);
    assert_eq!(
        egg_platform("arm64", &x86, true),
        Ok(Some("linux/amd64".into()))
    );
    assert!(egg_platform("arm64", &x86, false).is_err());
    assert_eq!(egg_platform("amd64", &x86, false), Ok(None));
    assert_eq!(egg_platform("arm64", &[], false), Ok(None));
    assert_eq!(
        egg_platform("arm64", &archs(&["amd64", "arm64"]), true),
        Ok(None)
    );
    let options = create_options("raptr-one", Some("linux/amd64"));
    assert_eq!(options.platform, "linux/amd64");
}

#[test]
fn ports_map_both_protocols_once() {
    let (exposed, bindings) = port_config(
        &[
            (25565, Protocol::Both),
            (25565, Protocol::Tcp),
            (19132, Protocol::Udp),
            (27020, Protocol::Tcp),
        ],
        &[27020],
    );
    assert_eq!(
        exposed,
        ["19132/udp", "25565/tcp", "25565/udp", "27020/tcp"]
    );
    assert_eq!(bindings.len(), 4);
    let binding = &bindings["19132/udp"].as_ref().unwrap()[0];
    assert_eq!(binding.host_ip.as_deref(), Some("0.0.0.0"));
    assert_eq!(binding.host_port.as_deref(), Some("19132"));
    // RCON: this computer only.
    let rcon = &bindings["27020/tcp"].as_ref().unwrap()[0];
    assert_eq!(rcon.host_ip.as_deref(), Some("127.0.0.1"));
}

fn launch(memory_mb: Option<u64>) -> Launch {
    Launch {
        argv: vec!["java".into(), "-jar".into(), "server.jar".into()],
        cwd: PathBuf::from("/srv/one"),
        env: vec![("SERVER_PORT".into(), "25565".into())],
        ports: vec![(25565, Protocol::Tcp)],
        local_ports: Vec::new(),
        memory_mb,
        networks: Vec::new(),
    }
}

fn assert_hardened(host: &HostConfig) {
    assert_eq!(
        host.security_opt.as_deref(),
        Some(&["no-new-privileges".to_string()][..])
    );
    let dropped = host.cap_drop.as_ref().unwrap();
    for cap in ["NET_RAW", "MKNOD", "AUDIT_WRITE", "SETFCAP"] {
        assert!(dropped.iter().any(|c| c == cap), "{cap} isn't dropped");
    }
    // Eggs chown files and switch users: those stay.
    for cap in ["CHOWN", "SETUID", "SETGID", "DAC_OVERRIDE", "FOWNER"] {
        assert!(!dropped.iter().any(|c| c == cap), "{cap} is dropped");
    }
    assert!(host.cap_add.is_none());
    assert_eq!(host.privileged, Some(false));
    assert_eq!(host.pids_limit, Some(512));
    assert_eq!(host.memory_swap, host.memory);
    assert!(host.tmpfs.as_ref().unwrap().contains_key("/tmp"));
}

#[test]
fn server_containers_are_hardened_and_publish_only_their_ports() {
    let body = server_container("busybox:1.36", "raptr-one", &launch(Some(2048)));
    let host = body.host_config.as_ref().unwrap();
    assert_hardened(host);
    assert_eq!(host.memory, Some((2048 + 256) * 1024 * 1024));
    assert_eq!(host.publish_all_ports, Some(false));
    assert_eq!(
        host.port_bindings
            .as_ref()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["25565/tcp"]
    );
    assert_eq!(
        body.exposed_ports.as_deref(),
        Some(&["25565/tcp".into()][..])
    );
    assert_eq!(
        body.labels.as_ref().unwrap().get(LABEL).map(String::as_str),
        Some("raptr-one")
    );
    assert_eq!(host.binds.as_ref().unwrap()[0], "/srv/one:/home/container");
    // Never root (InspIRCd and others refuse to run as root).
    let user = body.user.as_deref().unwrap();
    assert!(!user.is_empty() && !user.starts_with("0:"), "{user}");
}

#[test]
fn servers_always_have_a_memory_limit() {
    let body = server_container("busybox:1.36", "raptr-one", &launch(None));
    assert_eq!(body.host_config.unwrap().memory, Some(4096 * 1024 * 1024));
    // Big heaps get 10% on top.
    assert_eq!(runtime_memory_mb(Some(8192)), 8192 + 819);
}

#[test]
fn install_containers_are_hardened_with_at_least_a_gib() {
    let install = crate::catalog::recipe::InstallScript {
        container: "ghcr.io/pterodactyl/installers:debian".into(),
        entrypoint: "bash".into(),
        script: "echo hi".into(),
        timeout_secs: None,
    };
    let folder = Path::new("/srv/one");
    let scratch = Path::new("/tmp/install-one");
    let small = [("SERVER_MEMORY".to_string(), "512".to_string())];
    let body = install_container(&install, folder, scratch, &small, "raptr-install-one");
    let host = body.host_config.as_ref().unwrap();
    assert_hardened(host);
    assert_eq!(host.memory, Some(1024 * 1024 * 1024));
    assert!(host.port_bindings.is_none());
    assert!(body.labels.unwrap().contains_key(LABEL));
    let big = [("SERVER_MEMORY".to_string(), "6144".to_string())];
    assert_eq!(install_memory_mb(&big), 6144);
    assert_eq!(install_memory_mb(&[]), 1024);
}

#[test]
fn scripts_get_unix_line_endings() {
    assert_eq!(unix_line_endings("a\r\nb\rc\n"), "a\nb\nc\n");
}

#[test]
fn installed_files_are_given_back_by_a_root_chown_container() {
    let dir = tempfile::tempdir().unwrap();
    // Nothing installed: nothing to hand over.
    assert!(chown_container("img", dir.path(), "1000:1000", "x").is_none());
    std::fs::create_dir(dir.path().join("world")).unwrap();
    std::fs::write(dir.path().join("server.jar"), "x").unwrap();
    std::fs::write(dir.path().join("raptr.toml"), "name = \"S\"\n").unwrap();
    let body = chown_container(
        "ghcr.io/pterodactyl/installers:debian",
        dir.path(),
        "1000:1000",
        "raptr-install-one-chown",
    )
    .unwrap();
    assert_eq!(body.user.as_deref(), Some("0:0"));
    assert_eq!(body.entrypoint, Some(vec!["chown".to_string()]));
    // Everything but the settings, which it can't reach.
    assert_eq!(
        body.cmd,
        Some(vec![
            "-R".to_string(),
            "-h".to_string(),
            "1000:1000".to_string(),
            "/mnt/server/server.jar".to_string(),
            "/mnt/server/world".to_string(),
        ])
    );
    let host = body.host_config.as_ref().unwrap();
    assert_hardened(host);
    let binds = host.binds.as_deref().unwrap();
    assert_eq!(binds.len(), 2, "{binds:?}");
    assert!(binds[0].ends_with(":/mnt/server"), "{binds:?}");
    assert!(
        binds[1].ends_with("raptr.toml:/mnt/server/raptr.toml:ro")
            || binds[1].ends_with("raptr.toml:/mnt/server/raptr.toml:ro,z"),
        "{binds:?}"
    );
}

#[test]
fn a_cancelled_install_still_cleans_up() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().join("install-one");
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("install.sh"), "echo hi").unwrap();
    let docker =
        bollard::Docker::connect_with_http("http://127.0.0.1:1", 1, bollard::API_DEFAULT_VERSION)
            .unwrap();
    runtime.block_on(async {
        let task = tokio::spawn(async move {
            let _cleanup = InstallCleanup {
                docker,
                names: vec!["raptr-install-one".into()],
                scratch,
                armed: true,
                chown: None,
            };
            std::future::pending::<()>().await;
        });
        tokio::task::yield_now().await;
        task.abort();
        let _ = task.await;
    });
    assert!(!dir.path().join("install-one").exists());
}

fn archs(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}

#[test]
fn platforms_are_chosen_for_this_cpu() {
    let both = archs(&["amd64", "arm64"]);
    assert_eq!(choose_platform("img", "arm64", &both, false), Ok(None));
    assert_eq!(choose_platform("img", "amd64", &both, false), Ok(None));
    // Unknown: let the pull decide.
    assert_eq!(choose_platform("img", "arm64", &[], false), Ok(None));
    // x86-only on Apple Silicon: emulated where Docker can, refused otherwise.
    let x86 = archs(&["amd64"]);
    assert_eq!(
        choose_platform("img", "arm64", &x86, true),
        Ok(Some("linux/amd64".into()))
    );
    let refused = choose_platform("rust", "arm64", &x86, false).unwrap_err();
    assert!(refused.contains("rust isn't made for this computer's CPU (arm64)"));
    assert!(refused.contains("emulation"));
    // arm-only on x86: nothing to emulate with.
    let arm = archs(&["arm64"]);
    let refused = choose_platform("img", "amd64", &arm, true).unwrap_err();
    assert!(!refused.contains("emulation"));
    assert_eq!(normalize_arch("x86_64"), "amd64");
    assert_eq!(normalize_arch("aarch64"), "arm64");
}

#[test]
fn pull_progress_is_one_line() {
    let mut p = PullProgress::default();
    let detail = |current, total| ProgressDetail {
        current: Some(current),
        total: Some(total),
    };
    p.update(Some("1.36"), "Pulling from library/busybox", None);
    assert_eq!(p.line(), None);
    // containerd's manifest and config blobs aren't layers.
    p.update(Some("f6a5f6578c75"), "Download complete", None);
    p.update(Some("a"), "Pulling fs layer", None);
    p.update(Some("b"), "Already exists", None);
    p.update(Some("a"), "Downloading", Some(&detail(1 << 20, 4 << 20)));
    assert_eq!(
        p.line().as_deref(),
        Some("Downloading image: 1 of 4 MB, 1 of 2 layers done")
    );
    // Nothing new: nothing said.
    assert_eq!(p.line(), None);
    p.update(Some("a"), "Download complete", None);
    p.update(Some("a"), "Pull complete", None);
    assert_eq!(
        p.line().as_deref(),
        Some("Downloading image: 4 of 4 MB, 2 of 2 layers done")
    );
}

#[test]
fn permanent_pull_errors_are_not_retried() {
    assert!(retryable("unexpected EOF"));
    assert!(!retryable("manifest unknown: manifest unknown"));
    assert!(!retryable("pull access denied for nope"));
}

#[test]
fn docker_problems_say_how_to_fix_them() {
    assert_eq!(DockerStatus::Running.problem(), None);
    assert!(
        DockerStatus::NotInstalled
            .problem()
            .unwrap()
            .contains("Install")
    );
    // "not running" on macOS and Windows, "not answering" on Linux (a socket to start).
    let not_running = DockerStatus::NotRunning.problem().unwrap();
    assert!(
        not_running.contains("not running") || not_running.contains("not answering"),
        "{not_running}"
    );
}

#[test]
fn containers_get_the_settings_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut l = launch(Some(1024));
    l.cwd = dir.path().to_path_buf();
    // No settings file: no mount (Docker would make a folder for it).
    let body = server_container("busybox:1.36", "raptr-one", &l);
    assert_eq!(body.host_config.unwrap().binds.unwrap().len(), 1);
    std::fs::write(dir.path().join("raptr.toml"), "name = \"S\"\n").unwrap();
    let body = server_container("busybox:1.36", "raptr-one", &l);
    let binds = body.host_config.unwrap().binds.unwrap();
    assert!(
        binds[1].ends_with("raptr.toml:/home/container/raptr.toml:ro")
            || binds[1].ends_with("raptr.toml:/home/container/raptr.toml:ro,z"),
        "{binds:?}"
    );
}

#[test]
fn images_built_over_a_week_ago_are_looked_at_again() {
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-12T12:00:00Z")
        .unwrap()
        .to_utc();
    assert!(is_stale(Some("2026-12-01T00:00:00.123456789Z"), now));
    assert!(!is_stale(Some("2026-12-10T00:00:00Z"), now));
    assert!(!is_stale(None, now), "an unknown age is left alone");
    assert!(!is_stale(Some("yesterday"), now));
}

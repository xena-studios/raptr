//! The clean-up against a made-up home folder: every file Raptr leaves, the AI tools'
//! settings with other people's entries in them, and a data folder split by "Store
//! servers in".

use super::*;
use crate::protocol::UninstallKind as Kind;

struct Home {
    _dir: tempfile::TempDir,
    home: PathBuf,
    places: Places,
    paths: Paths,
    storage: PathBuf,
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A home with everything Raptr leaves in it.
fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let mut places = Places::under(&home);
    let root = home.join("data/Raptr");
    let storage = dir.path().join("Games/Raptr");

    // The data folder, with servers kept on another drive.
    write(&root.join("settings.toml"), "theme = \"dark\"\n");
    write(&root.join("logs/raptr.log"), "hello\n");
    write(
        &root.join("storage.toml"),
        &format!("root = {:?}\n", storage.display().to_string()),
    );
    write(&storage.join("raptr-storage.toml"), "");
    write(&storage.join("servers/smp/raptr.toml"), "id = \"smp\"\n");
    write(&storage.join("backups/smp/b.tar.zst"), "backup");
    write(&storage.join("Photos/keep.jpg"), "someone else's");
    // The copy of raptr for AI tools, and an AppImage's link to it.
    write(&root.join("bin/raptr"), "raptr");
    #[cfg(unix)]
    {
        std::fs::create_dir_all(home.join(".local/bin")).unwrap();
        std::os::unix::fs::symlink(root.join("bin/raptr"), home.join(".local/bin/raptr")).unwrap();
    }
    // install.sh's command.
    let command = home.join("opt/raptr");
    write(&command, "raptr");
    places.command = Some(command);

    // The service and login item.
    if let Some(service) = places.service_file() {
        write(&service, "service");
    }
    if let Some(log) = places.service_log() {
        write(&log, "log");
    }
    if let Some(login) = places.login_file() {
        write(&login, "login");
    }
    // The app's web view data.
    write(&places.app_data[0].join("EBWebView/x"), "web view");

    // AI tools: ours among others', one that isn't ours, comments.
    write(
        &home.join(".cursor/mcp.json"),
        r#"{
  "mcpServers": {
    "github": { "command": "gh-mcp" },
    "raptr": { "command": "/x/raptr", "args": ["mcp"] }
  }
}
"#,
    );
    write(
        &places.tools.codex_home.join("config.toml"),
        "model = \"o3\"\n\n[mcp_servers.raptr]\ncommand = \"/x/raptr\"\nargs = [\"mcp\"]\n",
    );
    write(
        places.tools.zed_settings.as_ref().unwrap(),
        "// Zed\n{\n  \"context_servers\": {\n    \"raptr\": { \"command\": \"raptr\" }, // ours\n  },\n}\n",
    );
    write(
        &home.join(".gemini/settings.json"),
        r#"{"mcpServers": {"raptr": {"command": "npx"}}}"#,
    );

    // Raptr Cloud: this machine's link and this computer's sign-in (to a Cloud that
    // doesn't answer).
    let paths = Paths::at(root);
    let cloud_key = link::file::new_machine_key().verifying_key();
    link::file::save(
        &paths,
        &link::file::LinkFile {
            cloud_url: "http://127.0.0.1:9".into(),
            issuer: "http://127.0.0.1:9".into(),
            machine_id: "mch_test".into(),
            org_id: "org_test".into(),
            cloud_public_key: link::b64e(cloud_key.as_bytes()),
            machine_key: link::file::key_text(&link::file::new_machine_key()),
            linked_at: 0,
            account: None,
        },
    )
    .unwrap();
    write(
        &paths.root().join("cloud.toml"),
        "url = \"http://127.0.0.1:9\"\ntoken = \"rdt_x\"\ndevice_id = \"dev_1\"\n",
    );
    write(
        &paths.root().join("github.json"),
        r#"{"token": "ghp_x", "login": "ada"}"#,
    );
    Home {
        _dir: dir,
        home,
        places,
        paths,
        storage,
    }
}

fn kinds(items: &[UninstallItem]) -> Vec<Kind> {
    items.iter().map(|i| i.kind).collect()
}

#[test]
fn the_plan_lists_everything_raptr_left() {
    let h = home();
    let plan = plan(&h.paths, &h.places);
    let remove = kinds(&plan.remove);
    for kind in [
        Kind::Cloud,
        Kind::Device,
        Kind::Command,
        Kind::AppData,
        Kind::AiTool,
    ] {
        assert!(remove.contains(&kind), "{kind:?} in {remove:?}");
    }
    if !cfg!(windows) {
        assert!(remove.contains(&Kind::Service));
        assert!(remove.contains(&Kind::LoginItem));
    }
    // Cursor, Codex and Zed have Raptr; Gemini's `raptr` runs something else.
    let tools: Vec<&str> = plan
        .remove
        .iter()
        .filter(|i| i.kind == Kind::AiTool)
        .map(|i| i.what.as_str())
        .collect();
    assert_eq!(tools.len(), 3, "{tools:?}");
    assert!(!tools.iter().any(|t| t.contains("Gemini")));
    // The command, the AppImage link (Unix) and the copy for AI tools.
    let commands = plan
        .remove
        .iter()
        .filter(|i| i.kind == Kind::Command)
        .count();
    assert_eq!(commands, if cfg!(unix) { 3 } else { 2 });

    assert_eq!(kinds(&plan.data), [Kind::DataFolder, Kind::ServersFolder]);
    assert!(plan.data_bytes > 0);
    assert_eq!(
        plan.data[1].bytes,
        Some(("id = \"smp\"\n".len() + 6) as u64)
    );
    assert!(!plan.app.is_empty());
}

#[tokio::test]
async fn data_is_kept_unless_asked_and_only_raptr_goes() {
    let h = home();
    let options = Options {
        now: true,
        ..Default::default()
    };
    let report = run(&h.paths, &h.places, options, None).await;
    assert!(report.steps.iter().all(|s| s.ok), "{:#?}", report.steps);

    // Gone: the link, the sign-in, the service, the login item, the commands, the web
    // view data.
    assert!(!h.paths.root().join("link.toml").exists());
    assert!(!h.paths.root().join("github.json").exists());
    let cloud = std::fs::read_to_string(h.paths.root().join("cloud.toml")).unwrap();
    assert!(
        !cloud.contains("rdt_x") && !cloud.contains("dev_1"),
        "{cloud}"
    );
    assert!(
        cloud.contains("127.0.0.1:9"),
        "the Cloud address stays: {cloud}"
    );
    for file in [
        h.places.service_file(),
        h.places.service_log(),
        h.places.login_file(),
    ]
    .into_iter()
    .flatten()
    {
        assert!(!file.exists(), "{}", file.display());
    }
    assert!(!h.home.join("opt/raptr").exists());
    assert!(h.home.join(".local/bin/raptr").symlink_metadata().is_err());
    assert!(!h.paths.root().join("bin").exists());
    assert!(!h.places.app_data[0].exists());
    // Neither Cloud answered: the person is told what to do there.
    assert!(
        report.notes.iter().any(|n| n.contains("mch_test")),
        "{:?}",
        report.notes
    );
    assert!(
        report.notes.iter().any(|n| n.contains("Devices")),
        "{:?}",
        report.notes
    );

    // The AI tools: only Raptr's entries went.
    assert_eq!(
        std::fs::read_to_string(h.home.join(".cursor/mcp.json")).unwrap(),
        "{\n  \"mcpServers\": {\n    \"github\": { \"command\": \"gh-mcp\" }\n  }\n}\n"
    );
    assert_eq!(
        std::fs::read_to_string(h.places.tools.codex_home.join("config.toml")).unwrap(),
        "model = \"o3\"\n"
    );
    assert_eq!(
        std::fs::read_to_string(h.places.tools.zed_settings.as_ref().unwrap()).unwrap(),
        // A comment on the entry's line stays, like every other comment.
        "// Zed\n{\n  \"context_servers\": {\n    // ours\n  },\n}\n"
    );
    assert_eq!(
        std::fs::read_to_string(h.home.join(".gemini/settings.json")).unwrap(),
        r#"{"mcpServers": {"raptr": {"command": "npx"}}}"#
    );

    // Kept: the data, wherever it is, and said where.
    assert!(h.paths.root().join("settings.toml").exists());
    assert!(h.storage.join("servers/smp/raptr.toml").exists());
    assert!(h.storage.join("backups/smp/b.tar.zst").exists());
    assert_eq!(
        report.kept,
        [
            h.paths.root().display().to_string(),
            h.storage.display().to_string()
        ]
    );

    // Again: nothing left to do.
    let again = plan(&h.paths, &h.places);
    assert!(again.remove.is_empty(), "{:#?}", again.remove);
}

#[tokio::test]
async fn deleting_data_takes_both_folders_but_nothing_else() {
    let h = home();
    let options = Options {
        delete_data: true,
        now: true,
        ..Default::default()
    };
    let report = run(&h.paths, &h.places, options, None).await;
    assert!(report.steps.iter().all(|s| s.ok), "{:#?}", report.steps);
    assert!(report.kept.is_empty());
    assert!(!h.paths.root().exists());
    for part in ["servers", "backups", "trash", "raptr-storage.toml"] {
        assert!(!h.storage.join(part).exists(), "{part}");
    }
    // The drive's other files, and so the folder, stay.
    assert!(h.storage.join("Photos/keep.jpg").exists());
    // Other people's things in the home folder stay.
    assert!(h.home.join(".gemini/settings.json").exists());
    assert!(h.home.join(".cursor/mcp.json").exists());
}

#[tokio::test]
async fn the_app_deletes_its_folders_once_it_has_quit() {
    let h = home();
    let options = Options {
        delete_data: true,
        now: false,
        ..Default::default()
    };
    run(&h.paths, &h.places, options, None).await;
    assert_eq!(pending(), Some(true));
    assert!(h.paths.root().exists(), "not while the app has it open");
    assert!(h.places.app_data[0].exists());
    finish_pending();
    assert!(!h.paths.root().exists());
    assert!(!h.places.app_data[0].exists());
    assert_eq!(pending(), None);
}

#[tokio::test]
async fn the_windows_uninstaller_takes_only_what_points_at_the_app() {
    let h = home();
    let options = Options {
        installer: true,
        now: true,
        ..Default::default()
    };
    run(&h.paths, &h.places, options, None).await;
    assert!(
        !h.places
            .tools
            .codex_home
            .join("config.toml")
            .exists_with("raptr")
    );
    // Everything else stays: the data, the Cloud link, the sign-in.
    assert!(h.paths.root().join("link.toml").exists());
    assert!(h.paths.root().join("bin/raptr").exists());
    assert!(
        std::fs::read_to_string(h.paths.root().join("cloud.toml"))
            .unwrap()
            .contains("rdt_x")
    );
    assert!(h.places.app_data[0].exists());
}

trait ExistsWith {
    fn exists_with(&self, text: &str) -> bool;
}

impl ExistsWith for PathBuf {
    fn exists_with(&self, text: &str) -> bool {
        std::fs::read_to_string(self).is_ok_and(|t| t.contains(text))
    }
}

#[test]
fn a_folder_that_isnt_raptrs_is_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    // RAPTR_HOME pointed at a folder of someone's own.
    let theirs = dir.path().join("Documents");
    write(&theirs.join("thesis.docx"), "years of work");
    assert!(delete_data_folder(&theirs).is_err());
    assert!(theirs.join("thesis.docx").exists());
    // The root of a drive, never.
    assert!(delete_data_folder(Path::new("/")).is_err());
    // A real one goes.
    let ours = dir.path().join("Raptr");
    write(&ours.join("version.toml"), "format = 1\n");
    delete_data_folder(&ours).unwrap();
    assert!(!ours.exists());
}

#[tokio::test]
async fn data_is_never_deleted_from_under_a_running_raptr() {
    let h = home();
    // A Raptr holds the data folder.
    let lock = std::fs::File::create(h.paths.root().join("owner.lock")).unwrap();
    lock.try_lock().unwrap();
    let options = Options {
        delete_data: true,
        now: true,
        ..Default::default()
    };
    let report = run(&h.paths, &h.places, options, None).await;
    assert!(
        report
            .steps
            .iter()
            .any(|s| !s.ok && s.what == "Deleted the data")
    );
    assert!(h.paths.root().join("settings.toml").exists());
    assert!(h.storage.join("servers/smp/raptr.toml").exists());
    drop(lock);
}

/// With a container engine running Linux containers (skipped without one): this data folder's
/// volumes and networks go, another data folder's and unlabelled ones stay.
#[tokio::test]
async fn only_this_data_folders_containers_go() {
    use bollard::models::{NetworkCreateRequest, VolumeCreateRequest};
    let Some(docker) = engine().await else {
        assert!(
            std::env::var_os("RAPTR_REQUIRE_CONTAINERS").is_none(),
            "no container engine answered"
        );
        eprintln!("No container engine is running; skipping");
        return;
    };
    // Docker on GitHub's Windows runners runs Windows containers, with their own networks.
    if docker.info().await.ok().and_then(|i| i.os_type).as_deref() != Some("linux") {
        eprintln!("The container engine doesn't run Linux containers; skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("data/settings.toml"), "");
    let paths = Paths::at(dir.path().join("data"));
    let scope = crate::databases::host::scope(&paths);
    let tag = format!("raptr-uninstall-test-{}", std::process::id());
    let volume = |name: String, data: &str| VolumeCreateRequest {
        name: Some(name),
        labels: Some(HashMap::from([(
            "raptr.data".to_string(),
            data.to_string(),
        )])),
        ..Default::default()
    };
    let ours = format!("{tag}-ours");
    let theirs = format!("{tag}-theirs");
    docker
        .create_volume(volume(ours.clone(), &scope))
        .await
        .unwrap();
    docker
        .create_volume(volume(theirs.clone(), "someone-else"))
        .await
        .unwrap();
    docker
        .create_network(NetworkCreateRequest {
            name: ours.clone(),
            labels: Some(HashMap::from([("raptr.data".to_string(), scope.clone())])),
            ..Default::default()
        })
        .await
        .unwrap();

    let (mut steps, mut notes) = (Steps(Vec::new()), Vec::new());
    remove_containers(&paths, false, &mut steps, &mut notes).await;
    assert!(steps.0.iter().all(|s| s.ok), "{:?}", steps.0);
    assert!(docker.inspect_volume(&ours).await.is_err(), "ours went");
    assert!(
        docker.inspect_network(&ours, None).await.is_err(),
        "ours went"
    );
    assert!(
        docker.inspect_volume(&theirs).await.is_ok(),
        "theirs stayed"
    );
    let _ = crate::runtime::docker::db::remove_volume(&docker, &theirs).await;
}

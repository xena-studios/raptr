use crate::storage::paths::Paths;

use super::archive::*;
use super::download::*;
use super::*;

fn server() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    std::fs::create_dir_all(paths.server("s")).unwrap();
    (dir, paths)
}

#[cfg(unix)]
#[test]
fn a_new_file_under_a_symlinked_folder_cant_escape() {
    let (dir, paths) = server();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, paths.server("s").join("link")).unwrap();
    assert!(write_text(&paths, "s", "link/new.txt", "x").is_err());
    assert!(!outside.join("new.txt").exists());
    write_text(&paths, "s", "fine.txt", "x").unwrap();
}

/// A pipe the server made must not hang the file viewer.
#[cfg(unix)]
#[test]
fn reading_a_pipe_is_refused_without_waiting() {
    let (_dir, paths) = server();
    let fifo = std::ffi::CString::new(
        paths
            .server("s")
            .join("pipe")
            .as_os_str()
            .as_encoded_bytes(),
    )
    .unwrap();
    // SAFETY: `fifo` is a valid NUL-terminated path that outlives the call.
    let made = unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) };
    assert_eq!(made, 0);
    assert!(read(&paths, "s", "pipe", false).is_err());
}

#[test]
fn saving_needs_a_file_name() {
    let (_dir, paths) = server();
    for rel in ["", ".", "/", " ./ "] {
        assert!(write_text(&paths, "s", rel, "x").is_err(), "{rel:?}");
    }
}

/// A server (or its container) can swap a file Raptr writes for a symlink to a file
/// of the host's: Raptr replaces the link and never writes or reads through it.
#[cfg(unix)]
#[test]
fn raptrs_own_writes_replace_symlinks_instead_of_following_them() {
    let (dir, paths) = server();
    let root = paths.server("s");
    let secret = dir.path().join("secret.txt");
    std::fs::write(&secret, "host file\n").unwrap();
    for name in ["eula.txt", "server.properties", "raptr.pid"] {
        std::os::unix::fs::symlink(&secret, root.join(name)).unwrap();
    }
    write_inside(&root, &root.join("eula.txt"), b"eula=true\n").unwrap();
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "host file\n");
    assert!(!root.join("eula.txt").is_symlink());
    assert_eq!(
        std::fs::read_to_string(root.join("eula.txt")).unwrap(),
        "eula=true\n"
    );
    // Reading through a link out of the folder is refused, so nothing of it leaks
    // into the file Raptr writes back.
    assert!(read_inside(&root, &root.join("raptr.pid")).is_err());
    assert!(
        crate::minecraft::properties::set(
            &root,
            &root.join("server.properties"),
            &[("motd", "hi".into())]
        )
        .is_err()
    );
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "host file\n");
    // A folder that leads out isn't written into.
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("config")).unwrap();
    let pairs = [("a", "1".to_string())];
    let format = crate::catalog::recipe::ConfigFormat::Yaml;
    let config = root.join("config/a.yml");
    assert!(crate::catalog::configfile::write(format, &root, &config, &pairs).is_err());
    assert!(!outside.join("a.yml").exists());
    // Links that stay inside the folder are fine.
    std::fs::write(root.join("real.txt"), "inside").unwrap();
    std::os::unix::fs::symlink(root.join("real.txt"), root.join("alias.txt")).unwrap();
    assert_eq!(
        read_inside(&root, &root.join("alias.txt"))
            .unwrap()
            .as_deref(),
        Some("inside")
    );
    assert_eq!(read_inside(&root, &root.join("missing.txt")).unwrap(), None);
}

#[test]
fn create_rename_duplicate_move() {
    let (_dir, paths) = server();
    assert_eq!(
        create_folder(&paths, "s", "", "plugins").unwrap(),
        "plugins"
    );
    assert_eq!(
        create_file(&paths, "s", "", "ops.json").unwrap(),
        "ops.json"
    );
    assert!(create_file(&paths, "s", "", "ops.json").is_err());
    assert!(create_file(&paths, "s", "", "../x").is_err());
    assert_eq!(
        rename(&paths, "s", "ops.json", "admins.json").unwrap(),
        "admins.json"
    );
    assert_eq!(
        duplicate(&paths, "s", "admins.json").unwrap(),
        "admins copy.json"
    );
    assert_eq!(
        duplicate(&paths, "s", "admins.json").unwrap(),
        "admins copy 2.json"
    );
    assert_eq!(
        move_into(&paths, "s", &["admins copy.json".into()], "plugins").unwrap(),
        1
    );
    assert!(paths.server("s").join("plugins/admins copy.json").exists());
    // Nothing gets replaced, and a folder can't go inside itself.
    assert!(rename(&paths, "s", "admins copy 2.json", "admins.json").is_err());
    assert!(move_into(&paths, "s", &["plugins".into()], "plugins").is_err());
    create_folder(&paths, "s", "plugins", "inner").unwrap();
    assert!(move_into(&paths, "s", &["plugins".into()], "plugins/inner").is_err());
}

#[test]
fn archives_round_trip() {
    let (_dir, paths) = server();
    let root = paths.server("s");
    std::fs::create_dir_all(root.join("world/region")).unwrap();
    std::fs::write(root.join("world/region/r.mca"), b"chunks").unwrap();
    std::fs::write(root.join("eula.txt"), b"eula=true").unwrap();
    for format in [ArchiveFormat::Zip, ArchiveFormat::TarGz, ArchiveFormat::Tar] {
        let names = vec!["world".to_string(), "eula.txt".to_string()];
        let archive = compress(&paths, "s", "", &names, format, Some("pack")).unwrap();
        std::fs::create_dir_all(root.join("out")).unwrap();
        let moved = format!("out/{}", archive);
        std::fs::rename(root.join(&archive), root.join(&moved)).unwrap();
        extract(&paths, "s", &moved).unwrap();
        assert_eq!(
            std::fs::read(root.join("out/world/region/r.mca")).unwrap(),
            b"chunks",
            "{format:?}"
        );
        assert_eq!(
            std::fs::read(root.join("out/eula.txt")).unwrap(),
            b"eula=true"
        );
        std::fs::remove_dir_all(root.join("out")).unwrap();
    }
    // A second archive with the same name gets "-2".
    let names = vec!["eula.txt".to_string()];
    compress(&paths, "s", "", &names, ArchiveFormat::Zip, Some("x")).unwrap();
    assert_eq!(
        compress(&paths, "s", "", &names, ArchiveFormat::Zip, Some("x")).unwrap(),
        "x-2.zip"
    );
}

#[test]
fn imports_rename_instead_of_replacing() {
    let (dir, paths) = server();
    let outside = dir.path().join("my-plugin.jar");
    std::fs::write(&outside, b"jar").unwrap();
    assert_eq!(
        import(&paths, "s", "", std::slice::from_ref(&outside)).unwrap(),
        ["my-plugin.jar"]
    );
    assert_eq!(
        import(&paths, "s", "", &[outside]).unwrap(),
        ["my-plugin (2).jar"]
    );
}

#[test]
fn download_urls_are_checked() {
    assert!(check_download_url("https://example.com/paper.jar").is_ok());
    assert!(check_download_url("  http://example.com/x  ").is_ok());
    for bad in [
        "",
        "example.com/paper.jar",
        "ftp://example.com/x",
        "file:///etc/passwd",
        "https://user:pass@example.com/x",
        "https://user@example.com/x",
        "javascript:alert(1)",
    ] {
        assert!(check_download_url(bad).is_err(), "{bad}");
    }
    let long = format!("https://example.com/{}", "a".repeat(2048));
    assert!(check_download_url(&long).is_err());
}

#[test]
fn only_public_addresses() {
    let public = |s: &str| is_public_ip(s.parse().unwrap());
    assert!(public("1.1.1.1"));
    assert!(public("93.184.216.34"));
    assert!(public("2606:4700:4700::1111"));
    for private in [
        "127.0.0.1",
        "10.0.0.5",
        "172.16.3.4",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "::1",
        "::",
        "fe80::1",
        "fd00::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "64:ff9b::a00:1",
        "ff02::1",
    ] {
        assert!(!public(private), "{private}");
    }
}

#[test]
fn download_names() {
    let url = |s: &str| reqwest::Url::parse(s).unwrap();
    assert_eq!(
        download_name(&url("https://x.io/v2/paper-1.21.jar?token=1"), None).unwrap(),
        "paper-1.21.jar"
    );
    assert_eq!(
        download_name(&url("https://x.io/My%20World.zip"), None).unwrap(),
        "My World.zip"
    );
    assert_eq!(
        download_name(&url("https://x.io/a.jar"), Some("  b.jar ")).unwrap(),
        "b.jar"
    );
    assert_eq!(
        download_name(&url("https://x.io/a.jar"), Some("")).unwrap(),
        "a.jar"
    );
    // No file name in the address, or a name that isn't one.
    assert!(download_name(&url("https://x.io/"), None).is_err());
    assert!(download_name(&url("https://x.io/a%2Fb"), None).is_err());
    assert!(download_name(&url("https://x.io/a.jar"), Some("../x")).is_err());
    assert!(download_name(&url("https://x.io/a.jar"), Some(".raptr-download-1")).is_err());
    assert_eq!(percent_decode("100%"), "100%");
    assert_eq!(percent_decode("%zz%41"), "%zzA");
}

#[test]
fn taken_download_names_get_a_number() {
    let (_dir, paths) = server();
    let root = paths.server("s");
    assert_eq!(free_download_name(&root, "paper.jar"), "paper.jar");
    std::fs::write(root.join("paper.jar"), b"x").unwrap();
    assert_eq!(free_download_name(&root, "paper.jar"), "paper (2).jar");
    std::fs::write(root.join("paper (2).jar"), b"x").unwrap();
    assert_eq!(free_download_name(&root, "paper.jar"), "paper (3).jar");
}

#[test]
fn downloads_refuse_this_computer() {
    let (_dir, paths) = server();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let none = |_: UrlDownloadProgress| {};
    let go = std::sync::atomic::AtomicBool::new(false);
    let timeout = std::time::Duration::from_secs(1);
    for url in [
        "http://127.0.0.1:9/x.jar",
        "http://[::1]:9/x.jar",
        "http://localhost:9/x.jar",
        "http://10.1.2.3/x.jar",
    ] {
        let result = rt.block_on(download_url(
            timeout, &paths, "s", "", url, None, &go, &none,
        ));
        let message = result.unwrap_err().to_string();
        assert!(message.contains("private network"), "{url}: {message}");
    }
    // Bad folders and names are refused before anything is fetched.
    assert!(
        rt.block_on(download_url(
            timeout,
            &paths,
            "s",
            "../x",
            "https://x.io/a",
            None,
            &go,
            &none
        ))
        .is_err()
    );
    assert!(
        rt.block_on(download_url(
            timeout,
            &paths,
            "s",
            "",
            "https://x.io/",
            None,
            &go,
            &none
        ))
        .is_err()
    );
    // Nothing was left behind.
    assert_eq!(std::fs::read_dir(paths.server("s")).unwrap().count(), 0);
}

#[test]
fn stays_inside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    std::fs::create_dir_all(paths.server("s/plugins")).unwrap();
    std::fs::write(paths.server("s").join("server.properties"), "motd=hi\n").unwrap();
    std::fs::write(dir.path().join("secret.txt"), "no").unwrap();

    assert!(resolve(&paths, "s", "../secret.txt").is_err());
    assert!(resolve(&paths, "s", "/etc/passwd").is_err());
    assert_eq!(
        read(&paths, "s", "server.properties", false)
            .unwrap()
            .content,
        "motd=hi\n"
    );
    write_text(&paths, "s", "server.properties", "motd=bye\n").unwrap();
    assert_eq!(
        read(&paths, "s", "server.properties", false)
            .unwrap()
            .content,
        "motd=bye\n"
    );

    let list = list(&paths, "s", "").unwrap();
    assert_eq!(list[0].name, "plugins");
    assert!(list[0].is_dir);
    assert_eq!(list[1].path, "server.properties");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            dir.path().join("secret.txt"),
            paths.server("s").join("link"),
        )
        .unwrap();
        assert!(read(&paths, "s", "link", false).is_err());
    }
}

#[test]
fn reads_text_binary_and_base64() {
    let (_dir, paths) = server();
    let root = paths.server("s");
    std::fs::write(root.join("motd.txt"), "hi\n").unwrap();
    std::fs::write(root.join("icon.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    std::fs::write(root.join("latin1.txt"), b"caf\xe9").unwrap();

    let text = read(&paths, "s", "motd.txt", false).unwrap();
    assert_eq!(text.content, "hi\n");
    assert_eq!(text.size, 3);
    assert!(!text.binary && !text.base64);
    assert!(text.modified.is_some());

    // A binary file read as text is empty and marked, not an error.
    let png = read(&paths, "s", "icon.png", false).unwrap();
    assert!(png.binary);
    assert_eq!(png.content, "");
    assert_eq!(png.size, 16);
    assert!(read(&paths, "s", "latin1.txt", false).unwrap().binary);

    let b64 = read(&paths, "s", "icon.png", true).unwrap();
    assert!(b64.binary && b64.base64);
    assert_eq!(b64.content, "iVBORw0KGgoAAAANSUhEUg==");

    // Only the first 8 KB decide whether it's binary.
    let mut late = vec![b'a'; SNIFF_BYTES];
    late.push(0);
    assert!(!looks_binary(&late));
    assert!(looks_binary(b"a\0b"));

    assert!(
        read(&paths, "s", "", false).is_err(),
        "a folder isn't a file"
    );
}

#[test]
fn reads_are_capped() {
    let (_dir, paths) = server();
    let root = paths.server("s");
    let big = std::fs::File::create(root.join("big.log")).unwrap();
    big.set_len(MAX_EDIT_BYTES + 1).unwrap();
    let message = read(&paths, "s", "big.log", false).unwrap_err().to_string();
    assert!(message.contains("too big"), "{message}");
    // As base64 it's allowed up to 8 MB.
    assert!(read(&paths, "s", "big.log", true).is_ok());
    big.set_len(MAX_BASE64_BYTES + 1).unwrap();
    assert!(read(&paths, "s", "big.log", true).is_err());
}

#[test]
fn writes_refuse_a_file_changed_since_it_was_read() {
    let (_dir, paths) = server();
    let root = paths.server("s");
    std::fs::write(root.join("server.properties"), "motd=a\n").unwrap();
    let opened = read(&paths, "s", "server.properties", false)
        .unwrap()
        .modified
        .unwrap()
        .to_rfc3339();

    // Unchanged: it saves and says when.
    let saved = write_unless_changed(&paths, "s", "server.properties", "motd=b\n", Some(&opened))
        .unwrap()
        .unwrap();

    // Someone else saves meanwhile.
    let file = std::fs::File::options()
        .write(true)
        .open(root.join("server.properties"))
        .unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    let stale = saved.to_rfc3339();
    let error = write_unless_changed(&paths, "s", "server.properties", "motd=c\n", Some(&stale))
        .unwrap_err();
    assert!(matches!(error, Error::Conflict(_)), "{error}");
    assert!(error.to_string().contains("changed since you opened it"));
    assert_eq!(
        std::fs::read_to_string(root.join("server.properties")).unwrap(),
        "motd=b\n"
    );

    // Without a time it just saves.
    write_unless_changed(&paths, "s", "server.properties", "motd=d\n", None).unwrap();

    // A file opened, then renamed or deleted, isn't quietly put back.
    let gone = write_unless_changed(&paths, "s", "new.txt", "x", Some(&stale)).unwrap_err();
    assert!(matches!(gone, Error::Conflict(_)), "{gone}");
    assert!(!root.join("new.txt").exists());
    write_unless_changed(&paths, "s", "new.txt", "x", None).unwrap();
    assert!(write_unless_changed(&paths, "s", "new.txt", "x", Some("yesterday")).is_err());
}

#[test]
fn exports_never_replace() {
    let (dir, paths) = server();
    let root = paths.server("s");
    std::fs::create_dir_all(root.join("world/region")).unwrap();
    std::fs::write(root.join("world/level.dat"), "w").unwrap();
    std::fs::write(root.join("ops.json"), "[]").unwrap();
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("ops.json"), "mine").unwrap();

    let written = export(&paths, "s", &["world".into(), "ops.json".into()], &out).unwrap();
    assert_eq!(written, vec![out.join("world"), out.join("ops (2).json")]);
    assert_eq!(
        std::fs::read_to_string(out.join("ops.json")).unwrap(),
        "mine"
    );
    assert_eq!(
        std::fs::read_to_string(out.join("world/level.dat")).unwrap(),
        "w"
    );
    assert!(out.join("world/region").is_dir());

    // Not into a file, not out of the folder, not into itself.
    assert!(export(&paths, "s", &["ops.json".into()], &out.join("ops.json")).is_err());
    assert!(export(&paths, "s", &["../secret".into()], &out).is_err());
    assert!(export(&paths, "s", &["".into()], &out).is_err());
    assert!(export(&paths, "s", &["world".into()], &root.join("world/region")).is_err());
}

#[test]
fn sftp_imports_never_replace_or_escape() {
    let (dir, paths) = server();
    let real_root = paths.server("s").canonicalize().unwrap();
    std::fs::write(real_root.join("ops.json"), "mine").unwrap();

    // Already there: left alone.
    assert!(
        sftp::place_file(&real_root, &real_root.join("ops.json"))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        std::fs::read_to_string(real_root.join("ops.json")).unwrap(),
        "mine"
    );
    // New, in a new folder: made.
    let new = real_root.join("plugins/a/b.jar");
    assert!(sftp::place_file(&real_root, &new).unwrap().is_some());
    assert!(new.is_file());

    #[cfg(unix)]
    {
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, real_root.join("link")).unwrap();
        assert!(sftp::place_file(&real_root, &real_root.join("link/x.txt")).is_err());
        assert!(!outside.join("x.txt").exists());
        // A link where the file would go is never written through.
        std::os::unix::fs::symlink(outside.join("y.txt"), real_root.join("y.txt")).unwrap();
        assert!(
            sftp::place_file(&real_root, &real_root.join("y.txt"))
                .unwrap()
                .is_none()
        );
        assert!(!outside.join("y.txt").exists());
    }
    drop(dir);
}

#[test]
fn sftp_names_hosts_and_fingerprints() {
    assert_eq!(sftp::local_name("/srv/mc/world/").unwrap(), "world");
    assert_eq!(sftp::local_name("plugins").unwrap(), "plugins");
    assert_eq!(sftp::local_name("/").unwrap(), "import");
    assert!(sftp::local_name("/srv/..").is_err());

    assert!(sftp::check_host("nas.local", 22).is_ok());
    assert!(sftp::check_host("192.168.1.20", 2222).is_ok());
    for bad in ["", "  ", "user@host", "a b", "host/path"] {
        assert!(sftp::check_host(bad, 22).is_err(), "{bad}");
    }
    assert!(sftp::check_host("host", 0).is_err());

    let fp = "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU";
    assert!(sftp::same_fingerprint(
        fp,
        "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
    ));
    assert!(sftp::same_fingerprint(fp, &format!("  {fp}\n")));
    assert!(!sftp::same_fingerprint(
        fp,
        "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFV"
    ));
    assert!(!sftp::same_fingerprint("", ""));
    assert!(!sftp::same_fingerprint("SHA256:", "SHA256:"));

    let login = sftp::Login {
        host: "nas.local".into(),
        port: 22,
        user: "steve".into(),
        password: Some("hunter2".into()),
        private_key: Some("-----BEGIN OPENSSH PRIVATE KEY-----".into()),
        passphrase: Some("secret".into()),
        public_only: false,
    };
    let shown = format!("{login:?}");
    assert!(!shown.contains("hunter2") && !shown.contains("BEGIN") && !shown.contains("secret"));
    assert_eq!(login.label("/srv/mc"), "steve@nas.local:/srv/mc");
    assert!(login.check().is_ok());
    let no_secret = sftp::Login {
        password: None,
        private_key: Some("  ".into()),
        ..login
    };
    assert!(no_secret.check().is_err());
}

/// A Raptr Cloud caller's SFTP import reaches only public addresses, as files_pull does.
#[tokio::test]
async fn sftp_from_cloud_reaches_only_public_addresses() {
    for host in [
        "127.0.0.1",
        "localhost",
        "192.168.1.10",
        "10.0.0.2",
        "[::1]",
    ] {
        let err = sftp::host_key(host, 22, true)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("private network"), "{host}: {err}");
    }
}

#[test]
fn transfers_are_listed_cancelled_and_pruned() {
    use std::time::{Duration, Instant};
    use transfers::*;

    let mut reg = Registry::default();
    let t0 = Instant::now();
    let (a, a_cancel) = reg.start("s", TransferKind::Link, "https://x.io/a.jar", "", t0);
    let (b, _) = reg.start("s", TransferKind::Sftp, "steve@nas:/srv", "plugins", t0);
    let (other, _) = reg.start("t", TransferKind::Link, "https://x.io/b.jar", "", t0);

    reg.update(a, |t| {
        t.done = 10;
        t.total = Some(100);
    });
    let list = reg.list("s", t0);
    assert_eq!(list.iter().map(|t| t.job).collect::<Vec<_>>(), vec![b, a]);
    assert_eq!(list[1].done, 10);
    assert_eq!(list[1].state, TransferState::Running);

    // Only that server's running jobs can be cancelled.
    assert!(!reg.cancel("s", other));
    assert!(reg.cancel("s", a));
    assert!(a_cancel.load(std::sync::atomic::Ordering::Relaxed));
    reg.finish(a, Some("Cancelled.".into()), t0);
    reg.finish(b, Some("Connection refused".into()), t0);
    assert!(!reg.cancel("s", a), "it isn't running any more");
    let list = reg.list("s", t0);
    assert_eq!(list[0].state, TransferState::Failed);
    assert_eq!(list[0].error.as_deref(), Some("Connection refused"));
    assert_eq!(list[1].state, TransferState::Cancelled);
    assert_eq!(list[1].error, None);

    // Finished ones stay a while; a finished job no longer changes.
    reg.update(a, |t| t.done = 99);
    assert_eq!(reg.list("s", t0)[1].done, 10);
    let later = t0 + KEEP_FINISHED - Duration::from_secs(1);
    assert_eq!(reg.list("s", later).len(), 2);
    let much_later = t0 + KEEP_FINISHED + Duration::from_secs(1);
    assert!(reg.list("s", much_later).is_empty());
    // Running ones are never pruned.
    assert_eq!(reg.list("t", much_later).len(), 1);
    reg.finish(other, None, much_later);
    assert_eq!(reg.list("t", much_later)[0].state, TransferState::Done);
}

#[test]
fn the_settings_file_isnt_changed_as_a_file() {
    let (_dir, paths) = server();
    let root = paths.server("s");
    std::fs::write(root.join("raptr.toml"), "name = \"S\"\n").unwrap();
    std::fs::create_dir_all(root.join("plugins")).unwrap();
    assert!(write_text(&paths, "s", "raptr.toml", "backend = \"native\"").is_err());
    assert!(write_text(&paths, "s", "./RAPTR.toml", "x").is_err());
    assert!(rename(&paths, "s", "raptr.toml", "old.toml").is_err());
    assert!(move_into(&paths, "s", &["raptr.toml".into()], "plugins").is_err());
    assert!(crate::storage::trash::delete(&paths, "s", &["raptr.toml".into()]).is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("raptr.toml")).unwrap(),
        "name = \"S\"\n"
    );
    // Reading it, and a raptr.toml deeper in, are fine.
    assert!(read(&paths, "s", "raptr.toml", false).is_ok());
    write_text(&paths, "s", "plugins/raptr.toml", "x").unwrap();
}

/// An archive unpacked at the top of the folder can't bring its own settings, in any
/// case or with Windows' dropped trailing dots, and a zip's links don't come out.
#[test]
fn extracting_never_replaces_the_settings() {
    use std::io::Write;
    let (_dir, paths) = server();
    let root = paths.server("s");
    std::fs::write(root.join("raptr.toml"), "name = \"S\"\n").unwrap();

    let mut zip = zip::ZipWriter::new(std::fs::File::create(root.join("a.zip")).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for name in [
        "raptr.toml",
        "RAPTR.TOML",
        "Raptr.toml. ",
        "./raptr.toml",
        "ok.txt",
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(b"backend = \"native\"").unwrap();
    }
    zip.add_symlink("link", "/etc/passwd", options).unwrap();
    zip.finish().unwrap();
    assert_eq!(extract(&paths, "s", "a.zip").unwrap(), 1);
    assert!(root.join("ok.txt").is_file());
    assert!(std::fs::symlink_metadata(root.join("link")).is_err());

    let mut tar = tar::Builder::new(std::fs::File::create(root.join("a.tar")).unwrap());
    for name in ["raptr.toml", "./RAPTR.toml", "fine.txt"] {
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, name, &b"bad"[..]).unwrap();
    }
    tar.finish().unwrap();
    drop(tar);
    assert_eq!(extract(&paths, "s", "a.tar").unwrap(), 1);
    assert!(root.join("fine.txt").is_file());

    // Every name above was refused, whatever the disk does with case.
    let mut found = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().starts_with("raptr"))
        .collect::<Vec<_>>();
    found.sort();
    assert_eq!(found, ["raptr.toml"]);
    assert_eq!(
        std::fs::read_to_string(root.join("raptr.toml")).unwrap(),
        "name = \"S\"\n"
    );
}

#[test]
fn egg_paths_stay_inside() {
    for good in ["mods", "BepInEx/plugins", "./config"] {
        assert!(plain_rel(good), "{good}");
    }
    for bad in [
        "",
        "/etc",
        "../x",
        "a/../../x",
        "C:/Windows",
        "C:x",
        "\\\\server\\share",
        "a\\b",
    ] {
        assert!(!plain_rel(bad), "{bad}");
    }
}

#[cfg(unix)]
#[test]
fn editing_a_script_keeps_it_runnable() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, paths) = server();
    let file = paths.server("s").join("start.sh");
    std::fs::write(&file, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    write_text(&paths, "s", "start.sh", "#!/bin/sh\necho hi\n").unwrap();
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

/// Names a person types are refused when Windows would read them as something else:
/// a drive or stream (`:`), a control character, a trailing dot or space, or a device,
/// on every computer, so a folder can move between them.
#[test]
fn names_windows_reads_otherwise_are_refused_everywhere() {
    for bad in [
        "C:evil",
        "c:",
        "a:b",
        "file.txt:stream",
        "tab\there",
        "bell\u{7}",
        "name.",
        "name..",
        "...",
        "CON",
        "con",
        "Nul.txt",
        "aux.tar.gz",
        "PRN",
        "COM1",
        "com9.log",
        "LPT1",
        "lpt9.txt",
        "COM\u{b9}",
        "CONIN$",
        "nul .txt",
    ] {
        assert!(check_name(bad).is_err(), "{bad:?}");
    }
    for good in [
        "server.properties",
        ".env",
        "CONSOLE.log",
        "console",
        "nullable.txt",
        "COM10",
        "LPT0x",
        "aux-world",
        "a.b.c",
        "  spaced out  ",
    ] {
        assert!(check_name(good).is_ok(), "{good:?}");
    }
    // Every way in that takes a typed name refuses them.
    let (_dir, paths) = server();
    std::fs::write(paths.server("s").join("a.txt"), "x").unwrap();
    for bad in ["C:evil", "NUL", "x."] {
        assert!(create_file(&paths, "s", "", bad).is_err(), "{bad}");
        assert!(create_folder(&paths, "s", "", bad).is_err(), "{bad}");
        assert!(rename(&paths, "s", "a.txt", bad).is_err(), "{bad}");
        assert!(
            compress(
                &paths,
                "s",
                "",
                &["a.txt".into()],
                ArchiveFormat::Zip,
                Some(bad)
            )
            .is_err(),
            "{bad}"
        );
    }
    let url = reqwest::Url::parse("https://example.com/C%3Aevil").unwrap();
    assert!(download_name(&url, None).is_err());
    assert!(download_name(&url, Some("CON.jar")).is_err());
}

/// Joined paths never leave the folder by their spelling: no root, drive or `..`.
#[test]
fn joined_paths_stay_in_the_folder() {
    let dir = Path::new("base");
    assert_eq!(join_inside(dir, "a/./b").unwrap(), Path::new("base/a/b"));
    assert_eq!(join_inside(dir, "").unwrap(), Path::new("base"));
    for bad in ["../x", "a/../../x", "/etc/passwd", "a/.."] {
        assert!(join_inside(dir, bad).is_err(), "{bad}");
    }
    let (_dir, paths) = server();
    assert_eq!(resolve(&paths, "s", ".").unwrap(), paths.server("s"));
    assert!(resolve(&paths, "s", "../t").is_err());
}

/// On Windows, `C:evil` would make `join` leave the folder for drive C, `C:\x` is a
/// whole other path, `a:b` is a stream and `NUL` a device: every way in refuses them.
#[cfg(windows)]
#[test]
fn windows_drives_streams_and_devices_are_refused() {
    let (dir, paths) = server();
    let base = Path::new(r"C:\base");
    for bad in [
        "C:evil",
        r"C:\evil",
        "C:/evil",
        r"\\server\share\x",
        r"\\?\C:\x",
        r"\evil",
        "a:b",
        "plugins/a.txt:stream",
        "NUL",
        "plugins/con.txt",
        "name.",
        "name ",
        r"a\..\..\x",
    ] {
        assert!(join_inside(base, bad).is_err(), "{bad}");
        assert!(resolve(&paths, "s", bad).is_err(), "{bad}");
    }
    assert!(join_inside(base, r"plugins\LuckPerms\config.yml").is_ok());
    // Nothing lands outside the server's folder, nor in the working folder's drive.
    let root = paths.server("s");
    std::fs::write(root.join("a.txt"), "x").unwrap();
    for bad in ["C:evil", "D:evil", "a.txt:stream"] {
        assert!(create_file(&paths, "s", "", bad).is_err(), "{bad}");
        assert!(create_folder(&paths, "s", "", bad).is_err(), "{bad}");
        assert!(rename(&paths, "s", "a.txt", bad).is_err(), "{bad}");
        assert!(write_text(&paths, "s", bad, "x").is_err(), "{bad}");
    }
    assert!(root.join("a.txt").is_file());
    assert!(!Path::new("evil").exists());
    // Archives naming a drive or a device skip those entries.
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(root.join("w.zip")).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for name in ["C:evil.txt", "nul.txt", "ok.txt", "x.txt:stream"] {
        zip.start_file(name, options).unwrap();
        zip.write_all(b"x").unwrap();
    }
    zip.finish().unwrap();
    // A leading drive is dropped (the zip crate's own rule), so that entry lands
    // inside; the device and the stream are skipped.
    assert_eq!(extract(&paths, "s", "w.zip").unwrap(), 2);
    assert!(root.join("ok.txt").is_file());
    assert!(root.join("evil.txt").is_file());
    assert!(!dir.path().join("evil.txt").exists());
    assert!(!root.join("x.txt").exists());
}

/// A broken symlink planted where a copy would go is never written through: the copy
/// takes another name, and nothing appears where the link points.
#[cfg(unix)]
#[test]
fn copies_never_write_through_a_planted_link() {
    let (dir, paths) = server();
    let root = paths.server("s");
    let target = dir.path().join("host-file");
    std::fs::write(root.join("ops.json"), "[]").unwrap();
    std::os::unix::fs::symlink(&target, root.join("ops copy.json")).unwrap();
    assert_eq!(
        duplicate(&paths, "s", "ops.json").unwrap(),
        "ops copy 2.json"
    );
    assert!(!target.exists());
    assert_eq!(
        std::fs::read_to_string(root.join("ops copy 2.json")).unwrap(),
        "[]"
    );
    // Import: a link named like what comes in is skipped over too.
    let source = dir.path().join("from/world.dat");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "world").unwrap();
    std::os::unix::fs::symlink(&target, root.join("world.dat")).unwrap();
    assert_eq!(
        import(&paths, "s", "", std::slice::from_ref(&source)).unwrap(),
        ["world (2).dat"]
    );
    assert!(!target.exists());
    // A folder copied into a fresh name never goes into a planted link either.
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(root.join("plugins")).unwrap();
    std::fs::write(root.join("plugins/a.yml"), "a").unwrap();
    assert!(copy_new(&root.join("plugins"), &outside).is_err());
    assert!(!outside.join("a.yml").exists());
    // And an archive's name.
    std::os::unix::fs::symlink(&target, root.join("pack.zip")).unwrap();
    assert_eq!(
        compress(
            &paths,
            "s",
            "",
            &["plugins".into()],
            ArchiveFormat::Zip,
            Some("pack")
        )
        .unwrap(),
        "pack-2.zip"
    );
    assert!(!target.exists());
}

/// Links in a tar (symbolic and hard) don't come out, as for a zip: one could point
/// anywhere on the computer.
#[cfg(unix)]
#[test]
fn tar_links_are_skipped() {
    let (dir, paths) = server();
    let root = paths.server("s");
    let secret = dir.path().join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let mut tar = tar::Builder::new(std::fs::File::create(root.join("l.tar")).unwrap());
    for (name, kind, link) in [
        ("sym", tar::EntryType::Symlink, secret.to_str().unwrap()),
        ("hard", tar::EntryType::Link, secret.to_str().unwrap()),
        ("rel", tar::EntryType::Symlink, "../../secret.txt"),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(0);
        header.set_mode(0o777);
        tar.append_link(&mut header, name, link).unwrap();
    }
    let mut header = tar::Header::new_gnu();
    header.set_size(2);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, "run.sh", &b"hi"[..]).unwrap();
    tar.finish().unwrap();
    drop(tar);
    assert_eq!(extract(&paths, "s", "l.tar").unwrap(), 1);
    for name in ["sym", "hard", "rel"] {
        assert!(
            std::fs::symlink_metadata(root.join(name)).is_err(),
            "{name}"
        );
    }
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(root.join("run.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    // A file in the tar written where a link was planted replaces the link.
    std::os::unix::fs::symlink(&secret, root.join("run.sh.bak")).unwrap();
    std::fs::remove_file(root.join("run.sh")).unwrap();
    std::os::unix::fs::symlink(&secret, root.join("run.sh")).unwrap();
    assert_eq!(extract(&paths, "s", "l.tar").unwrap(), 1);
    assert!(!root.join("run.sh").is_symlink());
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");
}

/// The top folder can't be duplicated (into itself).
#[test]
fn the_top_folder_cant_be_duplicated() {
    let (_dir, paths) = server();
    std::fs::write(paths.server("s").join("a.txt"), "x").unwrap();
    for top in ["", ".", "./", "/"] {
        assert!(duplicate(&paths, "s", top).is_err(), "{top:?}");
    }
    assert_eq!(
        std::fs::read_dir(paths.server("s")).unwrap().count(),
        1,
        "nothing was copied"
    );
}

/// An archive that unpacks to more than its budget stops, and one with too many
/// entries isn't unpacked.
#[test]
fn archive_bombs_stop() {
    use std::io::Read;
    let mut limited = Budget::new(std::io::repeat(0).take(10), 9);
    let mut out = Vec::new();
    assert!(limited.read_to_end(&mut out).is_err());
    let mut fits = Budget::new(std::io::repeat(0).take(10), 10);
    assert_eq!(fits.read_to_end(&mut Vec::new()).unwrap(), 10);
    let mut seen = MAX_ENTRIES - 1;
    assert!(count_entry(&mut seen).is_ok());
    assert!(count_entry(&mut seen).is_err());
    assert!(unpack_budget(Path::new(".")) <= MAX_UNPACKED_BYTES);
}

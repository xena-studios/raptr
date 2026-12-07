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
    let timeout = std::time::Duration::from_secs(1);
    for url in [
        "http://127.0.0.1:9/x.jar",
        "http://[::1]:9/x.jar",
        "http://localhost:9/x.jar",
        "http://10.1.2.3/x.jar",
    ] {
        let result = rt.block_on(download_url(timeout, &paths, "s", "", url, None, &none));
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
        read_text(&paths, "s", "server.properties").unwrap(),
        "motd=hi\n"
    );
    write_text(&paths, "s", "server.properties", "motd=bye\n").unwrap();
    assert_eq!(
        read_text(&paths, "s", "server.properties").unwrap(),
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
        assert!(read_text(&paths, "s", "link").is_err());
    }
}

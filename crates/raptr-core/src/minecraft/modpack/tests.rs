use super::*;
use std::io::Write as _;

const INDEX: &str = r#"{
    "formatVersion": 1,
    "game": "minecraft",
    "versionId": "1.2.0",
    "name": "Test Pack",
    "files": [
        {
            "path": "mods/lithium.jar",
            "hashes": { "sha1": "aa", "sha512": "bb" },
            "env": { "client": "required", "server": "required" },
            "downloads": ["https://cdn.modrinth.com/data/x/lithium.jar"],
            "fileSize": 10
        },
        {
            "path": "mods/sodium.jar",
            "hashes": { "sha1": "cc" },
            "env": { "client": "required", "server": "unsupported" },
            "downloads": ["https://cdn.modrinth.com/data/y/sodium.jar"],
            "fileSize": 10
        },
        {
            "path": "config/x.toml",
            "hashes": { "sha1": "dd" },
            "downloads": ["https://github.com/a/b/x.toml"],
            "fileSize": 1
        }
    ],
    "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.5" }
}"#;

#[test]
fn parses_the_index() {
    let index = Index::parse(INDEX).unwrap();
    assert_eq!(index.name, "Test Pack");
    assert_eq!(index.files.len(), 3);
    let server: Vec<&str> = index
        .files
        .iter()
        .filter(|f| f.for_server())
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(server, ["mods/lithium.jar", "config/x.toml"]);
    assert_eq!(
        index.files[0].checksum(),
        Some(Checksum::Sha512("bb".into()))
    );
    assert_eq!(index.files[1].checksum(), Some(Checksum::Sha1("cc".into())));
    assert!(Index::parse(&INDEX.replace("minecraft\",", "terraria\",")).is_err());
    assert!(Index::parse(&INDEX.replace("\"formatVersion\": 1", "\"formatVersion\": 2")).is_err());
}

fn deps(pairs: &[(&str, &str)]) -> Index {
    let mut index = Index::parse(INDEX).unwrap();
    index.dependencies = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    index
}

#[test]
fn maps_loaders_to_recipes() {
    let fabric = deps(&[("minecraft", "1.21.1"), ("fabric-loader", "0.16.5")])
        .requirements()
        .unwrap();
    assert_eq!(fabric.loader, Loader::Fabric);
    assert_eq!(fabric.loader.recipe(), "minecraft-fabric");
    assert_eq!(fabric.minecraft, "1.21.1");
    assert_eq!(fabric.loader_version, "0.16.5");

    let forge = deps(&[("minecraft", "1.20.1"), ("forge", "47.3.0")])
        .requirements()
        .unwrap();
    assert_eq!(forge.loader.recipe(), "minecraft-forge");
    assert_eq!(forge.loader_version, "47.3.0");

    let neo = deps(&[("minecraft", "1.21.1"), ("neoforge", "21.1.77")])
        .requirements()
        .unwrap();
    assert_eq!(neo.loader.recipe(), "minecraft-neoforge");
    assert_eq!(neo.loader_version, "21.1.77");

    let quilt = deps(&[("minecraft", "1.20.1"), ("quilt-loader", "0.26.0")]).requirements();
    assert!(quilt.unwrap_err().to_string().contains("Quilt"));
    assert!(deps(&[("fabric-loader", "0.16.5")]).requirements().is_err());
    assert!(deps(&[("minecraft", "1.21.1")]).requirements().is_err());

    let names = ["fabric".to_string(), "quilt".into(), "neoforge".into()];
    assert_eq!(loaders_of(&names), [Loader::Fabric, Loader::Neoforge]);
}

#[test]
fn validates_paths() {
    assert_eq!(
        safe_path("mods/lithium.jar"),
        Some(PathBuf::from("mods/lithium.jar"))
    );
    assert_eq!(
        safe_path("./config/a.toml"),
        Some(PathBuf::from("config/a.toml"))
    );
    for bad in [
        "",
        "/etc/passwd",
        "../x.jar",
        "mods/../../x.jar",
        "mods/..",
        "C:/Windows/x.dll",
        "c:x",
        "mods\\..\\x.jar",
        "\\\\server\\share",
        ".",
        "raptr.toml",
        "RAPTR.TOML",
        "Raptr.Toml",
        "raptr.toml.",
        "raptr.toml ",
    ] {
        assert_eq!(safe_path(bad), None, "{bad}");
    }
}

#[test]
fn only_allowed_hosts() {
    assert!(allowed_url("https://cdn.modrinth.com/data/a/b.jar"));
    assert!(allowed_url(
        "https://github.com/a/b/releases/download/1/x.jar"
    ));
    assert!(allowed_url("https://raw.githubusercontent.com/a/b/main/x"));
    assert!(allowed_url("https://gitlab.com/a/b/x.jar"));
    assert!(!allowed_url("http://cdn.modrinth.com/data/a/b.jar"));
    assert!(!allowed_url("https://evil.com/x.jar"));
    assert!(!allowed_url("https://cdn.modrinth.com.evil.com/x.jar"));
    assert!(!allowed_url("https://github.com@evil.com/x.jar"));
    assert!(!allowed_url("not a url"));
}

#[test]
fn extracts_overrides_safely() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("pack.mrpack");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, body) in [
        ("modrinth.index.json", INDEX),
        ("overrides/config/a.toml", "client"),
        ("overrides/server.properties", "motd=pack"),
        ("server-overrides/config/a.toml", "server"),
        ("overrides/../escape.txt", "no"),
        ("client-overrides/options.txt", "no"),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();

    assert_eq!(read_index(&archive).unwrap().name, "Test Pack");
    let server = dir.path().join("server");
    std::fs::create_dir_all(&server).unwrap();
    assert_eq!(extract_overrides(&archive, &server).unwrap(), 3);
    // server-overrides win over overrides.
    assert_eq!(
        std::fs::read_to_string(server.join("config/a.toml")).unwrap(),
        "server"
    );
    assert!(server.join("server.properties").exists());
    assert!(!dir.path().join("escape.txt").exists());
    assert!(!server.join("options.txt").exists());
}

/// A folder the server swapped for a symlink can't send override files outside it.
#[cfg(unix)]
#[test]
fn overrides_never_go_through_a_planted_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("pack.mrpack");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, body) in [
        ("modrinth.index.json", INDEX),
        ("overrides/config/a.toml", "pack"),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let server = dir.path().join("server");
    std::fs::create_dir_all(&server).unwrap();
    std::os::unix::fs::symlink(&outside, server.join("config")).unwrap();
    assert!(extract_overrides(&archive, &server).is_err());
    assert!(!outside.join("a.toml").exists());
}

fn write_pack(path: &Path, index: &str) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("modrinth.index.json", options).unwrap();
    zip.write_all(index.as_bytes()).unwrap();
    zip.start_file("overrides/config/a.toml", options).unwrap();
    zip.write_all(b"pack").unwrap();
    zip.finish().unwrap();
}

/// A .mrpack from a file is copied into the cache by its hash (once), planned from its
/// index, and installs from there; the original is left alone.
#[test]
fn a_pack_from_a_file_is_kept_and_planned() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().join("data"));
    let file = dir.path().join("My Pack 1.2.mrpack");
    write_pack(&file, INDEX);

    let plan = plan_file(&paths, &file).unwrap();
    assert_eq!(plan.modpack.title, "Test Pack");
    assert_eq!(plan.modpack.version_number, "1.2.0");
    assert_eq!(plan.recipe, "minecraft-fabric");
    assert_eq!(plan.minecraft, "1.21.1");
    assert_eq!(plan.loader_version, "0.16.5");
    assert_eq!((plan.server_files, plan.client_only), (2, 1));
    let name = plan.modpack.file.clone().unwrap();
    assert!(
        name.starts_with("file-") && name.ends_with(".mrpack"),
        "{name}"
    );
    let kept = local_pack(&paths, &name).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), std::fs::read(&file).unwrap());
    assert!(file.exists(), "the original stays");

    // The same file again is the same copy; the settings name it.
    assert_eq!(plan_file(&paths, &file).unwrap().modpack.file, Some(name));
    let toml = toml::to_string(&plan.modpack).unwrap();
    assert!(toml.contains("file = "), "{toml}");
    // A pack from Modrinth doesn't say "file" at all.
    let from_modrinth = ModpackRef {
        file: None,
        ..plan.modpack.clone()
    };
    assert!(!toml::to_string(&from_modrinth).unwrap().contains("file"));
}

#[test]
fn a_file_that_isnt_a_pack_is_refused_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().join("data"));
    let text = dir.path().join("notes.mrpack");
    std::fs::write(&text, "not a zip").unwrap();
    assert!(plan_file(&paths, &text).is_err());
    assert!(text.exists());

    // A zip without an index, or a Quilt pack: refused, and nothing cached.
    let zip = dir.path().join("other.mrpack");
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
    writer
        .start_file("readme.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.finish().unwrap();
    assert!(plan_file(&paths, &zip).is_err());
    assert!(zip.exists());
    let quilt = dir.path().join("quilt.mrpack");
    write_pack(&quilt, &INDEX.replace("fabric-loader", "quilt-loader"));
    let err = plan_file(&paths, &quilt).unwrap_err().to_string();
    assert!(err.contains("Quilt"), "{err}");
    assert!(
        plan_file(&paths, dir.path()).is_err(),
        "a folder isn't a pack"
    );
}

#[test]
fn only_kept_pack_names_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    for name in [
        "../x.mrpack",
        "file-.mrpack",
        "file-zz.mrpack",
        "x.mrpack",
        "file-ab",
    ] {
        assert!(local_pack(&paths, name).is_err(), "{name}");
    }
    assert!(local_pack(&paths, "file-ab.mrpack").is_err(), "not there");
}

use std::io::Write;
use std::path::Path;

use super::*;

/// Writes `rel` (making folders) with `text`.
fn file(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A jar (a zip) holding these files.
fn jar(root: &Path, name: &str, entries: &[(&str, &str)]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(root.join(name)).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (inside, text) in entries {
        zip.start_file(*inside, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn manifest(class: &str) -> String {
    format!("Manifest-Version: 1.0\nMain-Class: {class}\n")
}

#[test]
fn paper_by_jar_name_with_port_memory_and_eula() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    jar(root, "paper-1.21.4-232.jar", &[]);
    file(
        root,
        "server.properties",
        "#Minecraft\nserver-port=25570\nmotd=Our server\n",
    );
    file(root, "eula.txt", "eula=true\n");
    file(
        root,
        "start.sh",
        "#!/bin/sh\njava -Xms1G -Xmx6G -jar paper-1.21.4-232.jar nogui\n",
    );
    file(root, "world/level.dat", "x");
    file(root, "plugins/Essentials.jar", "x");
    let d = detect(root).unwrap();
    assert_eq!(d.kind, Kind::Paper);
    assert_eq!(d.kind.recipe(), "minecraft-paper");
    assert_eq!(d.version.as_deref(), Some("1.21.4"));
    assert_eq!(d.jar.as_deref(), Some("paper-1.21.4-232.jar"));
    assert_eq!(d.port, Some(25570));
    assert_eq!(d.memory_mb, Some(6144));
    assert_eq!(d.motd.as_deref(), Some("Our server"));
    assert!(d.eula);
}

#[test]
fn paper_by_paperclip_manifest_and_version_json() {
    let dir = tempfile::tempdir().unwrap();
    jar(
        dir.path(),
        "server.jar",
        &[
            (
                "META-INF/MANIFEST.MF",
                &manifest("io.papermc.paperclip.Main"),
            ),
            ("version.json", r#"{"id": "1.20.6", "name": "1.20.6"}"#),
        ],
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Paper);
    assert_eq!(d.version.as_deref(), Some("1.20.6"));
}

#[test]
fn purpur_and_folia_and_spigot() {
    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "server.jar", &[]);
    file(dir.path(), "purpur.yml", "x");
    file(dir.path(), "versions/1.21.1/purpur-1.21.1.jar", "x");
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Purpur);
    assert_eq!(d.version.as_deref(), Some("1.21.1"));

    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "folia-1.21.4-6.jar", &[]);
    let d = detect(dir.path()).unwrap();
    assert_eq!(
        (d.kind, d.version.as_deref()),
        (Kind::Folia, Some("1.21.4"))
    );

    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "spigot-1.20.4.jar", &[]);
    file(dir.path(), "spigot.yml", "x");
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Spigot);
    assert_eq!(d.kind.recipe(), "minecraft-paper");
    assert_eq!(d.version.as_deref(), Some("1.20.4"));
    assert!(!d.notes.is_empty());
}

#[test]
fn fabric_by_launcher_jar() {
    let dir = tempfile::tempdir().unwrap();
    jar(
        dir.path(),
        "fabric-server-mc.1.21.4-loader.0.16.10-launcher.1.0.1.jar",
        &[],
    );
    file(dir.path(), "mods/lithium.jar", "x");
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Fabric);
    assert_eq!(d.version.as_deref(), Some("1.21.4"));
    assert_eq!(d.loader_version.as_deref(), Some("0.16.10"));
}

#[test]
fn fabric_by_launch_jar_reads_the_vanilla_jar() {
    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "fabric-server-launch.jar", &[]);
    file(
        dir.path(),
        "fabric-server-launcher.properties",
        "serverJar=vanilla.jar\n",
    );
    jar(
        dir.path(),
        "vanilla.jar",
        &[("version.json", r#"{"id":"1.20.1"}"#)],
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Fabric);
    assert_eq!(d.version.as_deref(), Some("1.20.1"));
}

#[test]
fn forge_and_neoforge_by_libraries() {
    let dir = tempfile::tempdir().unwrap();
    file(
        dir.path(),
        "libraries/net/minecraftforge/forge/1.20.1-47.3.0/unix_args.txt",
        "x",
    );
    file(dir.path(), "user_jvm_args.txt", "# Xmx\n-Xmx8G\n");
    file(
        dir.path(),
        "run.sh",
        "java @user_jvm_args.txt @libraries/... \"$@\"\n",
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Forge);
    assert_eq!(d.version.as_deref(), Some("1.20.1"));
    assert_eq!(d.loader_version.as_deref(), Some("47.3.0"));
    assert_eq!(d.memory_mb, Some(8192));

    let dir = tempfile::tempdir().unwrap();
    file(
        dir.path(),
        "libraries/net/neoforged/neoforge/21.1.77/unix_args.txt",
        "x",
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::NeoForge);
    assert_eq!(d.version.as_deref(), Some("1.21.1"));
    assert_eq!(d.loader_version.as_deref(), Some("21.1.77"));
}

#[test]
fn old_forge_runs_its_own_jar() {
    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "forge-1.12.2-14.23.5.2860.jar", &[]);
    jar(dir.path(), "minecraft_server.1.12.2.jar", &[]);
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::CustomJava);
    assert_eq!(d.jar.as_deref(), Some("forge-1.12.2-14.23.5.2860.jar"));
    assert_eq!(d.version.as_deref(), Some("1.12.2"));
}

#[test]
fn vanilla_by_manifest() {
    let dir = tempfile::tempdir().unwrap();
    jar(
        dir.path(),
        "server.jar",
        &[
            (
                "META-INF/MANIFEST.MF",
                &manifest("net.minecraft.bundler.Main"),
            ),
            ("version.json", r#"{"id":"1.21.11"}"#),
        ],
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Vanilla);
    assert_eq!(d.version.as_deref(), Some("1.21.11"));
}

#[test]
fn velocity_with_its_port() {
    let dir = tempfile::tempdir().unwrap();
    jar(dir.path(), "velocity-3.4.0-SNAPSHOT-500.jar", &[]);
    file(
        dir.path(),
        "velocity.toml",
        "config-version = \"2.7\"\nbind = \"0.0.0.0:25600\"\n",
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Velocity);
    assert_eq!(d.version.as_deref(), Some("3.4.0-SNAPSHOT"));
    assert_eq!(d.port, Some(25600));
}

#[test]
fn bedrock_by_its_binary() {
    let dir = tempfile::tempdir().unwrap();
    file(dir.path(), "bedrock_server", "x");
    file(dir.path(), "server.properties", "server-port=19133\n");
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::Bedrock);
    assert_eq!(d.port, Some(19133));
    assert_eq!(d.memory_mb, None);
}

#[test]
fn unknown_jar_is_a_custom_java_server() {
    let dir = tempfile::tempdir().unwrap();
    jar(
        dir.path(),
        "mohist-1.20.1.jar",
        &[("META-INF/MANIFEST.MF", &manifest("com.mohistmc.Main"))],
    );
    jar(dir.path(), "other.jar", &[]);
    file(
        dir.path(),
        "start.bat",
        "java -Xmx3072M -jar mohist-1.20.1.jar\n",
    );
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.kind, Kind::CustomJava);
    assert_eq!(d.kind.recipe(), "minecraft-custom-java");
    assert_eq!(d.jar.as_deref(), Some("mohist-1.20.1.jar"));
    assert_eq!(d.memory_mb, Some(3072));
}

#[test]
fn nothing_to_import() {
    let dir = tempfile::tempdir().unwrap();
    file(dir.path(), "notes.txt", "x");
    assert_eq!(detect(dir.path()), None);
}

#[test]
fn looks_inside_a_single_top_folder() {
    // A Pterodactyl backup or a zip of the folder.
    let dir = tempfile::tempdir().unwrap();
    file(dir.path(), "__MACOSX/x", "x");
    let inner = dir.path().join("my-server");
    std::fs::create_dir_all(&inner).unwrap();
    jar(&inner, "paper-1.21.4-1.jar", &[]);
    let d = detect(dir.path()).unwrap();
    assert_eq!(d.root, inner);
    assert_eq!(d.kind, Kind::Paper);
}

#[test]
fn java_for_minecraft_versions() {
    assert_eq!(java_for("1.12.2"), 8);
    assert_eq!(java_for("1.17.1"), 16);
    assert_eq!(java_for("1.20.4"), 17);
    assert_eq!(java_for("1.20.6"), 21);
    assert_eq!(java_for("1.21.4"), 21);
    assert_eq!(java_for("26.1"), 25);
}

/// Other games are found by their files and made from their library eggs.
#[test]
fn other_games_are_found_by_their_files() {
    let found = |files: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        for f in files {
            let path = dir.path().join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        let d = detect(dir.path()).unwrap();
        assert_eq!(d.kind, Kind::Game);
        d.egg.unwrap().0
    };
    // A Steam game: its manifest names the app (the Steamworks redist doesn't count).
    assert_eq!(
        found(&[
            "steamapps/appmanifest_1007.acf",
            "steamapps/appmanifest_896660.acf",
            "valheim_server.x86_64"
        ]),
        "steam/valheim"
    );
    assert_eq!(
        found(&["TerrariaServer.exe", "serverconfig.txt"]),
        "standalone/terraria"
    );
    assert_eq!(
        found(&["TerrariaServer.exe", "ServerPlugins/TShockAPI.dll"]),
        "standalone/tshock"
    );
    assert_eq!(
        found(&["bin/x64/factorio", "data/base/info.json"]),
        "standalone/factorio"
    );
    // A Steam app no egg installs isn't a server Raptr knows.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("steamapps")).unwrap();
    std::fs::write(dir.path().join("steamapps/appmanifest_1.acf"), "x").unwrap();
    assert!(detect(dir.path()).is_none());
}

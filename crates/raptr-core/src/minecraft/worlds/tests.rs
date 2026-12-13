use std::io::Write as _;

use super::*;

fn world(dir: &Path, name: &str) {
    std::fs::create_dir_all(dir.join(name).join("region")).unwrap();
    std::fs::write(dir.join(name).join(LEVEL_DAT), b"level").unwrap();
    std::fs::write(dir.join(name).join("region/r.0.0.mca"), vec![0u8; 100]).unwrap();
}

fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn finds_worlds_with_their_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    world(root, "world");
    world(root, "world_nether");
    world(root, "world_the_end");
    world(root, "creative");
    // A folder without level.dat isn't a world; plugins aren't either.
    std::fs::create_dir_all(root.join("plugins")).unwrap();

    let worlds = find(root, Edition::Java, "world");
    let names: Vec<&str> = worlds.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["world", "creative"]);
    assert!(worlds[0].active);
    assert_eq!(
        worlds[0].folders,
        ["world", "world_nether", "world_the_end"]
    );
    assert_eq!(worlds[0].size, 3 * 105);
    assert_eq!(worlds[1].size, 105);
    assert!(!worlds[1].active);
    assert!(worlds[1].last_played.is_some());

    // A lone `x_nether` with no `x` is a world of its own.
    world(root, "old_nether");
    assert!(
        find(root, Edition::Java, "world")
            .iter()
            .any(|w| w.name == "old_nether")
    );
}

#[test]
fn bedrock_worlds_live_in_worlds() {
    let dir = tempfile::tempdir().unwrap();
    world(&dir.path().join("worlds"), "Bedrock level");
    let worlds = find(dir.path(), Edition::Bedrock, "Bedrock level");
    assert_eq!(worlds[0].folders, ["worlds/Bedrock level"]);
    assert!(worlds[0].active);
}

#[test]
fn level_name_is_read_safely() {
    assert_eq!(
        level_name(Edition::Java, "motd=x\nlevel-name=survival\n"),
        "survival"
    );
    assert_eq!(level_name(Edition::Java, "motd=x\n"), "world");
    assert_eq!(level_name(Edition::Java, "level-name=../../etc\n"), "world");
    assert_eq!(level_name(Edition::Bedrock, ""), "Bedrock level");
    assert_eq!(
        property("level-seed=123\n", "level-seed").as_deref(),
        Some("123")
    );
    assert_eq!(property("level-seed=\n", "level-seed").as_deref(), Some(""));
}

#[test]
fn uploads_unwrap_one_top_folder() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("my world.zip");
    zip_of(
        &zip,
        &[
            ("Survival/level.dat", b"x"),
            ("Survival/region/r.0.0.mca", b"y"),
            ("__MACOSX/Survival/._level.dat", b"z"),
        ],
    );
    let staging = dir.path().join("staging");
    unzip(&zip, &staging).unwrap();
    let found = locate(&staging).unwrap();
    assert_eq!(found.name, "Survival");
    assert_eq!(found.world, staging.join("Survival"));

    // A world zipped from inside its folder.
    let flat = dir.path().join("flat.zip");
    zip_of(&flat, &[("level.dat", b"x"), ("region/r.0.0.mca", b"y")]);
    let staging = dir.path().join("staging-flat");
    unzip(&flat, &staging).unwrap();
    assert_eq!(locate(&staging).unwrap().world, staging);
}

#[test]
fn uploads_keep_bukkit_dimensions_together() {
    let dir = tempfile::tempdir().unwrap();
    world(dir.path(), "world");
    world(dir.path(), "world_nether");
    world(dir.path(), "world_the_end");
    let found = locate(dir.path()).unwrap();
    assert_eq!(found.name, "world");
    assert_eq!(found.dimensions.len(), 2);

    world(dir.path(), "other");
    let err = locate(dir.path()).unwrap_err().to_string();
    assert!(err.contains("one at a time"), "{err}");
}

#[test]
fn uploads_without_a_world_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
    std::fs::write(dir.path().join("readme.txt"), "hi").unwrap();
    let err = locate(dir.path()).unwrap_err().to_string();
    assert!(err.contains("level.dat"), "{err}");
}

#[test]
fn zips_that_climb_out_are_refused_whole() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("evil.zip");
    zip_of(
        &zip,
        &[("level.dat", b"x"), ("../../escaped.txt", b"gotcha")],
    );
    let staging = dir.path().join("a/b/staging");
    let err = unzip(&zip, &staging).unwrap_err().to_string();
    assert!(err.contains("outside"), "{err}");
    assert!(!dir.path().join("escaped.txt").exists());
    assert!(!dir.path().join("a/escaped.txt").exists());
    // Nothing was written at all.
    assert!(!staging.exists());

    let absolute = dir.path().join("absolute.zip");
    zip_of(&absolute, &[("/tmp/raptr-absolute-test.txt", b"x")]);
    assert!(unzip(&absolute, &dir.path().join("s2")).is_err());
}

#[test]
fn free_names_skip_dimension_folders() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(free_name(dir.path(), "world"), "world");
    std::fs::create_dir(dir.path().join("world_nether")).unwrap();
    assert_eq!(free_name(dir.path(), "world"), "world-2");
    assert!(check_world_name(".hidden").is_err());
    assert!(check_world_name("a/b").is_err());
    assert_eq!(check_world_name(" New ").unwrap(), "New");
}

#[test]
fn an_entry_never_unpacks_past_the_size_it_declares() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("lying.zip");
    {
        let mut w = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        w.start_file(
            "level.dat",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        w.write_all(&[b'a'; 100]).unwrap();
        w.finish().unwrap();
    }
    // Claim 10 bytes in the central directory (its uncompressed size is at +24).
    let mut bytes = std::fs::read(&zip).unwrap();
    let central = bytes
        .windows(4)
        .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
        .unwrap();
    bytes[central + 24..central + 28].copy_from_slice(&10u32.to_le_bytes());
    std::fs::write(&zip, &bytes).unwrap();
    let staging = dir.path().join("staging");
    let _ = unzip(&zip, &staging);
    let len = std::fs::metadata(staging.join("level.dat"))
        .map(|m| m.len())
        .unwrap_or(0);
    assert!(len <= 10, "unpacked {len} bytes");
}

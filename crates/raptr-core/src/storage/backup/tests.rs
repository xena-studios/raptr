use std::io::Write;

use super::create::*;
use super::restore::*;
use super::*;

fn paths() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    std::fs::create_dir_all(paths.server("s")).unwrap();
    (dir, paths)
}

/// Fills server "s" with: world/region/r.0.0.mca, world/level.dat,
/// server.properties, plugins/ (empty), raptr.toml.
fn fill(paths: &Paths) {
    let server = paths.server("s");
    std::fs::create_dir_all(server.join("world/region")).unwrap();
    std::fs::create_dir_all(server.join("plugins")).unwrap();
    std::fs::write(server.join("world/region/r.0.0.mca"), b"chunks").unwrap();
    std::fs::write(server.join("world/level.dat"), b"level").unwrap();
    std::fs::write(server.join("server.properties"), b"motd=old").unwrap();
    std::fs::write(server.join("raptr.toml"), b"name = \"s\"").unwrap();
}

/// Server "s" with one backup of `fill`, as a snapshot or an old zip. Returns its name.
fn server_with_backup(legacy: bool) -> (tempfile::TempDir, Paths, String) {
    let (dir, paths) = paths();
    fill(&paths);
    let name = if legacy {
        zip_folder(&paths.server("s"), &paths.backups("s").join("b.zip"), SKIP).unwrap();
        "b.zip".to_string()
    } else {
        snapshot(&paths, "s", &paths.server("s"), false)
            .unwrap()
            .name
    };
    (dir, paths, name)
}

fn object_count(paths: &Paths) -> usize {
    walkdir::WalkDir::new(objects_dir(paths, "s"))
        .min_depth(2)
        .into_iter()
        .flatten()
        .filter(|e| {
            e.file_type().is_file() && !e.path().starts_with(objects_dir(paths, "s").join("tmp"))
        })
        .count()
}

#[test]
fn restore_round_trip_for_both_formats() {
    for legacy in [false, true] {
        let (_dir, paths, name) = server_with_backup(legacy);
        let server = paths.server("s");
        std::fs::write(server.join("server.properties"), b"motd=new").unwrap();
        std::fs::write(server.join("junk.txt"), b"x").unwrap();
        std::fs::write(server.join("raptr.toml"), b"name = \"current\"").unwrap();
        restore_all(&paths, "s", &name, &server).unwrap();

        assert_eq!(
            std::fs::read(server.join("server.properties")).unwrap(),
            b"motd=old"
        );
        assert_eq!(
            std::fs::read(server.join("world/region/r.0.0.mca")).unwrap(),
            b"chunks"
        );
        assert!(server.join("plugins").is_dir());
        assert!(!server.join("junk.txt").exists());
        // Settings aren't part of backups.
        assert_eq!(
            std::fs::read(server.join("raptr.toml")).unwrap(),
            b"name = \"current\""
        );
        let listed = list(&paths, "s");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].legacy, legacy);
    }
}

#[test]
fn second_backup_of_the_same_files_adds_nothing() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    let big: Vec<u8> = (0..200_000u32).flat_map(|n| n.to_le_bytes()).collect();
    std::fs::write(server.join("world/big.dat"), &big).unwrap();

    let first = snapshot(&paths, "s", &server, false).unwrap();
    assert!(first.new_bytes > 0);
    assert_eq!(first.size, 6 + 5 + 8 + big.len() as u64);
    let objects = object_count(&paths);

    let second = snapshot(&paths, "s", &server, true).unwrap();
    assert_eq!(second.new_bytes, 0);
    assert_eq!(second.size, first.size);
    assert_ne!(second.name, first.name);
    assert!(second.automatic);
    assert_eq!(object_count(&paths), objects);

    // One changed file: only it is stored again.
    std::fs::write(server.join("server.properties"), b"motd=changed").unwrap();
    let third = snapshot(&paths, "s", &server, false).unwrap();
    assert!(third.new_bytes > 0 && third.new_bytes < 100);
    assert_eq!(object_count(&paths), objects + 1);
    assert_eq!(list(&paths, "s").len(), 3);
}

#[test]
fn unchanged_files_are_not_read_again() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    snapshot(&paths, "s", &server, false).unwrap();
    // Same size and modified time but different bytes: trusted as unchanged, like
    // rsync. Proves the file wasn't read.
    let file = server.join("world/level.dat");
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::fs::write(&file, b"LEVEL").unwrap();
    File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(before)
        .unwrap();
    let second = snapshot(&paths, "s", &server, false).unwrap();
    assert_eq!(second.new_bytes, 0);
}

#[test]
fn identical_files_are_stored_once() {
    let (_dir, paths) = paths();
    let server = paths.server("s");
    std::fs::create_dir_all(server.join("a")).unwrap();
    std::fs::write(server.join("one.jar"), b"same content").unwrap();
    std::fs::write(server.join("a/two.jar"), b"same content").unwrap();
    std::fs::write(server.join("other.txt"), b"different").unwrap();
    snapshot(&paths, "s", &server, false).unwrap();
    assert_eq!(object_count(&paths), 2);
}

#[test]
fn deleting_collects_unused_objects() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    let first = snapshot(&paths, "s", &server, false).unwrap();
    std::fs::write(server.join("server.properties"), b"motd=second").unwrap();
    let second = snapshot(&paths, "s", &server, false).unwrap();
    assert_eq!(object_count(&paths), 4);

    // The first backup's old server.properties is used by nothing else.
    delete(&paths, "s", &first.name).unwrap();
    assert_eq!(object_count(&paths), 3);
    assert_eq!(list(&paths, "s").len(), 1);
    // The second still restores completely.
    std::fs::remove_dir_all(server.join("world")).unwrap();
    restore_all(&paths, "s", &second.name, &server).unwrap();
    assert_eq!(
        std::fs::read(server.join("world/level.dat")).unwrap(),
        b"level"
    );

    delete(&paths, "s", &second.name).unwrap();
    assert_eq!(object_count(&paths), 0);
    assert!(delete(&paths, "s", &second.name).is_err());
}

#[test]
fn retention_prunes_and_collects() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    let manual = snapshot(&paths, "s", &server, false).unwrap();
    for n in 0..3 {
        std::fs::write(server.join("server.properties"), format!("motd={n}")).unwrap();
        snapshot(&paths, "s", &server, true).unwrap();
    }
    prune(&paths, "s", 1);
    let left = list(&paths, "s");
    assert_eq!(left.len(), 2);
    assert!(left.iter().any(|b| b.name == manual.name));
    // The manual backup's version and the newest automatic one's.
    assert_eq!(object_count(&paths), 4);
    assert!(disk_usage(&paths, "s") > 0);
}

#[test]
fn lists_a_backups_entries() {
    for legacy in [false, true] {
        let (_dir, paths, name) = server_with_backup(legacy);
        let entries = entries(&paths, "s", &name).unwrap();
        let listed: Vec<(&str, bool)> = entries
            .iter()
            .map(|e| (e.path.as_str(), e.is_dir))
            .collect();
        assert_eq!(
            listed,
            [
                ("plugins", true),
                ("server.properties", false),
                ("world", true),
                ("world/level.dat", false),
                ("world/region", true),
                ("world/region/r.0.0.mca", false),
            ]
        );
        assert_eq!(entries[1].size, 8);
        assert_eq!(entries[5].name(), "r.0.0.mca");
        assert!(super::entries(&paths, "s", "missing.zip").is_err());
        assert!(super::entries(&paths, "s", "missing").is_err());
        assert!(super::entries(&paths, "s", "../b.zip").is_err());
    }
}

#[test]
fn unsafe_entry_names_are_skipped() {
    assert_eq!(clean_entry_path(Path::new("a/./b")).as_deref(), Some("a/b"));
    assert_eq!(clean_entry_path(Path::new("a/../b")).as_deref(), Some("b"));
    assert_eq!(clean_entry_path(Path::new("../b")), None);
    assert_eq!(clean_entry_path(Path::new("/etc/passwd")), None);
    assert_eq!(clean_entry_path(Path::new("")), None);

    // A zip with a name that climbs out, made by hand.
    let (dir, paths) = paths();
    std::fs::create_dir_all(paths.backups("s")).unwrap();
    let file = File::create(paths.backups("s").join("evil.zip")).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("../escape.txt", options).unwrap();
    zip.write_all(b"x").unwrap();
    zip.start_file("ok.txt", options).unwrap();
    zip.write_all(b"ok").unwrap();
    zip.finish().unwrap();
    let listed = entries(&paths, "s", "evil.zip").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, "ok.txt");
    assert!(restore_paths(&paths, "s", "evil.zip", &["../escape.txt".into()]).is_err());
    assert!(!dir.path().join("servers/escape.txt").exists());

    // A manifest edited to climb out is skipped the same way.
    let (_dir2, paths2, name) = server_with_backup(false);
    let path = snapshots_dir(&paths2, "s").join(format!("{name}.json"));
    let mut manifest = read_manifest(&path).unwrap();
    manifest.entries[1].path = "../../evil".into();
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(
        entries(&paths2, "s", &name)
            .unwrap()
            .iter()
            .all(|e| !e.path.contains("evil"))
    );
}

#[test]
fn restores_chosen_files_and_trashes_the_current_ones() {
    for legacy in [false, true] {
        let (_dir, paths, name) = server_with_backup(legacy);
        let server = paths.server("s");
        std::fs::write(server.join("server.properties"), b"motd=new").unwrap();
        std::fs::write(server.join("world/level.dat"), b"changed").unwrap();
        std::fs::write(server.join("world/new.dat"), b"new").unwrap();
        std::fs::remove_dir_all(server.join("world/region")).unwrap();

        // A file, and a folder (plus something inside it, which counts once).
        let restored = restore_paths(
            &paths,
            "s",
            &name,
            &[
                "server.properties".into(),
                "world".into(),
                "world/level.dat".into(),
            ],
        )
        .unwrap();
        assert_eq!(restored, 2);
        assert_eq!(
            std::fs::read(server.join("server.properties")).unwrap(),
            b"motd=old"
        );
        assert_eq!(
            std::fs::read(server.join("world/level.dat")).unwrap(),
            b"level"
        );
        assert_eq!(
            std::fs::read(server.join("world/region/r.0.0.mca")).unwrap(),
            b"chunks"
        );
        // The folder came back as it was: what was added since went to the trash.
        assert!(!server.join("world/new.dat").exists());
        let trash = crate::storage::trash::list(&paths, "s");
        let mut trashed: Vec<&str> = trash.iter().map(|e| e.path.as_str()).collect();
        trashed.sort();
        assert_eq!(trashed, ["server.properties", "world"]);
        // Undoable: the current version is in the trash.
        std::fs::remove_file(server.join("server.properties")).unwrap();
        let entry = trash
            .iter()
            .find(|e| e.path == "server.properties")
            .unwrap();
        crate::storage::trash::restore(&paths, "s", &entry.id).unwrap();
        assert_eq!(
            std::fs::read(server.join("server.properties")).unwrap(),
            b"motd=new"
        );

        // Something deleted since comes back without anything to trash.
        std::fs::remove_dir_all(server.join("plugins")).unwrap();
        assert_eq!(
            restore_paths(&paths, "s", &name, &["plugins".into()]).unwrap(),
            1
        );
        assert!(server.join("plugins").is_dir());
        assert_eq!(crate::storage::trash::list(&paths, "s").len(), 1);
    }
}

#[test]
fn refuses_what_isnt_in_the_backup() {
    let (_dir, paths, name) = server_with_backup(false);
    assert!(restore_paths(&paths, "s", &name, &["nope.txt".into()]).is_err());
    assert!(restore_paths(&paths, "s", &name, &["raptr.toml".into()]).is_err());
    assert!(restore_paths(&paths, "s", &name, &["/etc/passwd".into()]).is_err());
    assert!(restore_paths(&paths, "s", &name, &[]).is_err());
    // "worl" is not a prefix of "world".
    assert!(restore_paths(&paths, "s", &name, &["worl".into()]).is_err());
    // Nothing was touched.
    assert!(crate::storage::trash::list(&paths, "s").is_empty());
}

#[cfg(unix)]
#[test]
fn wont_write_through_a_link_out_of_the_folder() {
    let (dir, paths, name) = server_with_backup(false);
    let server = paths.server("s");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::remove_dir_all(server.join("world")).unwrap();
    std::os::unix::fs::symlink(&outside, server.join("world")).unwrap();
    assert!(restore_paths(&paths, "s", &name, &["world/level.dat".into()]).is_err());
    assert!(!outside.join("level.dat").exists());
}

#[test]
fn names_cant_escape() {
    assert!(checked_name("../x.zip").is_err());
    assert!(checked_name("a/b.zip").is_err());
    assert!(checked_name("../x").is_err());
    assert!(checked_name("").is_err());
    assert!(checked_name("2026-12-06_21-30-05.zip").is_ok());
    assert!(checked_name("2026-12-06_21-30-05-auto").is_ok());
}

#[test]
fn sizes_read_well() {
    assert_eq!(human_size(512), "512 B");
    assert_eq!(human_size(1536), "1.5 KB");
    assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
}

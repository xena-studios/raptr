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

/// Stored pieces of content: chunks, and whole-file objects from version 1.
fn object_count(paths: &Paths) -> usize {
    [objects_dir(paths, "s"), chunks_dir(paths, "s")]
        .iter()
        .map(|dir| {
            walkdir::WalkDir::new(dir)
                .min_depth(2)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
                .count()
        })
        .sum()
}

/// `len` bytes that don't repeat (so they don't compress or chunk alike), from `seed`.
fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

#[test]
fn restore_round_trip_for_both_formats() {
    for legacy in [false, true] {
        let (_dir, paths, name) = server_with_backup(legacy);
        let server = paths.server("s");
        std::fs::write(server.join("server.properties"), b"motd=new").unwrap();
        std::fs::write(server.join("junk.txt"), b"x").unwrap();
        std::fs::write(server.join("raptr.toml"), b"name = \"current\"").unwrap();
        restore_all(&paths, "s", &name, &server, &[]).unwrap();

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
fn a_backup_missing_a_piece_is_refused_before_anything_is_deleted() {
    let (_dir, paths, name) = server_with_backup(false);
    let server = paths.server("s");
    std::fs::write(server.join("junk.txt"), b"x").unwrap();
    let piece = walkdir::WalkDir::new(chunks_dir(&paths, "s"))
        .min_depth(2)
        .into_iter()
        .flatten()
        .find(|e| e.file_type().is_file())
        .unwrap();
    std::fs::remove_file(piece.path()).unwrap();
    let err = restore_all(&paths, "s", &name, &server, &[]).unwrap_err();
    assert!(err.to_string().contains("is missing"), "{err}");
    // Nothing was touched.
    assert!(server.join("junk.txt").exists());
    assert!(server.join("world/level.dat").exists());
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
    restore_all(&paths, "s", &second.name, &server, &[]).unwrap();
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
    prune(
        &paths,
        "s",
        &crate::protocol::Retention {
            last: 1,
            daily: 0,
            weekly: 0,
            monthly: 0,
        },
    );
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

#[test]
fn changing_the_middle_of_a_big_file_stores_only_a_few_chunks() {
    let (_dir, paths) = paths();
    let server = paths.server("s");
    std::fs::create_dir_all(server.join("world/region")).unwrap();
    let region = server.join("world/region/r.0.0.mca");
    let mut data = noise(8 * 1024 * 1024, 1);
    std::fs::write(&region, &data).unwrap();
    let first = snapshot(&paths, "s", &server, false).unwrap();
    let before = object_count(&paths);
    // 8 MiB at about 512 KiB a chunk.
    assert!((4..=64).contains(&before), "{before} chunks");
    assert!(first.new_bytes >= 8 * 1024 * 1024);

    // Rewrite 4 KiB in the middle (a few Minecraft chunks being saved).
    let middle = data.len() / 2;
    data[middle..middle + 4096].copy_from_slice(&noise(4096, 2));
    std::fs::write(&region, &data).unwrap();
    let second = snapshot(&paths, "s", &server, false).unwrap();
    let added = object_count(&paths) - before;
    assert!((1..=3).contains(&added), "{added} new chunks");
    assert!(
        second.new_bytes < 3 * 2 * 1024 * 1024,
        "{} bytes stored",
        second.new_bytes
    );

    // Inserting bytes shifts everything after, but cut points follow the content.
    data.splice(1000..1000, noise(100, 3));
    std::fs::write(&region, &data).unwrap();
    let before = object_count(&paths);
    snapshot(&paths, "s", &server, false).unwrap();
    let added = object_count(&paths) - before;
    assert!(
        (1..=3).contains(&added),
        "{added} new chunks after an insert"
    );

    // Each version restores exactly.
    for (name, expected) in [
        (&second.name, None),
        (&first.name, Some(noise(8 * 1024 * 1024, 1))),
    ] {
        let out = tempfile::tempdir().unwrap();
        restore_all(&paths, "s", name, out.path(), &[]).unwrap();
        let got = std::fs::read(out.path().join("world/region/r.0.0.mca")).unwrap();
        match expected {
            Some(bytes) => assert_eq!(got, bytes),
            None => assert_eq!(&got[middle..middle + 4096], &noise(4096, 2)[..]),
        }
    }
}

#[test]
fn old_whole_file_backups_still_restore_after_chunked_ones() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    let old = snapshot_v1(&paths, "s", &server, false).unwrap();
    assert!(object_count(&paths) > 0);
    let manifest = read_manifest(&manifest_path(&paths, "s", &old.name)).unwrap();
    assert_eq!(manifest.version, 1);
    assert!(!manifest.is_chunked());

    // New backups are chunked, and read every file again (v1 has no chunks to reuse).
    std::fs::write(server.join("server.properties"), b"motd=v2").unwrap();
    let new = snapshot(&paths, "s", &server, false).unwrap();
    assert!(new.new_bytes > 0);
    let manifest = read_manifest(&manifest_path(&paths, "s", &new.name)).unwrap();
    assert_eq!(manifest.version, 2);
    assert!(manifest.is_chunked());
    assert!(chunks_dir(&paths, "s").is_dir());

    // Collecting keeps both kinds; the old one restores and can be browsed.
    collect_garbage(&paths, "s").unwrap();
    assert_eq!(list(&paths, "s").len(), 2);
    assert_eq!(entries(&paths, "s", &old.name).unwrap().len(), 6);
    restore_all(&paths, "s", &old.name, &server, &[]).unwrap();
    assert_eq!(
        std::fs::read(server.join("server.properties")).unwrap(),
        b"motd=old"
    );
    assert_eq!(
        std::fs::read(server.join("world/region/r.0.0.mca")).unwrap(),
        b"chunks"
    );
    restore_all(&paths, "s", &new.name, &server, &[]).unwrap();
    assert_eq!(
        std::fs::read(server.join("server.properties")).unwrap(),
        b"motd=v2"
    );

    // Deleting the old one removes its objects and leaves the chunks.
    delete(&paths, "s", &old.name).unwrap();
    assert!(
        walkdir::WalkDir::new(objects_dir(&paths, "s"))
            .into_iter()
            .flatten()
            .all(|e| !e.file_type().is_file())
    );
    restore_all(&paths, "s", &new.name, &server, &[]).unwrap();
    assert_eq!(
        std::fs::read(server.join("world/level.dat")).unwrap(),
        b"level"
    );
}

#[test]
fn collecting_never_deletes_chunks_still_used() {
    let (_dir, paths) = paths();
    let server = paths.server("s");
    let shared = noise(3 * 1024 * 1024, 7);
    std::fs::write(server.join("a.dat"), &shared).unwrap();
    let first = snapshot(&paths, "s", &server, false).unwrap();
    // The second shares a.dat's chunks and adds its own.
    std::fs::write(server.join("b.dat"), noise(1024 * 1024, 8)).unwrap();
    let second = snapshot(&paths, "s", &server, false).unwrap();
    // A leftover from an interrupted backup goes; nothing in use does.
    let stray = chunks_dir(&paths, "s").join("ff").join("f".repeat(64));
    std::fs::create_dir_all(stray.parent().unwrap()).unwrap();
    std::fs::write(&stray, b"x").unwrap();
    let freed = collect_garbage(&paths, "s").unwrap();
    assert_eq!(freed, 1);
    assert!(!stray.exists());

    delete(&paths, "s", &first.name).unwrap();
    let out = tempfile::tempdir().unwrap();
    restore_all(&paths, "s", &second.name, out.path(), &[]).unwrap();
    assert_eq!(std::fs::read(out.path().join("a.dat")).unwrap(), shared);

    // Every chunk on disk is used by the remaining backup.
    let used = read_manifest(&manifest_path(&paths, "s", &second.name))
        .unwrap()
        .chunk_set();
    let stored: Vec<String> = walkdir::WalkDir::new(chunks_dir(&paths, "s"))
        .min_depth(2)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(stored.len(), used.len());
    assert!(stored.iter().all(|c| used.contains(c)));

    // A damaged manifest stops collection rather than losing data.
    std::fs::write(manifest_path(&paths, "s", "broken"), b"{").unwrap();
    assert!(collect_garbage(&paths, "s").is_err());
    assert_eq!(object_count(&paths), used.len());
}

#[test]
fn labels_are_set_and_removed() {
    let (_dir, paths, name) = server_with_backup(false);
    set_label(&paths, "s", &name, "  Before the end fight ").unwrap();
    assert_eq!(
        list(&paths, "s")[0].label.as_deref(),
        Some("Before the end fight")
    );
    set_label(&paths, "s", &name, "").unwrap();
    assert_eq!(list(&paths, "s")[0].label, None);
    assert!(set_label(&paths, "s", "b.zip", "x").is_err());
}

/// A game's own files (what its recipe's `backup_skip` names) stay out of its backups,
/// and a restore leaves them as they are while putting the saves back.
#[test]
fn the_games_own_files_are_left_out_and_left_alone() {
    let (_dir, paths) = paths();
    let server = paths.server("s");
    for (file, text) in [
        ("ShooterGame/Binaries/Linux/server", "binary"),
        ("ShooterGame/Saved/SavedArks/world.ark", "save 1"),
        ("steamcmd/steamcmd.sh", "steamcmd"),
        ("game/csgo/pak01_000.vpk", "pak"),
        ("game/csgo/cfg/server.cfg", "hostname x"),
    ] {
        let path = server.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let skip: Vec<String> = ["ShooterGame/Binaries", "steamcmd", "game/csgo/pak01_*.vpk"]
        .map(String::from)
        .to_vec();
    let made = snapshot_skipping(&paths, "s", &server, &skip).unwrap();
    let manifest = read_manifest(&manifest_path(&paths, "s", &made.name)).unwrap();
    let saved: Vec<&str> = manifest.entries.iter().map(|e| e.path.as_str()).collect();
    assert!(
        saved.contains(&"ShooterGame/Saved/SavedArks/world.ark"),
        "{saved:?}"
    );
    assert!(saved.contains(&"game/csgo/cfg/server.cfg"), "{saved:?}");
    for left_out in [
        "ShooterGame/Binaries",
        "steamcmd",
        "game/csgo/pak01_000.vpk",
    ] {
        assert!(
            !saved.iter().any(|p| p.starts_with(left_out)),
            "{left_out}: {saved:?}"
        );
    }

    // Play on, then put the backup back.
    std::fs::write(
        server.join("ShooterGame/Saved/SavedArks/world.ark"),
        "save 2",
    )
    .unwrap();
    std::fs::write(server.join("ShooterGame/Saved/new.txt"), "new").unwrap();
    std::fs::write(server.join("ShooterGame/Binaries/Linux/server"), "binary 2").unwrap();
    restore_all(&paths, "s", &made.name, &server, &skip).unwrap();
    let read = |f: &str| std::fs::read_to_string(server.join(f)).ok();
    assert_eq!(
        read("ShooterGame/Saved/SavedArks/world.ark").as_deref(),
        Some("save 1")
    );
    assert_eq!(read("ShooterGame/Saved/new.txt"), None);
    // The game's files are as they were before the restore, not gone.
    assert_eq!(
        read("ShooterGame/Binaries/Linux/server").as_deref(),
        Some("binary 2")
    );
    assert_eq!(read("steamcmd/steamcmd.sh").as_deref(), Some("steamcmd"));
    assert_eq!(read("game/csgo/pak01_000.vpk").as_deref(), Some("pak"));
    assert_eq!(
        read("game/csgo/cfg/server.cfg").as_deref(),
        Some("hostname x")
    );
}

#[test]
fn skip_patterns_match_names_and_what_is_inside() {
    let skip: Vec<String> = ["Engine", "Pal/Binaries", "*.vpk", "game/bin*"]
        .map(String::from)
        .to_vec();
    assert!(left_out("Engine", &skip));
    assert!(left_out("Engine/Binaries/x", &skip));
    assert!(left_out("Pal/Binaries/Linux", &skip));
    assert!(!left_out("Pal/Saved", &skip));
    assert!(!left_out("Pal", &skip));
    assert!(left_out("pak01.vpk", &skip));
    assert!(
        !left_out("maps/pak01.vpk", &skip),
        "a pattern is from the top"
    );
    assert!(left_out("game/bin", &skip) && left_out("game/binaries/x", &skip));
    assert!(holds_left_out("Pal", &skip) && !holds_left_out("Pal/Saved", &skip));
}

#[test]
fn databases_ride_along_but_never_as_files() {
    let (dir, paths) = paths();
    fill(&paths);
    // A folder of that name in the server is never taken for the dumps.
    let server = paths.server("s");
    std::fs::create_dir_all(server.join(DATABASES_DIR)).unwrap();
    std::fs::write(server.join(DATABASES_DIR).join("x.sql"), b"not mine").unwrap();
    let dump = dir.path().join("lp.sql");
    std::fs::write(&dump, b"CREATE TABLE t (id INT);").unwrap();
    let engine = crate::databases::DbEngine::Mariadb;
    let dumps = DatabaseDumps {
        files: vec![(format!("{DATABASES_DIR}/mariadb/s_lp.sql"), dump)],
        databases: vec![
            BackupDatabase {
                id: "mariadb/s_lp".into(),
                name: "s_lp".into(),
                label: "lp".into(),
                engine,
                file: Some(format!("{DATABASES_DIR}/mariadb/s_lp.sql")),
                skipped: None,
                created: Some("2026-12-01T00:00:00Z".into()),
            },
            BackupDatabase {
                id: "mariadb/s_bans".into(),
                name: "s_bans".into(),
                label: "bans".into(),
                engine,
                file: None,
                skipped: Some("its host didn't start".into()),
                created: None,
            },
        ],
    };
    let info = snapshot_with_dumps(&paths, "s", &server, dumps).unwrap();
    assert_eq!(info.databases.len(), 2);
    // Listed with it.
    let listed = list(&paths, "s");
    assert_eq!(listed[0].databases, info.databases);
    // Not among its files, nor restored into the server.
    let files = entries(&paths, "s", &info.name).unwrap();
    assert!(
        files.iter().all(|e| !is_database_dump(&e.path)),
        "{files:?}"
    );
    assert!(files.iter().any(|e| e.path == "server.properties"));
    let into = dir.path().join("restored");
    std::fs::create_dir_all(&into).unwrap();
    restore_all(&paths, "s", &info.name, &into, &[]).unwrap();
    assert!(!into.join(DATABASES_DIR).exists());
    assert!(into.join("server.properties").is_file());
    // The dump comes back by itself.
    let mut out = Vec::new();
    read_database_dump(&paths, "s", &info.name, "mariadb/s_lp", &mut out).unwrap();
    assert_eq!(out, b"CREATE TABLE t (id INT);");
    assert!(read_database_dump(&paths, "s", &info.name, "mariadb/s_bans", &mut out).is_err());
    assert!(read_database_dump(&paths, "s", &info.name, "mariadb/other", &mut out).is_err());
    // A backup without them reads as before, and deleting one keeps the other's dump.
    let plain = snapshot(&paths, "s", &server, false).unwrap();
    assert!(plain.databases.is_empty());
    delete(&paths, "s", &plain.name).unwrap();
    let mut again = Vec::new();
    read_database_dump(&paths, "s", &info.name, "mariadb/s_lp", &mut again).unwrap();
    assert_eq!(again, out);
}

#[test]
fn backups_include_databases_unless_turned_off() {
    let settings: crate::model::BackupSettings = toml::from_str("").unwrap();
    assert!(settings.include_databases);
    // On is the default, so it isn't written.
    assert!(
        !toml::to_string(&settings)
            .unwrap()
            .contains("include_databases")
    );
    let off: crate::model::BackupSettings = toml::from_str("include_databases = false").unwrap();
    assert!(!off.include_databases);
    assert!(
        toml::to_string(&off)
            .unwrap()
            .contains("include_databases = false")
    );
}

/// Restoring a server's backup puts back only its own databases as they are now: one
/// unlinked from it, deleted, or made again under the same name since is left out when
/// all are put back (saying why), and refused when asked for.
#[test]
fn a_restore_puts_back_only_the_same_linked_databases() {
    use crate::databases::store::DbState;
    use crate::databases::{Database, DbEngine, Link};
    let held = |id: &str, created: Option<&str>| BackupDatabase {
        id: format!("mariadb/{id}"),
        name: id.into(),
        label: id.into(),
        engine: DbEngine::Mariadb,
        file: Some(format!("{DATABASES_DIR}/mariadb/{id}.sql")),
        skipped: None,
        created: created.map(str::to_string),
    };
    let db = |id: &str, created: &str| Database {
        id: format!("mariadb/{id}"),
        host: "mariadb".into(),
        name: id.into(),
        user: id.into(),
        created: created.into(),
    };
    let link = |id: &str, server: &str| Link {
        database: format!("mariadb/{id}"),
        server: server.into(),
        label: id.into(),
        plugins: Vec::new(),
    };
    let state = DbState {
        hosts: Vec::new(),
        databases: vec![
            db("mine", "t1"),
            db("old", "t1"),
            db("remade", "t2"),
            db("unlinked", "t1"),
            db("shared", "t1"),
        ],
        links: vec![
            link("mine", "s"),
            link("old", "s"),
            link("remade", "s"),
            link("unlinked", "other"),
            link("shared", "s"),
            link("shared", "other"),
        ],
        readers: Vec::new(),
        patches: Vec::new(),
        extra: Default::default(),
    };
    let backup = vec![
        held("mine", Some("t1")),
        // Older backups don't say when it was made.
        held("old", None),
        held("remade", Some("t1")),
        held("unlinked", Some("t1")),
        held("gone", Some("t1")),
        held("shared", Some("t1")),
    ];
    let (chosen, left) = pick_databases(&state, "s", backup.clone(), None).unwrap();
    let ids: Vec<&str> = chosen.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(ids, ["mine", "old", "shared"]);
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left[0].contains("remade") && left[0].contains("made again"));
    assert!(left[1].contains("unlinked") && left[1].contains("isn't linked"));
    assert!(left[2].contains("gone") && left[2].contains("isn't in Raptr"));
    // Asked for by name: refused, saying why.
    for id in ["remade", "unlinked", "gone"] {
        let want = vec![format!("mariadb/{id}")];
        let e = pick_databases(&state, "s", backup.clone(), Some(&want))
            .unwrap_err()
            .to_string();
        assert!(e.contains(id) && e.contains("Restore without it"), "{e}");
    }
    // None asked for: none put back (a fix for the world's files).
    let (chosen, left) = pick_databases(&state, "s", backup.clone(), Some(&[])).unwrap();
    assert!(chosen.is_empty() && left.is_empty());
    let want = vec!["mariadb/nope".to_string()];
    assert!(pick_databases(&state, "s", backup, Some(&want)).is_err());
}

/// Damages one stored chunk in place (same name, different bytes).
fn damage(paths: &Paths, hash: &str) {
    let path = object_path(&chunks_dir(paths, "s"), hash);
    let mut bytes = std::fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    std::fs::write(&path, bytes).unwrap();
}

/// The chunks a backup's file is stored in.
fn chunks_of_file(paths: &Paths, name: &str, file: &str) -> Vec<String> {
    read_manifest(&manifest_path(paths, "s", name))
        .unwrap()
        .entries
        .into_iter()
        .find(|e| e.path == file)
        .and_then(|e| e.chunks)
        .unwrap()
}

#[test]
fn a_damaged_chunk_is_found_before_anything_is_deleted() {
    let (_dir, paths, name) = server_with_backup(false);
    let server = paths.server("s");
    std::fs::write(server.join("server.properties"), b"motd=now").unwrap();
    std::fs::write(server.join("junk.txt"), b"x").unwrap();
    let hash = chunks_of_file(&paths, &name, "world/region/r.0.0.mca")[0].clone();
    damage(&paths, &hash);
    let err = restore_all(&paths, "s", &name, &server, &[]).unwrap_err();
    assert!(err.to_string().contains("damaged"), "{err}");
    // The live files are all there, as they were, and nothing is left behind.
    assert_eq!(
        std::fs::read(server.join("server.properties")).unwrap(),
        b"motd=now"
    );
    assert!(server.join("junk.txt").exists());
    assert!(server.join("world/level.dat").exists());
    assert!(!server.join(RESTORE_STAGING).exists());
    // A few files back fails the same way, without trashing what's there.
    assert!(restore_paths(&paths, "s", &name, &["world".into()]).is_err());
    assert!(server.join("world/region/r.0.0.mca").exists());
    assert!(!server.join(RESTORE_STAGING).exists());
}

#[test]
fn a_restore_is_staged_then_swapped_in() {
    let (_dir, paths, name) = server_with_backup(false);
    let server = paths.server("s");
    std::fs::write(server.join("junk.txt"), b"x").unwrap();
    // A refusal just before the swap (the safety backup can't be read) changes nothing.
    let err = restore_all_checked(&paths, "s", &name, &server, &[], |checked| {
        assert!(!checked.is_empty());
        assert!(
            server
                .join(RESTORE_STAGING)
                .join("world/level.dat")
                .is_file()
        );
        Err(Error::Other("no".into()))
    })
    .unwrap_err();
    assert_eq!(err.to_string(), "no");
    assert!(server.join("junk.txt").exists());
    assert!(!server.join(RESTORE_STAGING).exists());
    restore_all(&paths, "s", &name, &server, &[]).unwrap();
    assert!(!server.join("junk.txt").exists());
    assert!(server.join("world/region/r.0.0.mca").is_file());
    assert!(!server.join(RESTORE_STAGING).exists());
    // Backups never hold the staging folder, even one left behind.
    std::fs::create_dir_all(server.join(RESTORE_STAGING)).unwrap();
    std::fs::write(server.join(RESTORE_STAGING).join("x"), b"x").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let again = snapshot(&paths, "s", &server, false).unwrap();
    assert!(
        entries(&paths, "s", &again.name)
            .unwrap()
            .iter()
            .all(|e| !e.path.starts_with(RESTORE_STAGING))
    );
}

/// The safety backup taken before a restore reuses chunks of older backups for files
/// that didn't change; one of those damaged means it's no way back, which is found.
#[test]
fn the_backup_before_a_restore_is_checked_in_full() {
    let (_dir, paths, first) = server_with_backup(false);
    let server = paths.server("s");
    std::fs::write(server.join("extra.dat"), noise(300_000, 7)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let safety = snapshot(&paths, "s", &server, false).unwrap();
    assert!(verify(&paths, "s", &safety.name, &Default::default()).is_ok());
    // extra.dat is only in the safety backup, so restoring `first` doesn't read it.
    let hash = chunks_of_file(&paths, &safety.name, "extra.dat")[0].clone();
    damage(&paths, &hash);
    let err = restore_all_checked(&paths, "s", &first, &server, &[], |checked| {
        assert!(!checked.contains(&hash));
        verify(&paths, "s", &safety.name, checked).map(|_| ())
    })
    .unwrap_err();
    assert!(err.to_string().contains("damaged"), "{err}");
    assert!(server.join("extra.dat").exists());
}

#[test]
fn backups_from_a_newer_version_are_refused() {
    let (_dir, paths, name) = server_with_backup(false);
    let path = manifest_path(&paths, "s", &name);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["version"] = (MANIFEST_VERSION + 1).into();
    json["something_new"] = "keep me".into();
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let pieces = object_count(&paths);

    let err = read_manifest(&path).unwrap_err();
    assert!(err.to_string().contains("newer version"), "{err}");
    let server = paths.server("s");
    let err = restore_all(&paths, "s", &name, &server, &[]).unwrap_err();
    assert!(err.to_string().contains("newer version"), "{err}");
    assert!(server.join("world/level.dat").exists());
    // Collecting can't tell what it uses, so it removes nothing.
    assert!(collect_garbage(&paths, "s").is_err());
    assert_eq!(object_count(&paths), pieces);
    // Nor is its note changed.
    assert!(set_label(&paths, "s", &name, "x").is_err());
}

#[test]
fn a_note_keeps_what_this_version_doesnt_know() {
    let (_dir, paths, name) = server_with_backup(false);
    let path = manifest_path(&paths, "s", &name);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["something_new"] = "keep me".into();
    json["entries"][0]["also_new"] = 1.into();
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    set_label(&paths, "s", &name, "A note").unwrap();
    let after: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(after["label"], "A note");
    assert_eq!(after["something_new"], "keep me");
    assert_eq!(after["entries"][0]["also_new"], 1);
    set_label(&paths, "s", &name, "").unwrap();
    let after: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(after.get("label").is_none());
    assert_eq!(after["something_new"], "keep me");
}

#[test]
fn rules_that_keep_nothing_prune_nothing() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    for n in 0..3 {
        std::fs::write(server.join("server.properties"), format!("motd={n}")).unwrap();
        snapshot(&paths, "s", &server, true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    let nothing = crate::protocol::Retention {
        last: 0,
        daily: 0,
        weekly: 0,
        monthly: 0,
    };
    assert!(prune(&paths, "s", &nothing).is_empty());
    assert_eq!(list(&paths, "s").len(), 3);
}

#[test]
fn a_file_gone_while_backing_up_is_left_out() {
    let (_dir, paths) = paths();
    fill(&paths);
    let server = paths.server("s");
    std::fs::write(server.join("latest.log"), b"rotated away").unwrap();
    let dir = chunks_dir(&paths, "s");
    let (entries, _, _, vanished) = walk(&server, &[], |rel, path, _| {
        if rel == "latest.log" {
            std::fs::remove_file(path).unwrap();
        }
        let (names, size, added) = chunks::store_file(path, &dir)?;
        Ok((FileContent::Chunks(names), size, added))
    })
    .unwrap();
    assert_eq!(vanished, ["latest.log"]);
    assert!(entries.iter().all(|e| e.path != "latest.log"));
    assert!(entries.iter().any(|e| e.path == "server.properties"));
}

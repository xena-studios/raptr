//! Copying to destinations and back: folders, S3 (an in-memory object store behind
//! the same interface), encryption, retention and collecting there.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use object_store::ObjectStore as _;

use super::crypto::Key;
use super::repo::Repo;
use super::store::{FolderStore, ObjectStoreBackend, Store};
use super::sync;
use crate::protocol::Retention;
use crate::storage::backup::create::{snapshot, snapshot_v1, zip_folder};
use crate::storage::backup::{
    SKIP, chunks_dir, delete, list, manifest_path, read_manifest, restore_all,
};
use crate::storage::paths::Paths;

fn server() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().join("data"));
    let s = paths.server("s");
    std::fs::create_dir_all(s.join("world/region")).unwrap();
    std::fs::write(s.join("server.properties"), b"motd=one").unwrap();
    std::fs::write(s.join("world/level.dat"), b"level").unwrap();
    let big: Vec<u8> = (0..3_000_000u32)
        .map(|n| (n.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    std::fs::write(s.join("world/region/r.0.0.mca"), big).unwrap();
    (dir, paths)
}

fn no_progress() -> impl Fn(u64, u64) + Send + Sync {
    |_, _| {}
}

/// Copies, deletes the local backup, and gets it back from the destination.
async fn copy_delete_restore(store: Arc<dyn Store>, key: Option<Key>) {
    let (_dir, paths) = server();
    let made = snapshot(&paths, "s", &paths.server("s"), false).unwrap();
    let repo = Repo::new(store.clone(), "m", "s", key.clone());
    let mut known = HashMap::new();
    let sent = std::sync::Mutex::new((0, 0));
    sync::upload(
        &paths,
        "s",
        &repo,
        &made.name,
        &mut known,
        &|done, total| {
            *sent.lock().unwrap() = (done, total);
        },
    )
    .await
    .unwrap();
    let local_chunks = read_manifest(&manifest_path(&paths, "s", &made.name))
        .unwrap()
        .chunk_set();
    assert_eq!(known.len(), local_chunks.len());
    let (done, total) = *sent.lock().unwrap();
    assert_eq!(done, total);
    assert!(total > 0);
    assert_eq!(
        repo.snapshots().await.unwrap(),
        std::slice::from_ref(&made.name)
    );
    assert_eq!(repo.chunks().await.unwrap().len(), known.len());

    // Chunks are named by content hash only when not encrypted.
    let names: Vec<String> = repo.chunks().await.unwrap().into_keys().collect();
    assert_eq!(
        names.iter().all(|n| local_chunks.contains(n)),
        key.is_none(),
        "{names:?}"
    );

    // A second copy of an unchanged backup sends nothing.
    let again = snapshot(&paths, "s", &paths.server("s"), false).unwrap();
    let before = known.len();
    let total = std::sync::Mutex::new(u64::MAX);
    sync::upload(&paths, "s", &repo, &again.name, &mut known, &|_, t| {
        *total.lock().unwrap() = t;
    })
    .await
    .unwrap();
    assert_eq!(*total.lock().unwrap(), 0);
    assert_eq!(known.len(), before);

    // Gone from this computer…
    delete(&paths, "s", &made.name).unwrap();
    delete(&paths, "s", &again.name).unwrap();
    assert!(list(&paths, "s").is_empty());
    std::fs::remove_dir_all(chunks_dir(&paths, "s")).unwrap();
    std::fs::write(paths.server("s").join("server.properties"), b"motd=changed").unwrap();

    // …browsable from the destination without downloading the content…
    let manifest = sync::download(&paths, "s", &repo, &made.name, false)
        .await
        .unwrap();
    assert_eq!(manifest.entries.len(), 5);
    assert!(list(&paths, "s").is_empty());

    // …and back again.
    sync::download(&paths, "s", &repo, &made.name, true)
        .await
        .unwrap();
    assert_eq!(list(&paths, "s").len(), 1);
    restore_all(&paths, "s", &made.name, &paths.server("s"), &[]).unwrap();
    assert_eq!(
        std::fs::read(paths.server("s").join("server.properties")).unwrap(),
        b"motd=one"
    );
    assert_eq!(
        std::fs::metadata(paths.server("s").join("world/region/r.0.0.mca"))
            .unwrap()
            .len(),
        3_000_000
    );
    assert!(
        !paths
            .backups("s")
            .join("incoming")
            .read_dir()
            .is_ok_and(|mut d| d.next().is_some())
    );
}

#[tokio::test]
async fn folder_destination_round_trip() {
    let drive = tempfile::tempdir().unwrap();
    let store: Arc<dyn Store> = Arc::new(FolderStore::new(drive.path().to_path_buf()));
    copy_delete_restore(store, None).await;
    assert!(drive.path().join("m/s/repo.json").is_file());
    assert!(drive.path().join("m/s/snapshots").is_dir());
    assert!(drive.path().join("m/s/chunks").is_dir());
}

#[tokio::test]
async fn s3_destination_round_trip() {
    let memory = Arc::new(object_store::memory::InMemory::new());
    let store: Arc<dyn Store> = Arc::new(ObjectStoreBackend::new(memory.clone(), "raptr"));
    copy_delete_restore(store, None).await;
    // Everything is under the prefix.
    use futures_util::StreamExt;
    let keys: Vec<String> = memory
        .list(None)
        .map(|m| m.unwrap().location.to_string())
        .collect()
        .await;
    assert!(keys.iter().all(|k| k.starts_with("raptr/m/s/")), "{keys:?}");
    assert!(keys.contains(&"raptr/m/s/repo.json".to_string()));
}

#[tokio::test]
async fn encrypted_round_trip_and_wrong_key() {
    let memory = Arc::new(object_store::memory::InMemory::new());
    let store: Arc<dyn Store> = Arc::new(ObjectStoreBackend::new(memory.clone(), ""));
    let (_, key) = Key::create("a long password").unwrap();
    copy_delete_restore(store.clone(), Some(key)).await;

    // The objects there aren't readable without the key, and say so.
    use futures_util::StreamExt;
    let keys: Vec<String> = memory
        .list(None)
        .map(|m| m.unwrap().location.to_string())
        .collect()
        .await;
    let manifest_key = keys.iter().find(|k| k.contains("/snapshots/")).unwrap();
    let stored = store.get(manifest_key).await.unwrap().unwrap();
    assert!(zstd::stream::decode_all(&stored[..]).is_err());

    let (_, other) = Key::create("another password").unwrap();
    let wrong = Repo::new(store.clone(), "m", "s", Some(other));
    let name = wrong.snapshots().await.unwrap().remove(0);
    let err = wrong.get_manifest(&name).await.unwrap_err();
    assert!(err.to_string().contains("couldn't be decrypted"), "{err}");
    // And an encrypted repo can't be used as an unencrypted one.
    let plain = Repo::new(store, "m", "s", None);
    assert!(plain.ensure().await.is_err());
}

#[tokio::test]
async fn old_backups_cant_be_copied() {
    let (_dir, paths) = server();
    let memory = Arc::new(object_store::memory::InMemory::new());
    let repo = Repo::new(
        Arc::new(ObjectStoreBackend::new(memory, "")),
        "m",
        "s",
        None,
    );
    let v1 = snapshot_v1(&paths, "s", &paths.server("s"), false).unwrap();
    zip_folder(
        &paths.server("s"),
        &paths.backups("s").join("old.zip"),
        SKIP,
    )
    .unwrap();
    for name in [v1.name.as_str(), "old.zip"] {
        let err = sync::upload(
            &paths,
            "s",
            &repo,
            name,
            &mut HashMap::new(),
            &no_progress(),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("older version of Raptr"), "{err}");
    }
}

#[tokio::test]
async fn retention_and_collecting_at_the_destination() {
    let (_dir, paths) = server();
    let drive = tempfile::tempdir().unwrap();
    let repo = Repo::new(
        Arc::new(FolderStore::new(drive.path().to_path_buf())),
        "m",
        "s",
        None,
    );
    let mut known = HashMap::new();
    let manual = snapshot(&paths, "s", &paths.server("s"), false).unwrap();
    sync::upload(&paths, "s", &repo, &manual.name, &mut known, &no_progress())
        .await
        .unwrap();
    let mut autos = Vec::new();
    for n in 0..3 {
        std::fs::write(
            paths.server("s").join("server.properties"),
            format!("motd=auto{n}"),
        )
        .unwrap();
        let made = snapshot(&paths, "s", &paths.server("s"), true).unwrap();
        sync::upload(&paths, "s", &repo, &made.name, &mut known, &no_progress())
            .await
            .unwrap();
        autos.push(made.name);
        // Names are by the second.
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    }
    let mut headers = BTreeMap::new();
    let keep_one = Retention {
        last: 1,
        daily: 0,
        weekly: 0,
        monthly: 0,
    };
    let deleted = sync::prune(&repo, &keep_one, &mut headers, &mut known)
        .await
        .unwrap();
    assert_eq!(deleted, autos[..2]);
    let mut left = repo.snapshots().await.unwrap();
    left.sort();
    let mut expected = vec![manual.name.clone(), autos[2].clone()];
    expected.sort();
    assert_eq!(left, expected);
    assert_eq!(headers.len(), 2);

    // What's left still restores in full from there: nothing it uses was collected.
    let used: std::collections::HashSet<String> = [&manual.name, &autos[2]]
        .iter()
        .flat_map(|n| {
            read_manifest(&manifest_path(&paths, "s", n))
                .unwrap()
                .chunk_set()
        })
        .collect();
    let there = repo.chunks().await.unwrap();
    assert_eq!(there.len(), used.len());
    assert!(used.iter().all(|c| there.contains_key(c)));
    assert_eq!(known, there);

    let fresh = tempfile::tempdir().unwrap();
    let paths2 = Paths::at(fresh.path().to_path_buf());
    std::fs::create_dir_all(paths2.server("s")).unwrap();
    for name in [&manual.name, &autos[2]] {
        sync::download(&paths2, "s", &repo, name, true)
            .await
            .unwrap();
        restore_all(&paths2, "s", name, &paths2.server("s"), &[]).unwrap();
    }
    assert_eq!(
        std::fs::read(paths2.server("s").join("server.properties")).unwrap(),
        b"motd=auto2"
    );

    // Deleting one there keeps what the other uses.
    sync::delete(&repo, &manual.name, &mut known).await.unwrap();
    assert_eq!(repo.snapshots().await.unwrap(), [autos[2].clone()]);
    let still = read_manifest(&manifest_path(&paths, "s", &autos[2]))
        .unwrap()
        .chunk_set();
    let there = repo.chunks().await.unwrap();
    assert!(still.iter().all(|c| there.contains_key(c)));
}

/// Two computers copying servers with the same id to one destination: each prunes and
/// deletes only its own.
#[tokio::test]
async fn computers_sharing_a_destination_keep_to_their_own() {
    let drive = tempfile::tempdir().unwrap();
    let store: Arc<dyn Store> = Arc::new(FolderStore::new(drive.path().to_path_buf()));
    let (_one, paths_a) = server();
    let (_two, paths_b) = server();
    let a = Repo::new(store.clone(), "aaaaaaaaaaaaaaaa", "s", None);
    let b = Repo::new(store.clone(), "bbbbbbbbbbbbbbbb", "s", None);
    let made_b = snapshot(&paths_b, "s", &paths_b.server("s"), true).unwrap();
    let mut known_b = HashMap::new();
    sync::upload(
        &paths_b,
        "s",
        &b,
        &made_b.name,
        &mut known_b,
        &no_progress(),
    )
    .await
    .unwrap();
    let mut known_a = HashMap::new();
    for n in 0..2 {
        std::fs::write(
            paths_a.server("s").join("server.properties"),
            format!("a{n}"),
        )
        .unwrap();
        let made = snapshot(&paths_a, "s", &paths_a.server("s"), true).unwrap();
        sync::upload(&paths_a, "s", &a, &made.name, &mut known_a, &no_progress())
            .await
            .unwrap();
    }
    let keep_one = Retention {
        last: 1,
        daily: 0,
        weekly: 0,
        monthly: 0,
    };
    let mut headers = BTreeMap::new();
    let pruned = sync::prune(&a, &keep_one, &mut headers, &mut known_a)
        .await
        .unwrap();
    assert_eq!(pruned.len(), 1);
    assert_eq!(
        b.snapshots().await.unwrap(),
        std::slice::from_ref(&made_b.name)
    );
    a.delete_all().await.unwrap();
    assert!(a.snapshots().await.unwrap().is_empty());
    // B's backup is whole: it still downloads and restores.
    let fresh = tempfile::tempdir().unwrap();
    let paths_c = Paths::at(fresh.path().to_path_buf());
    std::fs::create_dir_all(paths_c.server("s")).unwrap();
    sync::download(&paths_c, "s", &b, &made_b.name, true)
        .await
        .unwrap();
    restore_all(&paths_c, "s", &made_b.name, &paths_c.server("s"), &[]).unwrap();

    // Rules that keep nothing prune nothing.
    let nothing = Retention {
        last: 0,
        daily: 0,
        weekly: 0,
        monthly: 0,
    };
    let mut headers = BTreeMap::new();
    assert!(
        sync::prune(&b, &nothing, &mut headers, &mut known_b)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        b.snapshots().await.unwrap(),
        std::slice::from_ref(&made_b.name)
    );
}

#[tokio::test]
async fn newer_backups_at_a_destination_are_refused() {
    let (_dir, paths) = server();
    let drive = tempfile::tempdir().unwrap();
    let store: Arc<dyn Store> = Arc::new(FolderStore::new(drive.path().to_path_buf()));
    let repo = Repo::new(store.clone(), "m", "s", None);
    let made = snapshot(&paths, "s", &paths.server("s"), false).unwrap();
    let mut manifest = read_manifest(&manifest_path(&paths, "s", &made.name)).unwrap();
    manifest.version += 1;
    repo.ensure().await.unwrap();
    repo.put_manifest(&made.name, &manifest).await.unwrap();
    let err = repo.get_manifest(&made.name).await.unwrap_err();
    assert!(err.to_string().contains("newer version"), "{err}");

    // A repo.json from a newer version too.
    let newer = Repo::new(store.clone(), "m", "t", None);
    store
        .put(
            "m/t/repo.json",
            br#"{"format":"raptr-backups","version":2,"server":"t","encrypted":false,"created":"2026-12-17T00:00:00Z"}"#.to_vec(),
        )
        .await
        .unwrap();
    let err = newer.ensure().await.unwrap_err();
    assert!(err.to_string().contains("newer version"), "{err}");
}

#[test]
fn each_data_folder_has_its_own_machine_id() {
    let one = tempfile::tempdir().unwrap();
    let two = tempfile::tempdir().unwrap();
    let a = super::repo::machine_id(&Paths::at(one.path().to_path_buf())).unwrap();
    let again = super::repo::machine_id(&Paths::at(one.path().to_path_buf())).unwrap();
    let b = super::repo::machine_id(&Paths::at(two.path().to_path_buf())).unwrap();
    assert_eq!(a, again);
    assert_ne!(a, b);
    assert!(super::repo::is_machine_id(&a));
    assert_eq!(
        std::fs::read_to_string(one.path().join("machine-id"))
            .unwrap()
            .trim(),
        a
    );
}

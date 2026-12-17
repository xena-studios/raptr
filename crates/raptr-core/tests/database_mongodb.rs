//! MongoDB hosts in a real container engine (decision 0010): a database and its user,
//! connecting with the user's URI, its admin refused from the network, the documents
//! browser and finds (read-only, and never code), the read-only user, backups and
//! restoring one database, import and export, a new password, deleting, and updates.
//! Runs only with `RAPTR_DOCKER_TESTS=1`. Everything it makes is labelled with its own
//! data folder's scope and removed at the end, even on failure.

mod common;

use std::io::Write as _;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use raptr_core::Core;
use raptr_core::databases::api::HostAction;
use raptr_core::databases::browse::{DocumentPage, FindOptions};
use raptr_core::databases::jobs;
use raptr_core::databases::updates::UpdateState;
use raptr_core::databases::{Connection, DbEngine, host};
use raptr_core::protocol::{DatabaseJob, DatabaseJobState, DbTableKind};
use raptr_core::storage::paths::Paths;

/// Removes this data folder's containers, volumes and networks when dropped.
struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let label = format!("label=raptr.data={}", self.0);
        let ids = |args: &[&str]| -> Vec<String> {
            let out = docker(args);
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_string)
                .filter(|l| !l.is_empty())
                .collect()
        };
        for c in ids(&["ps", "-aq", "--filter", &label]) {
            docker(&["rm", "-f", &c]);
        }
        for v in ids(&["volume", "ls", "-q", "--filter", &label]) {
            docker(&["volume", "rm", "-f", &v]);
        }
        for n in ids(&["network", "ls", "-q", "--filter", &label]) {
            docker(&["network", "rm", &n]);
        }
    }
}

fn docker(args: &[&str]) -> Output {
    Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs")
}

fn enabled() -> bool {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() == Ok("1") {
        return true;
    }
    panic!("Set RAPTR_DOCKER_TESTS=1 to run the MongoDB tests (they need Docker)");
}

/// Runs `script` with `docker <args…>` (`mongosh … /dev/stdin` last), fed on stdin; what
/// it printed, both streams.
fn fed(args: &[&str], script: &str) -> String {
    let mut child = Command::new("docker")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("docker runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string()
}

/// `body` run with `d` connected by the URI a server on this computer gets, aimed at
/// the engine's own port in its container. The URI goes on stdin, never an argument.
fn as_user(container: &str, c: &Connection, body: &str) -> String {
    let uri = c
        .url(DbEngine::Mongodb)
        .replace(&format!("127.0.0.1:{}", c.port), "127.0.0.1:27017");
    let script = format!(
        "const d = connect({});\ntry {{\n{body}\n}} catch (e) {{ print(\"error: \" + e.message); }}\n",
        serde_json::to_string(&uri).unwrap()
    );
    fed(
        &[
            "exec",
            "-i",
            "-e",
            "HOME=/tmp",
            container,
            "mongosh",
            "--quiet",
            "--norc",
            "--nodb",
            "/dev/stdin",
        ],
        &script,
    )
}

/// The `_id`s in `collection`, as the user sees them, in order.
fn ids(container: &str, c: &Connection, collection: &str) -> String {
    as_user(
        container,
        c,
        &format!(
            "print(d.getCollection({}).find({{}}, {{ _id: 1 }}).sort({{ _id: 1 }}).toArray()\
             .map(function (x) {{ return String(x._id); }}).join(\",\"));",
            serde_json::to_string(collection).unwrap()
        ),
    )
}

fn wait_job(job: u64) -> DatabaseJob {
    let start = Instant::now();
    loop {
        let found = jobs::list(None)
            .into_iter()
            .find(|j| j.job == job)
            .expect("the job is listed");
        if found.state != DatabaseJobState::Running {
            return found;
        }
        assert!(start.elapsed() < Duration::from_secs(180), "{found:?}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Backups are named by the second.
fn next_second() {
    std::thread::sleep(Duration::from_millis(1100));
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
#[allow(clippy::too_many_lines)]
fn a_mongodb_database_from_start_to_end() {
    if !enabled() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let scope = host::scope(&paths);
    let _cleanup = Cleanup(scope.clone());
    let db = core
        .block_on(core.create_database_with(Some(DbEngine::Mongodb), None, "shop", None))
        .unwrap();
    let other = core
        .block_on(core.create_database_with(Some(DbEngine::Mongodb), None, "other", None))
        .unwrap();
    assert_eq!(db.id, "mongodb/shop");
    let h = core.db_hosts().into_iter().next().unwrap().host;
    assert_eq!((h.engine, h.version.as_str()), (DbEngine::Mongodb, "8.0"));
    assert!((19017..20017).contains(&h.port), "{}", h.port);
    let name = host::docker_name(&paths, "mongodb");
    // Reserved names are refused.
    assert!(
        core.block_on(core.create_database_with(Some(DbEngine::Mongodb), None, "admin", None))
            .is_err()
    );

    // Its user, by its URI: its own database and nothing else.
    let c = core.database_connection(&db.id, None).unwrap();
    let oc = core.database_connection(&other.id, None).unwrap();
    assert!(
        c.url(DbEngine::Mongodb)
            .ends_with(&format!("@127.0.0.1:{}/shop?authSource=shop", h.port))
    );
    let out = as_user(
        &name,
        &c,
        "d.items.insertMany([{ _id: 1, name: \"Alex\", coins: 10 }, { _id: 2, name: \"Zoë 🐉\", \
         coins: 5 }, { _id: 3, name: \"Steve\", coins: 7 }]);\nd.items.createIndex({ name: 1 });\n\
         print(d.items.countDocuments());",
    );
    assert_eq!(out, "3");
    as_user(
        &name,
        &oc,
        "d.secret.insertOne({ v: \"hidden\" }); print(1);",
    );
    let out = as_user(
        &name,
        &c,
        "d.getSiblingDB(\"other\").secret.insertOne({ v: 1 }); print(\"wrote\");",
    );
    assert!(out.contains("not authorized"), "{out}");
    let out = as_user(
        &name,
        &c,
        "print(d.getSiblingDB(\"admin\").getCollectionNames());",
    );
    assert!(out.contains("not authorized"), "{out}");

    // Its admin can't sign in from the network (a container on the host's network), its
    // user can.
    let tools =
        String::from_utf8_lossy(&docker(&["exec", &name, "cat", "/etc/raptr/tools.yaml"]).stdout)
            .to_string();
    let admin_pw: String =
        serde_json::from_str(tools.trim().strip_prefix("password: ").unwrap()).unwrap();
    let image = h.image.clone();
    let label = format!("raptr.data={scope}");
    let sidecar = |uri: &str| {
        fed(
            &[
                "run",
                "--rm",
                "-i",
                "--label",
                &label,
                "--network",
                &name,
                "--entrypoint",
                "mongosh",
                &image,
                "--quiet",
                "--norc",
                "--nodb",
                "/dev/stdin",
            ],
            &format!(
                "try {{ connect({}).runCommand({{ listCollections: 1 }}); print(\"in\"); }} \
                 catch (e) {{ print(\"refused: \" + e.message); }}\n",
                serde_json::to_string(uri).unwrap()
            ),
        )
    };
    let out = sidecar(&format!(
        "mongodb://root:{admin_pw}@db-mongodb:27017/admin?authSource=admin"
    ));
    assert!(out.contains("refused"), "{out}");
    let out = sidecar(&format!(
        "mongodb://shop:{}@db-mongodb:27017/shop?authSource=shop",
        c.password
    ));
    assert_eq!(out, "in");

    // The browser: collections, documents, one changed, added and deleted by its _id.
    let tables = core.block_on(core.database_tables(&db.id, false)).unwrap();
    assert_eq!(tables.len(), 1, "{tables:?}");
    assert_eq!(tables[0].name, "items");
    assert_eq!(tables[0].kind, DbTableKind::Table);
    assert_eq!(tables[0].rows_estimate, Some(3));
    let page = DocumentPage {
        limit: Some(2),
        ..Default::default()
    };
    let docs = core
        .block_on(core.database_documents(&db.id, "items", page, false))
        .unwrap();
    assert_eq!(docs.documents.len(), 2);
    assert!(docs.more);
    let first = &docs.documents[0];
    assert_eq!(first.id.as_deref(), Some("{\"$numberInt\":\"1\"}"));
    assert!(first.json.contains("\"name\": \"Alex\""), "{}", first.json);
    let canonical = first.canonical.clone().unwrap();
    let changed = canonical.replace("Alex", "Alexandra");
    core.block_on(core.save_database_document(&db.id, "items", first.id.clone(), &changed))
        .unwrap();
    // The _id can't change.
    let moved = canonical.replace("{\"$numberInt\":\"1\"}", "{\"$numberInt\":\"9\"}");
    let e = core
        .block_on(core.save_database_document(&db.id, "items", first.id.clone(), &moved))
        .unwrap_err()
        .to_string();
    assert!(e.contains("can't be changed"), "{e}");
    let added = core
        .block_on(core.save_database_document(
            &db.id,
            "items",
            None,
            "{\"name\": \"New\", \"when\": {\"$date\": \"2026-12-12T00:00:00Z\"}}",
        ))
        .unwrap();
    assert!(added.contains("$oid"), "{added}");
    core.block_on(core.delete_database_document(&db.id, "items", &added))
        .unwrap();
    assert!(
        core.block_on(core.delete_database_document(&db.id, "items", &added))
            .is_err()
    );
    assert_eq!(ids(&name, &c, "items"), "1,2,3");
    let filtered = DocumentPage {
        filter: Some("{\"coins\": {\"$gt\": 6}}".into()),
        sort: Some("{\"coins\": -1}".into()),
        ..Default::default()
    };
    let docs = core
        .block_on(core.database_documents(&db.id, "items", filtered, false))
        .unwrap();
    let names: Vec<bool> = docs
        .documents
        .iter()
        .map(|d| d.json.contains("Alexandra"))
        .collect();
    assert_eq!(names, [true, false]);

    // Finds: read-only, as a read-only user, whatever they say.
    let found = core
        .block_on(core.find_database_documents(
            &db.id,
            "items",
            FindOptions {
                filter: Some("{\"name\": \"Steve\"}".into()),
                projection: Some("{\"_id\": 0, \"name\": 1}".into()),
                ..Default::default()
            },
        ))
        .unwrap();
    assert_eq!(found.documents.len(), 1);
    assert_eq!(
        found.documents[0].json.replace([' ', '\n'], ""),
        "{\"name\":\"Steve\"}"
    );
    assert_eq!(found.user, "shop_ro");
    let grouped = core
        .block_on(core.find_database_documents(
            &db.id,
            "items",
            FindOptions {
                pipeline: Some(
                    "[{\"$group\": {\"_id\": null, \"coins\": {\"$sum\": \"$coins\"}}}]".into(),
                ),
                ..Default::default()
            },
        ))
        .unwrap();
    assert!(
        grouped.documents[0].json.contains("\"coins\": 22"),
        "{grouped:?}"
    );
    for writes in [
        "[{\"$out\": \"copy\"}]",
        "[{\"$merge\": {\"into\": \"copy\"}}]",
    ] {
        let e = core
            .block_on(core.find_database_documents(
                &db.id,
                "items",
                FindOptions {
                    pipeline: Some(writes.into()),
                    ..Default::default()
                },
            ))
            .unwrap_err()
            .to_string();
        assert!(e.contains("read-only"), "{e}");
    }
    // Text that tries to be code is only ever data: a collection's name, a filter's value.
    for attack in [
        "items\"); db.getSiblingDB(\"shop\").dropDatabase(); (\"",
        "items'); db.dropDatabase(); ('",
    ] {
        let docs = core
            .block_on(core.database_documents(&db.id, attack, DocumentPage::default(), false))
            .unwrap();
        assert!(docs.documents.is_empty());
        let filter = serde_json::json!({ "name": attack }).to_string();
        let found = core
            .block_on(core.find_database_documents(
                &db.id,
                "items",
                FindOptions {
                    filter: Some(filter),
                    ..Default::default()
                },
            ))
            .unwrap();
        assert!(found.documents.is_empty());
    }
    let e = core
        .block_on(core.find_database_documents(
            &db.id,
            "items",
            FindOptions {
                filter: Some("db.dropDatabase()".into()),
                ..Default::default()
            },
        ))
        .unwrap_err()
        .to_string();
    assert!(e.contains("isn't JSON"), "{e}");
    // No server-side JavaScript: refused by the browser, and off in the engine.
    for filter in [
        "{\"$where\": \"this.coins > 1\"}",
        "{\"$expr\": {\"$function\": {\"body\": \"function () { return true; }\", \"args\": [], \"lang\": \"js\"}}}",
    ] {
        let e = core
            .block_on(core.find_database_documents(
                &db.id,
                "items",
                FindOptions {
                    filter: Some(filter.into()),
                    ..Default::default()
                },
            ))
            .unwrap_err()
            .to_string();
        assert!(e.contains("runs JavaScript"), "{e}");
    }
    let out = as_user(
        &name,
        &c,
        "print(d.items.find({ $where: \"true\" }).toArray().length);",
    );
    assert!(out.starts_with("error:"), "{out}");
    let cmd = String::from_utf8_lossy(
        &docker(&["inspect", "--format", "{{json .Config.Cmd}}", &name]).stdout,
    )
    .to_string();
    assert!(cmd.contains("--noscripting"), "{cmd}");
    // An _id that looks like an operator is a value: it deletes nothing.
    let e = core
        .block_on(core.delete_database_document(&db.id, "items", "{\"$ne\": null}"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("isn't there any more"), "{e}");
    let e = core
        .block_on(core.save_database_document(
            &db.id,
            "items",
            Some("{\"$gt\": 0}".into()),
            "{\"name\": \"x\"}",
        ))
        .unwrap_err()
        .to_string();
    assert!(e.contains("isn't there any more"), "{e}");
    assert_eq!(ids(&name, &c, "items"), "1,2,3");

    // The read-only user reads, and can't write.
    let reader = core.block_on(core.add_database_reader(&db.id)).unwrap();
    assert_eq!(reader.user, "shop_ro");
    assert!(reader.url.starts_with("mongodb://shop_ro@127.0.0.1:"));
    let rc = Connection {
        user: reader.user.clone(),
        password: core.database_reader_password(&db.id).unwrap(),
        ..c.clone()
    };
    assert_eq!(ids(&name, &rc, "items"), "1,2,3");
    let out = as_user(&name, &rc, "d.items.deleteMany({}); print(\"deleted\");");
    assert!(out.contains("not authorized"), "{out}");
    let out = as_user(
        &name,
        &rc,
        "d.getSiblingDB(\"other\").secret.findOne(); print(\"read\");",
    );
    assert!(out.contains("not authorized"), "{out}");
    // Its operations, from the admin's view.
    assert!(core.block_on(core.database_queries(&db.id)).is_ok());
    // Sizes are known.
    core.block_on(core.db_host_power("mongodb", HostAction::Start))
        .unwrap();
    assert!(core.db_hosts()[0].size_bytes.is_some());

    // A host backup, then one database put back from it alone.
    next_second();
    let dump = core.block_on(core.backup_db_host("mongodb")).unwrap();
    as_user(
        &name,
        &c,
        "d.items.deleteOne({ _id: 2 }); d.extra.insertOne({ x: 1 }); print(1);",
    );
    as_user(
        &name,
        &oc,
        "d.secret.insertOne({ v: \"after\" }); print(1);",
    );
    next_second();
    core.block_on(core.restore_database(&db.id, None, &dump.name))
        .unwrap();
    assert_eq!(ids(&name, &c, "items"), "1,2,3");
    let out = as_user(
        &name,
        &c,
        "print(d.getCollectionNames().sort().join(\",\"));",
    );
    assert_eq!(out, "items");
    // Its indexes came back, and the other database was left alone.
    let out = as_user(&name, &c, "print(d.items.getIndexes().length);");
    assert_eq!(out, "2");
    let out = as_user(&name, &oc, "print(d.secret.countDocuments());");
    assert_eq!(out, "2");
    // The read-only user still signs in.
    assert_eq!(ids(&name, &rc, "items"), "1,2,3");

    // Export, then import into another database (another name in the archive).
    let files = dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    let ended = wait_job(
        core.export_database(&db.id, &files.to_string_lossy())
            .unwrap(),
    );
    assert_eq!(ended.state, DatabaseJobState::Done, "{ended:?}");
    assert!(ended.file.ends_with(".archive.gz"), "{}", ended.file);
    let ended = wait_job(core.import_database(&other.id, &ended.file).unwrap());
    assert_eq!(ended.state, DatabaseJobState::Done, "{ended:?}");
    assert_eq!(ids(&name, &oc, "items"), "1,2,3");
    // Its own collection stays.
    let out = as_user(&name, &oc, "print(d.secret.countDocuments());");
    assert_eq!(out, "2");
    // A collection's documents as JSON (an array, and one per line).
    let players = files.join("players.json");
    std::fs::write(
        &players,
        "[{\"_id\": 1, \"name\": \"A\"}, {\"_id\": 2, \"at\": {\"$date\": \"2026-01-01T00:00:00Z\"}}]",
    )
    .unwrap();
    let ended = wait_job(
        core.import_database(&db.id, &players.to_string_lossy())
            .unwrap(),
    );
    assert_eq!(ended.state, DatabaseJobState::Done, "{ended:?}");
    let bans = files.join("bans.json");
    std::fs::write(&bans, "{\"_id\": \"x\"}\n{\"_id\": \"y\"}\n").unwrap();
    let ended = wait_job(
        core.import_database(&db.id, &bans.to_string_lossy())
            .unwrap(),
    );
    assert_eq!(ended.state, DatabaseJobState::Done, "{ended:?}");
    assert_eq!(ids(&name, &c, "players"), "1,2");
    assert_eq!(ids(&name, &c, "bans"), "x,y");
    // A file that fails leaves the database as it was.
    let broken = files.join("broken.archive");
    std::fs::write(&broken, b"not an archive").unwrap();
    let ended = wait_job(
        core.import_database(&db.id, &broken.to_string_lossy())
            .unwrap(),
    );
    assert_eq!(ended.state, DatabaseJobState::Failed, "{ended:?}");
    assert!(ended.error.unwrap_or_default().contains("as it was"));
    assert_eq!(ids(&name, &c, "items"), "1,2,3");
    assert!(
        core.import_database(&db.id, &files.join("x.sql").to_string_lossy())
            .is_err()
    );

    // A new password: the old one stops working.
    core.block_on(core.rotate_database_password(&db.id))
        .unwrap();
    let out = as_user(&name, &c, "print(d.items.countDocuments());");
    assert!(out.contains("Authentication failed"), "{out}");
    let c = core.database_connection(&db.id, None).unwrap();
    assert_eq!(as_user(&name, &c, "print(d.items.countDocuments());"), "3");

    // Deleting it: a final dump first, then it and its users are gone.
    core.block_on(core.delete_database(&db.id)).unwrap();
    assert!(
        core.db_host_backups("mongodb")
            .unwrap()
            .iter()
            .any(|b| b.label.as_deref() == Some("Before deleting shop"))
    );
    let out = as_user(&name, &c, "print(d.items.countDocuments());");
    assert!(out.contains("Authentication failed"), "{out}");
    let out = as_user(&name, &rc, "print(d.items.countDocuments());");
    assert!(out.contains("Authentication failed"), "{out}");
}

/// Starts an update and waits for it to end; how it ended, and its message.
fn update(core: &Core, id: &str, to: Option<&str>) -> (UpdateState, String) {
    core.update_db_host(id, to).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    loop {
        let p = core.db_host_updates(id).unwrap().progress.unwrap();
        if p.state != UpdateState::Running {
            eprintln!("{id} → {}: {:?}\n  {}", p.to, p.state, p.steps.join("\n  "));
            return (p.state, p.message.unwrap_or_default());
        }
        assert!(Instant::now() < deadline, "the update didn't end: {p:?}");
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// A patch update within a line, cut short and finished on the next start. On 9.0: the
/// 8.0 line has one release Raptr offers, as 8.0.34 refuses to start on Linux 6.19 and
/// newer kernels, Ubuntu 26.04's among them (SERVER-121912, SERVER-131779).
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mongodb_finishes_a_patch_cut_short() {
    if !enabled() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    core.block_on(core.create_db_host(None, DbEngine::Mongodb, None, Some("9.0.4".into())))
        .unwrap();
    let db = core
        .block_on(core.create_database_with(None, Some("mongodb".into()), "lp", None))
        .unwrap();
    let name = host::docker_name(&paths, "mongodb");
    let c = core.database_connection(&db.id, None).unwrap();
    as_user(
        &name,
        &c,
        "d.perms.insertMany([{ _id: 1 }, { _id: 2 }]); print(1);",
    );
    let u = core.db_host_updates("mongodb").unwrap();
    assert_eq!(u.running, "9.0.4");
    assert_eq!(u.patch.as_deref(), Some("9.0.8"));
    assert!(u.majors.is_empty(), "{:?}", u.majors);

    // A patch cut short (Raptr closed) after its image changed: the next start picks it
    // up and finishes it with its check (every collection validated, the feature
    // compatibility version the host's line).
    let backup = core.block_on(core.backup_db_host("mongodb")).unwrap();
    core.block_on(core.db_host_power("mongodb", HostAction::Stop))
        .unwrap();
    drop(core);
    let state_file = dir.path().join("databases/state.json");
    let mut state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap();
    let old_image = state["hosts"][0]["image"].as_str().unwrap().to_string();
    let new_image = old_image.replace(
        "9.0.4@sha256:452bdaf2127b8ff851e31410a267809b9829eded219979f2210e7c7efb85a058",
        "9.0.8@sha256:f3ab7aaf2a3e69494655e418eb450569a0bb6a1a913c3dc624245a0000bfaf4b",
    );
    assert_ne!(old_image, new_image);
    state["hosts"][0]["image"] = new_image.clone().into();
    state["patches"] = serde_json::json!([{
        "host": "mongodb",
        "from": "9.0.4",
        "from_image": old_image,
        "to": "9.0.8",
        "to_image": new_image,
        "backup": backup.name,
    }]);
    std::fs::write(&state_file, state.to_string()).unwrap();
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    core.block_on(core.db_host_power("mongodb", HostAction::Start))
        .unwrap();
    let u = core.db_host_updates("mongodb").unwrap();
    let p = u.progress.expect("the update picked up");
    assert_eq!(p.state, UpdateState::Done, "{p:?}");
    assert!(p.steps.iter().any(|s| s.contains("check clean")), "{p:?}");
    assert_eq!(u.running, "9.0.8");
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap();
    assert!(
        state["patches"].as_array().is_none_or(Vec::is_empty),
        "{state}"
    );
    assert_eq!(ids(&name, &c, "perms"), "1,2");
}

/// A major move to a new line on a new volume, and going back.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mongodb_moves_to_a_new_version_and_back() {
    if !enabled() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    core.block_on(core.create_db_host(None, DbEngine::Mongodb, None, None))
        .unwrap();
    let db = core
        .block_on(core.create_database_with(None, Some("mongodb".into()), "lp", None))
        .unwrap();
    core.block_on(core.add_database_reader(&db.id)).unwrap();
    let name = host::docker_name(&paths, "mongodb");
    let c = core.database_connection(&db.id, None).unwrap();
    as_user(
        &name,
        &c,
        "d.perms.insertMany([{ _id: 1 }, { _id: 2 }]); print(1);",
    );
    let u = core.db_host_updates("mongodb").unwrap();
    assert_eq!(u.running, "8.0.38");
    assert!(u.patch.is_none(), "{:?}", u.patch);
    assert_eq!(u.majors, ["9.0"]);

    // A major move: a new volume set up on 9.0, the data and users put in.
    let (state, message) = update(&core, "mongodb", Some("9.0"));
    assert_eq!(state, UpdateState::Done, "{message}");
    let u = core.db_host_updates("mongodb").unwrap();
    assert_eq!(u.running, "9.0.8");
    assert!(u.go_back.is_some());
    assert_eq!(ids(&name, &c, "perms"), "1,2");
    let rc = Connection {
        user: "lp_ro".into(),
        password: core.database_reader_password(&db.id).unwrap(),
        ..c.clone()
    };
    assert_eq!(ids(&name, &rc, "perms"), "1,2");
    let fcv = fed(
        &[
            "exec",
            "-i",
            "-e",
            "HOME=/tmp",
            &name,
            "mongosh",
            "--quiet",
            "--norc",
            "mongodb://127.0.0.1:27017/admin",
            "/dev/stdin",
        ],
        "load(\"/etc/raptr/root.js\");\nprint(db.adminCommand({ getParameter: 1, featureCompatibilityVersion: 1 }).featureCompatibilityVersion.version);\n",
    );
    assert_eq!(fcv, "9.0");

    // Go back: the old volume and version again.
    as_user(&name, &c, "d.perms.insertOne({ _id: 3 }); print(1);");
    core.block_on(core.db_host_go_back("mongodb")).unwrap();
    assert_eq!(core.db_host_updates("mongodb").unwrap().running, "8.0.38");
    assert_eq!(ids(&name, &c, "perms"), "1,2");
}

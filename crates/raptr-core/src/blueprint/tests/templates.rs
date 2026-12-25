//! `.tmpl` files in `copy`, `merge` and `seed`: only what they make reaches the server.

use super::*;

const TEMPLATES: &str = r#"
format = 1
[layers.base]
copy = "base"

[servers.game]
egg = "minecraft/paper"
layers = ["base"]
secrets = ["DB_PASSWORD"]

[servers.game.files]
merge = [
  { file = "over/config.yml", into = "config.yml" },
  { file = "over/paper.yml.tmpl", into = "paper.yml", create = true },
]
seed = [{ file = "seed/first.yml.tmpl", into = "first.yml" }]

[secrets]
DB_PASSWORD = { ask = "The database password" }
"#;

fn templates() -> (tempfile::TempDir, Loaded, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path().join("repo");
    std::fs::create_dir_all(r.join(".git")).unwrap();
    write(&r, FILE, TEMPLATES);
    write(&r, "base/config.yml.tmpl", "db: ${DB_PASSWORD}\nsize: 1\n");
    write(&r, "over/config.yml", "size: 2\n");
    write(&r, "over/paper.yml.tmpl", "secret: ${DB_PASSWORD}\n");
    write(&r, "seed/first.yml.tmpl", "first: ${DB_PASSWORD}\n");
    let loaded = Loaded::read(&find(&r).unwrap()).unwrap();
    let folder = dir.path().join("game");
    std::fs::create_dir_all(&folder).unwrap();
    (dir, loaded, folder)
}

fn sync(loaded: &Loaded, folder: &Path, old: &State) -> apply::Plan {
    let plan = rt().block_on(plan_for(loaded, folder, old, &[])).unwrap();
    apply::apply(&plan, folder, None).unwrap();
    plan
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn only_filled_in_files_reach_the_server() {
    let (_dir, loaded, folder) = templates();
    let plan = sync(&loaded, &folder, &State::default());
    assert_eq!(names(&folder), ["config.yml", "first.yml", "paper.yml"]);
    // The overlay lands on top of the filled-in file.
    assert_eq!(read(&folder, "config.yml"), "db: hunter2\nsize: 2\n");
    assert_eq!(read(&folder, "paper.yml"), "secret: hunter2\n");
    assert_eq!(read(&folder, "first.yml"), "first: hunter2\n");
    // Merged files and seeds are the server's; all three hold the secret.
    assert_eq!(plan.state.owned.keys().collect::<Vec<_>>(), ["config.yml"]);
    let secret = ["config.yml", "first.yml", "paper.yml"].map(String::from);
    assert_eq!(plan.state.secret_files, BTreeSet::from(secret.clone()));

    // A seed is left alone from then on, and still known to hold the secret.
    write(&folder, "first.yml", "first: edited\n");
    let again = sync(&loaded, &folder, &plan.state);
    assert!(again.changes.is_empty(), "{:?}", again.changes);
    assert!(again.notes.is_empty(), "{:?}", again.notes);
    assert_eq!(read(&folder, "first.yml"), "first: edited\n");
    assert_eq!(again.state.secret_files, BTreeSet::from(secret));
}

/// What Raptr 0.1 left: each copied or seeded template beside the file it made, both
/// (but for the seed's template) in the state as Raptr's.
fn old_leftovers(folder: &Path) -> State {
    use sha2::Digest as _;
    let mut state = State::default();
    for (rel, text, owned) in [
        ("config.yml.tmpl", "db: ${DB_PASSWORD}\nsize: 1\n", true),
        ("config.yml", "db: hunter2\nsize: 1\n", true),
        ("first.yml.tmpl", "first: ${DB_PASSWORD}\n", false),
        ("first.yml", "first: hunter2\n", true),
    ] {
        write(folder, rel, text);
        if owned {
            let hash = hex::encode(sha2::Sha256::digest(text.as_bytes()));
            state.owned.insert(rel.into(), hash);
        }
    }
    state
}

#[test]
fn templates_left_by_earlier_syncs_go() {
    let (_dir, loaded, folder) = templates();
    let old = old_leftovers(&folder);
    let plan = sync(&loaded, &folder, &old);
    assert_eq!(names(&folder), ["config.yml", "first.yml", "paper.yml"]);
    assert_eq!(read(&folder, "first.yml"), "first: hunter2\n");
    assert!(!plan.state.owned.contains_key("first.yml"));

    // Also when the seed's file was edited, which made 0.1 forget it.
    let mut old = old_leftovers(&folder);
    old.owned.remove("first.yml");
    write(&folder, "first.yml", "first: edited\n");
    sync(&loaded, &folder, &old);
    assert_eq!(names(&folder), ["config.yml", "first.yml", "paper.yml"]);
    assert_eq!(read(&folder, "first.yml"), "first: edited\n");

    // One changed on the server is kept.
    let old = old_leftovers(&folder);
    write(&folder, "config.yml.tmpl", "mine\n");
    sync(&loaded, &folder, &old);
    assert_eq!(read(&folder, "config.yml.tmpl"), "mine\n");
}

#[test]
fn files_waiting_for_a_secret_are_shown_and_never_removed() {
    let (dir, loaded, folder) = templates();
    let synced = sync(&loaded, &folder, &State::default()).state;
    std::fs::remove_file(folder.join("paper.yml")).unwrap();
    let (plugin_dir, fit) = loaded.fit("game");
    let plan = rt()
        .block_on(apply::plan(
            &reqwest::Client::new(),
            &loaded.root,
            &loaded.blueprint,
            &loaded.lock,
            &Target {
                name: "game",
                folder: &folder,
                plugin_dir,
                fit,
            },
            &synced,
            &Options {
                cache: dir.path().join("cache"),
                github_token: None,
                commit: None,
                locked: false,
                dev: false,
                take: BTreeSet::new(),
                values: None,
                known: Default::default(),
            },
        ))
        .unwrap();
    let changes: Vec<(&str, ChangeKind)> = plan
        .changes
        .iter()
        .map(|c| (c.path.as_str(), c.change))
        .collect();
    assert_eq!(
        changes,
        [
            ("config.yml", ChangeKind::Update),
            ("paper.yml", ChangeKind::Add)
        ]
    );
    assert!(plan.is_empty());
    assert_eq!(plan.state.owned, synced.owned);
}

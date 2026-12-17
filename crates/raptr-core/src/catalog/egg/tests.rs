use super::*;

const PTDL: &str = r##"{
    "_comment": "DO NOT EDIT: FILE GENERATED AUTOMATICALLY BY PTERODACTYL PANEL",
    "meta": {"version": "PTDL_v2", "update_url": null},
    "exported_at": "2026-01-01T00:00:00+00:00",
    "name": "Paper",
    "author": "parker@pterodactyl.io",
    "description": "High performance Spigot fork",
    "features": ["eula", "java_version"],
    "docker_images": {"Java 21": "ghcr.io/pterodactyl/yolks:java_21", "Java 17": "ghcr.io/pterodactyl/yolks:java_17"},
    "file_denylist": [],
    "startup": "java -Xms128M -Xmx{{SERVER_MEMORY}}M -jar {{SERVER_JARFILE}}",
    "config": {
        "files": "{\"server.properties\": {\"parser\": \"properties\", \"find\": {\"server-port\": \"{{server.build.default.port}}\"}}}",
        "startup": "{\"done\": \")! For help, type \"}",
        "logs": "{}",
        "stop": "stop"
    },
    "scripts": {"installation": {"script": "#!/bin/bash\r\ncd /mnt/server\r\necho hi", "container": "ghcr.io/pterodactyl/installers:alpine", "entrypoint": "ash"}},
    "variables": [
        {"name": "Server Jar File", "description": "The jar", "env_variable": "SERVER_JARFILE", "default_value": "server.jar", "user_viewable": true, "user_editable": true, "rules": "required|regex:/^([\\w\\d._-]+)(\\.jar)$/", "field_type": "text"},
        {"name": "Build", "description": "", "env_variable": "BUILD_NUMBER", "default_value": "latest", "user_viewable": true, "user_editable": false, "rules": "required|string|max:20", "field_type": "text", "sort": 2}
    ],
    "x-raptr": {"arch": ["amd64", "arm64"], "players": {"query": "minecraft"}, "backup": {"pre": ["save-off"], "post": ["save-on"], "timeout": "5m"}}
}"##;

#[test]
fn a_pterodactyl_egg_imports_field_for_field() {
    let imported = ptdl::import(PTDL).unwrap();
    let egg = &imported.egg;
    assert_eq!(egg.meta.version, FORMAT);
    assert_eq!(egg.name, "Paper");
    assert_eq!(
        egg.docker_images.keys().collect::<Vec<_>>(),
        ["Java 21", "Java 17"],
        "the first image stays the default"
    );
    assert_eq!(
        egg.config.files.as_ref().unwrap()["server.properties"]["parser"],
        "properties"
    );
    assert_eq!(
        egg.config.startup.as_ref().unwrap()["done"],
        ")! For help, type "
    );
    assert!(egg.config.logs.is_none(), "an empty section is left out");
    let install = egg.scripts.installation.as_ref().unwrap();
    assert_eq!(
        (install.script.as_str(), install.entrypoint.as_str()),
        (INSTALL_FILE, "ash")
    );
    assert_eq!(
        imported.install.as_deref(),
        Some("#!/bin/bash\ncd /mnt/server\necho hi\n")
    );
    assert!(!egg.variables[1].user_editable);
    assert!(
        egg.variables[1].extra.is_empty(),
        "Pelican's sort is dropped"
    );
    assert_eq!(egg.raptr.arch, ["amd64", "arm64"]);
    assert_eq!(egg.raptr.players.as_ref().unwrap().query, "minecraft");
    assert!(egg.extra.is_empty(), "export records are dropped");
    assert!(imported.notes.is_empty());
}

#[test]
fn eggs_round_trip_through_yaml_and_pterodactyl_json() {
    let imported = ptdl::import(PTDL).unwrap();
    let yaml = imported.egg.to_yaml("egg.schema.json");
    assert!(yaml.starts_with("# yaml-language-server: $schema=egg.schema.json\n"));
    let back = Egg::from_yaml(&yaml).unwrap();
    assert_eq!(back, imported.egg);

    let json = ptdl::export(&back, imported.install.as_deref(), false);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["meta"]["version"], "PTDL_v2");
    assert!(
        value["config"]["files"].is_string(),
        "Pterodactyl wants strings"
    );
    assert_eq!(value["config"]["logs"], "{}");
    assert_eq!(value["variables"][1]["user_editable"], false);
    assert_eq!(value["x-raptr"]["arch"][0], "amd64");
    let again = ptdl::import(&json).unwrap();
    assert_eq!(again.egg, imported.egg);
    assert_eq!(again.install, imported.install);

    let plain: serde_json::Value = serde_json::from_str(&ptdl::export(&back, None, true)).unwrap();
    assert!(plain.get("x-raptr").is_none());
}

#[test]
fn pterodactyls_older_format_becomes_a_labelled_image() {
    let v1 = r#"{"meta": {"version": "PTDL_v1"}, "name": "Old", "image": "quay.io/pterodactyl/core:java",
        "startup": "java -jar server.jar", "config": {"files": "", "startup": "", "logs": "", "stop": "stop"},
        "scripts": {"installation": {"script": "", "container": null, "entrypoint": null}}, "variables": []}"#;
    let imported = ptdl::import(v1).unwrap();
    assert_eq!(
        imported.egg.docker_images["quay.io/pterodactyl/core:java"],
        "quay.io/pterodactyl/core:java"
    );
    assert!(imported.egg.scripts.installation.is_none());
    assert!(imported.install.is_none());
    assert_eq!(imported.notes.len(), 1);
}

#[test]
fn what_isnt_an_egg_is_refused() {
    assert!(ptdl::import("not an egg at all {").is_err());
    assert!(ptdl::import(r#"{"name": "no startup"}"#).is_err());
    assert!(ptdl::import("[1, 2]").is_err());
    assert!(Egg::from_yaml("meta: {version: PTDL_v2}\nname: x\nstartup: y\n").is_err());
}

#[test]
fn unknown_keys_survive_a_round_trip() {
    let text = PTDL.replacen(
        "\"name\": \"Paper\",",
        "\"name\": \"Paper\", \"x-other\": {\"a\": 1},",
        1,
    );
    let imported = ptdl::import(&text).unwrap();
    assert_eq!(imported.egg.extra["x-other"]["a"], 1);
    let back = Egg::from_yaml(&imported.egg.to_yaml("s")).unwrap();
    assert_eq!(back.extra["x-other"]["a"], 1);
}

/// `eggs/egg.schema.json` is generated: `RAPTR_WRITE_SCHEMA=1 cargo test -p raptr-core
/// schema` rewrites it.
#[test]
fn the_published_schema_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eggs/egg.schema.json");
    let current = schema();
    if std::env::var_os("RAPTR_WRITE_SCHEMA").is_some() {
        std::fs::write(&path, &current).unwrap();
    }
    let saved = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        saved == current,
        "eggs/egg.schema.json is out of date: run RAPTR_WRITE_SCHEMA=1 cargo test -p raptr-core schema"
    );
}

/// Every egg in `eggs/` parses, is written the one canonical way, and survives export to
/// Pterodactyl JSON and back. `RAPTR_WRITE_EGGS=1 cargo test -p raptr-core
/// every_library_egg` rewrites them in canonical form (after a change to the format).
#[test]
fn every_library_egg_round_trips() {
    let rewrite = std::env::var_os("RAPTR_WRITE_EGGS").is_some();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eggs");
    let mut count = 0;
    for category in std::fs::read_dir(&root).unwrap().flatten() {
        if !category.path().is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(category.path()).unwrap().flatten() {
            let dir = entry.path();
            let mut text = std::fs::read_to_string(dir.join(EGG_FILE)).unwrap();
            let egg = Egg::from_yaml(&text).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
            if rewrite {
                text = egg.to_yaml("../../egg.schema.json");
                std::fs::write(dir.join(EGG_FILE), &text).unwrap();
            }
            let install = egg
                .install_file()
                .map(|f| std::fs::read_to_string(dir.join(f)).unwrap());
            let json = ptdl::export(&egg, install.as_deref(), false);
            let back = ptdl::import(&json).unwrap();
            assert!(
                egg.raptr.license.as_deref().is_some_and(|l| !l.is_empty()),
                "{} has no raptr.license (eggs/NOTICE)",
                dir.display()
            );
            assert_eq!(back.egg, egg, "{}", dir.display());
            assert_eq!(back.install, install, "{}", dir.display());
            assert_eq!(
                egg.to_yaml("../../egg.schema.json"),
                text,
                "{} isn't in canonical form",
                dir.display()
            );
            count += 1;
        }
    }
    assert!(count >= 350, "only {count} eggs");
}

/// YAML 1.1's booleans are written quoted, so every YAML reader sees text; block
/// scalars and words inside longer values are left alone.
#[test]
fn yaml_1_1_booleans_are_quoted() {
    let yaml =
        "a: off\nb: 'no'\nc:\n- yes\n- maybe\nd: say no\nscript: |-\n  x: on\n  - off\ne: On\n";
    assert_eq!(
        super::quote_yaml11_booleans(yaml),
        "a: 'off'\nb: 'no'\nc:\n- 'yes'\n- maybe\nd: say no\nscript: |-\n  x: on\n  - off\ne: 'On'\n"
    );
}

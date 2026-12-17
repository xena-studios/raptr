use super::*;

fn drop_raptr(text: &str) -> String {
    remove_json_entry(text, "mcpServers", "raptr")
        .unwrap()
        .expect("an entry to remove")
}

#[test]
fn only_our_entry_goes_and_the_rest_stays_byte_for_byte() {
    let before = r#"{
  "theme": "dark",
  "mcpServers": {
    "other": { "command": "x" },
    "raptr": {
      "command": "/Applications/Raptr.app/Contents/MacOS/raptr",
      "args": ["mcp"]
    },
    "last": { "command": "y" }
  },
  "z": 1
}
"#;
    assert_eq!(
        drop_raptr(before),
        r#"{
  "theme": "dark",
  "mcpServers": {
    "other": { "command": "x" },
    "last": { "command": "y" }
  },
  "z": 1
}
"#
    );
}

#[test]
fn the_last_or_only_entry_takes_the_right_comma() {
    let last =
        "{\n  \"mcpServers\": {\n    \"a\": {},\n    \"raptr\": {\"command\": \"raptr\"}\n  }\n}\n";
    assert_eq!(
        drop_raptr(last),
        "{\n  \"mcpServers\": {\n    \"a\": {}\n  }\n}\n"
    );
    let only = "{\n  \"mcpServers\": {\n    \"raptr\": {\"command\": \"raptr\"}\n  }\n}\n";
    assert_eq!(drop_raptr(only), "{\n  \"mcpServers\": {\n  }\n}\n");
    let inline = r#"{"mcpServers":{"raptr":{"command":"raptr"},"b":1},"c":[1,2]}"#;
    assert_eq!(drop_raptr(inline), r#"{"mcpServers":{"b":1},"c":[1,2]}"#);
    let crlf = "{\r\n  \"mcpServers\": {\r\n    \"raptr\": {},\r\n    \"b\": 1\r\n  }\r\n}\r\n";
    assert_eq!(
        drop_raptr(crlf),
        "{\r\n  \"mcpServers\": {\r\n    \"b\": 1\r\n  }\r\n}\r\n"
    );
}

#[test]
fn comments_and_trailing_commas_survive() {
    let zed = r#"// Zed settings
{
  "theme": "One Dark", // the look
  /* servers */
  "context_servers": {
    // Raptr's
    "raptr": { "command": "raptr", "args": ["mcp"] },
    "other": { "command": "x", }, // keep me
  },
}
"#;
    let out = remove_json_entry(zed, "context_servers", "raptr")
        .unwrap()
        .unwrap();
    assert_eq!(
        out,
        r#"// Zed settings
{
  "theme": "One Dark", // the look
  /* servers */
  "context_servers": {
    // Raptr's
    "other": { "command": "x", }, // keep me
  },
}
"#
    );
}

#[test]
fn strings_that_look_like_structure_are_read_as_strings() {
    let tricky = r#"{"x": "}{,\"raptr\": //", "mcpServers": {"a": "/* not a comment */", "raptr": {"args": ["]", "}"]}}}"#;
    assert_eq!(
        drop_raptr(tricky),
        r#"{"x": "}{,\"raptr\": //", "mcpServers": {"a": "/* not a comment */"}}"#
    );
}

#[test]
fn nothing_to_remove_and_broken_files() {
    assert_eq!(
        remove_json_entry(r#"{"mcpServers": {"a": 1}}"#, "mcpServers", "raptr").unwrap(),
        None
    );
    // `raptr` somewhere else isn't ours.
    assert_eq!(
        remove_json_entry(
            r#"{"raptr": {}, "servers": {"raptr": 1}}"#,
            "mcpServers",
            "raptr"
        )
        .unwrap(),
        None
    );
    assert!(remove_json_entry("{ not json", "mcpServers", "raptr").is_err());
}

#[test]
fn a_repeated_entry_goes_entirely() {
    let twice = r#"{"mcpServers": {"raptr": {"a": 1}, "b": 2, "raptr": {"a": 3}}}"#;
    assert_eq!(drop_raptr(twice), r#"{"mcpServers": {"b": 2}}"#);
}

#[test]
fn toml_keeps_its_formatting() {
    let before = "# Codex\nmodel = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\" # keep\n\n[mcp_servers.raptr]\ncommand = \"/usr/local/bin/raptr\"\nargs = [\"mcp\"]\n\n[profiles.fast]\nmodel = \"mini\"\n";
    let after = remove_toml_entry(before, "raptr").unwrap().unwrap();
    assert_eq!(
        after,
        "# Codex\nmodel = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\" # keep\n\n[profiles.fast]\nmodel = \"mini\"\n"
    );
    assert_eq!(remove_toml_entry(&after, "raptr").unwrap(), None);
    assert!(remove_toml_entry("= oops", "raptr").is_err());
}

#[test]
fn raptr_programs_are_recognised() {
    for ours in [
        "raptr",
        "/Applications/Raptr.app/Contents/MacOS/raptr",
        r"C:\Users\Ada\AppData\Local\Raptr\raptr.exe",
        "/home/ada/.local/share/raptr/bin/raptr",
        "\"/opt/Raptr App/raptr\"",
    ] {
        assert!(is_raptr(ours), "{ours}");
    }
    for theirs in ["npx", "/usr/bin/node", r"C:\tools\uv.exe", ""] {
        assert!(!is_raptr(theirs), "{theirs}");
    }
}

#[test]
fn files_are_edited_in_place_and_others_entries_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let dirs = ToolDirs::under(home.path());
    let files = entry_files(&dirs);
    let cursor = files.iter().find(|f| f.tool == "Cursor").unwrap();
    std::fs::create_dir_all(cursor.path.parent().unwrap()).unwrap();
    std::fs::write(
        &cursor.path,
        r#"{"mcpServers": {"raptr": {"command": "/x/raptr"}, "y": {"command": "y"}}}"#,
    )
    .unwrap();
    assert!(cursor.has_ours());
    assert_eq!(remove_entry(cursor).unwrap(), Removal::Removed);
    assert!(!cursor.has_ours());
    assert_eq!(
        std::fs::read_to_string(&cursor.path).unwrap(),
        r#"{"mcpServers": {"y": {"command": "y"}}}"#
    );
    assert_eq!(remove_entry(cursor).unwrap(), Removal::Absent);

    // Someone else's `raptr` entry stays.
    let gemini = files.iter().find(|f| f.tool == "Gemini CLI").unwrap();
    std::fs::create_dir_all(gemini.path.parent().unwrap()).unwrap();
    let theirs = r#"{"mcpServers": {"raptr": {"command": "npx", "args": ["raptr-proxy"]}}}"#;
    std::fs::write(&gemini.path, theirs).unwrap();
    assert!(!gemini.has_ours());
    assert_eq!(
        remove_entry(gemini).unwrap(),
        Removal::NotOurs("npx".into())
    );
    assert_eq!(std::fs::read_to_string(&gemini.path).unwrap(), theirs);

    // No file: nothing to do.
    let windsurf = files.iter().find(|f| f.tool == "Windsurf").unwrap();
    assert_eq!(remove_entry(windsurf).unwrap(), Removal::Absent);
    assert!(!windsurf.path.exists());
}

#[cfg(unix)]
#[test]
fn a_symlinked_config_is_edited_where_it_points_and_keeps_its_mode() {
    use std::os::unix::fs::PermissionsExt as _;
    let home = tempfile::tempdir().unwrap();
    let dotfiles = home.path().join("dotfiles/codex.toml");
    std::fs::create_dir_all(dotfiles.parent().unwrap()).unwrap();
    std::fs::write(
        &dotfiles,
        "[mcp_servers.raptr]\ncommand = \"raptr\"\nargs = [\"mcp\"]\n",
    )
    .unwrap();
    std::fs::set_permissions(&dotfiles, std::fs::Permissions::from_mode(0o600)).unwrap();
    let dirs = ToolDirs::under(home.path());
    std::fs::create_dir_all(&dirs.codex_home).unwrap();
    let link = dirs.codex_home.join("config.toml");
    std::os::unix::fs::symlink(&dotfiles, &link).unwrap();
    let codex = entry_files(&dirs)
        .into_iter()
        .find(|f| f.tool == "Codex CLI")
        .unwrap();
    assert_eq!(remove_entry(&codex).unwrap(), Removal::Removed);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&dotfiles).unwrap(), "");
    let mode = std::fs::metadata(&dotfiles).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

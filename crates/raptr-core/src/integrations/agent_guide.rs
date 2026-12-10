//! `CLAUDE.md` and `AGENTS.md` in each server's folder: what the server is and how to
//! drive it, for Claude Code, Codex, Cursor and the other tools that read one of them
//! (or anyone) opening the folder. Both say the same thing.
//!
//! Each file ends with a marker holding the SHA-256 of what we wrote. We only rewrite
//! it while that still matches, so once someone edits the file it's theirs.

use std::fmt::Write as _;

use sha2::{Digest as _, Sha256};

use crate::catalog::recipe::Recipe;
use crate::storage::files;
use crate::storage::paths::Paths;
use crate::{Error, Result, ServerConfig};

pub const CLAUDE_FILE: &str = "CLAUDE.md";
/// The same guide under the name most other coding agents read.
pub const AGENTS_FILE: &str = "AGENTS.md";
const MARKER: &str = "<!-- raptr:sha256=";

/// Writes (or refreshes) the server's `CLAUDE.md` and `AGENTS.md`. Returns whether it
/// wrote either; a file someone edited is left alone.
pub fn write_guide(paths: &Paths, config: &ServerConfig, recipe: &Recipe) -> Result<bool> {
    let folder = paths.server(&config.id);
    std::fs::create_dir_all(&folder).map_err(Error::io("create", &folder))?;
    let mut wrote = false;
    for file in [CLAUDE_FILE, AGENTS_FILE] {
        let path = folder.join(file);
        let existing = files::read_inside(&folder, &path)?;
        if existing.as_deref().is_some_and(|e| !is_ours_unchanged(e)) {
            continue;
        }
        let body = guide(paths, config, recipe, file);
        let text = format!("{body}{MARKER}{} -->\n", hash(&body));
        if existing.as_deref() == Some(text.as_str()) {
            continue;
        }
        files::write_inside(&folder, &path, text.as_bytes())?;
        wrote = true;
    }
    Ok(wrote)
}

fn hash(body: &str) -> String {
    hex::encode(Sha256::digest(body.as_bytes()))
}

/// The file is one we wrote and nobody has changed since.
fn is_ours_unchanged(text: &str) -> bool {
    is_unchanged(text, MARKER)
}

/// The file ends with `marker` holding the hash of everything before it: whoever wrote
/// it wrote it, and nobody has changed it since.
pub(crate) fn is_unchanged(text: &str, marker_start: &str) -> bool {
    let Some(at) = text.rfind(marker_start) else {
        return false;
    };
    let (body, marker) = text.split_at(at);
    let stored = marker[marker_start.len()..]
        .trim_end()
        .trim_end_matches("-->")
        .trim();
    stored == hash(body)
}

fn guide(paths: &Paths, config: &ServerConfig, recipe: &Recipe, file: &str) -> String {
    let id = &config.id;
    let minecraft = recipe.game.to_lowercase().contains("minecraft");
    let mut s = String::new();
    let _ = writeln!(s, "# {}\n", config.name);
    let version = if config.version.is_empty() {
        String::new()
    } else {
        format!(", version {}", config.version)
    };
    let _ = writeln!(
        s,
        "A {} server ({}{version}, recipe `{}`) run by Raptr. Server id: `{id}`.\n",
        recipe.game, recipe.name, recipe.id
    );
    if let Some(port) = recipe.main_port(&config.values) {
        let _ = writeln!(s, "Main port: {port}.\n");
    }
    let _ = writeln!(
        s,
        "Raptr owns this server's process. Don't start the server yourself \
         (`java -jar …`, `./start.sh`): two copies would fight over the files and the port. \
         Use the tools below.\n"
    );

    s.push_str("## Controlling it\n\n");
    let _ = writeln!(
        s,
        "With the `raptr` MCP tools (Claude Code, Codex, Cursor and others, once set up in \
         Raptr's settings; each takes `\"id\": \"{id}\"`):\n\n\
         - `server_status`: state, players, port, address, memory and CPU\n\
         - `start`, `stop`, `restart`, `kill` (kill loses unsaved changes)\n\
         - `send_command`: type a console command\n\
         - `console_tail`: recent console output; pass the returned `cursor` as `since` for only new lines\n\
         - `list_files`, `read_file`, `write_file`, `delete_file` (paths are relative to this folder)\n\
         - `backups_list`, `backup_create` (with an optional `label`), `backup_restore`\n\
         - `backup_files` and `backup_restore_files`: look inside a backup and put back only some files\n\
         - `backups_overview`: space used, which backups are kept, and copies to destinations\n\
         - `addons_search`, `addon_project`, `addons_install`, `addons_list` (Modrinth; `addon_project` shows one add-on's page and versions)\n"
    );
    let _ = writeln!(
        s,
        "From a terminal (with Raptr open, or `raptr serve` running):\n\n\
         ```sh\n\
         raptr status {id}\n\
         raptr start {id}\n\
         raptr send {id} \"say hello\"\n\
         raptr console {id} --tail 50 --follow\n\
         raptr stop {id}\n\
         ```\n"
    );

    s.push_str("## Files\n\n");
    s.push_str(
        "- Raptr keeps this server's own settings outside this folder: change them in the app.\n",
    );
    let other = if file == CLAUDE_FILE {
        AGENTS_FILE
    } else {
        CLAUDE_FILE
    };
    s.push_str(&format!(
        "- `{file}`: this file, and `{other}` says the same. Raptr keeps each up to \
         date until you edit it.\n"
    ));
    if minecraft {
        s.push_str("- `logs/latest.log`: the server's log (older logs are gzipped next to it).\n");
    } else {
        s.push_str("- Logs: read the console with `console_tail`; some games also write a `logs/` folder.\n");
    }
    for file in &recipe.config_files {
        let keys: Vec<&str> = file.set.keys().map(String::as_str).collect();
        if keys.is_empty() {
            let _ = writeln!(s, "- `{}`: configuration.", file.path);
        } else {
            let _ = writeln!(
                s,
                "- `{}`: configuration. Raptr sets `{}` on every start from the app's \
                 settings, so change those there; the rest is yours.",
                file.path,
                keys.join("`, `")
            );
        }
    }
    for addons in &recipe.addons {
        let folder = addons
            .folder
            .as_deref()
            .unwrap_or(addons.kind.default_folder());
        let _ = writeln!(s, "- `{folder}/`: {}.", addons.kind.plural().to_lowercase());
    }
    let _ = writeln!(
        s,
        "- Backups are kept outside this folder, in `{}` (and copied to any destinations \
         set up in the Backups tab).\n",
        paths.backups(id).display()
    );

    s.push_str("## Safe to edit\n\n");
    if minecraft {
        s.push_str(
            "- `server.properties` (except the keys above), `ops.json`, `whitelist.json`, \
             `banned-*.json`, and plugin/mod configs (`plugins/*/config.yml`, `config/`).\n",
        );
    }
    s.push_str(
        "- Config files apply on the next start: edit, then `restart`. Some games rewrite \
         their config on shutdown, so stop the server before editing.\n\n",
    );

    s.push_str("## Be careful\n\n");
    if minecraft {
        s.push_str("- Stop the server before touching world folders (`world/`, `world_nether/`, `world_the_end/`).\n");
    } else {
        s.push_str("- Stop the server before touching save or world files.\n");
    }
    s.push_str(
        "- Make a backup first (`backup_create`) before big changes. Restoring replaces every \
         file in this folder; to undo one mistake, restore just those files \
         (`backup_restore_files`).\n\
         - Deleting through Raptr moves files to its trash for 7 days; deleting with `rm` doesn't.\n\
         - Ask before deleting the server, restoring a backup or deleting files: those tools \
         need `\"confirm\": true`.\n",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_detects_edits() {
        let body = "# Hi\n\nText\n";
        let ours = format!("{body}{MARKER}{} -->\n", hash(body));
        assert!(is_ours_unchanged(&ours));
        assert!(!is_ours_unchanged(&ours.replace("Text", "Mine")));
        assert!(!is_ours_unchanged("# Hand written\n"));
    }
}

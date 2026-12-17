//! Giving AI coding tools Raptr's MCP server (`raptr mcp`): Claude Code,
//! Cursor, VS Code (Copilot), Windsurf, Zed, Codex and Gemini CLI, and T3 Code (which
//! runs Claude Code and Codex, so their setup covers it).
//!
//! Claude Code is set up with its own CLI. The rest by adding one entry, `raptr`, to
//! the tool's config file: parsed, merged, written atomically, with a one-time copy of
//! the original at `<file>.raptr-backup`. A file we can't parse (JSON with comments,
//! say) is never rewritten; the person gets the snippet to paste instead.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::tools::{self, Detected, home};
use crate::protocol::ToolGroup;
use crate::{Error, Result};

mod remove;
pub use remove::{
    EntryFile, EntryFormat, Removal, entry_files, remove_entry, remove_json_entry,
    remove_toml_entry, unregister_claude,
};

/// The name of our entry in every tool's config.
pub const NAME: &str = "raptr";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// `claude mcp add` (reads `~/.claude.json`).
    ClaudeCli,
    /// A JSON object under `container`; VS Code wants `"type": "stdio"` too.
    Json {
        container: &'static str,
        typed: bool,
    },
    /// `[mcp_servers.raptr]` in TOML (Codex).
    Toml,
    /// Nothing of its own to set up (T3 Code: its agents load their own configs).
    Derived,
}

/// One AI tool and whether it can use Raptr.
#[derive(Debug, Clone)]
pub struct AiTool {
    pub id: &'static str,
    pub name: &'static str,
    /// Found on this computer.
    pub installed: bool,
    /// Raptr is in its config already.
    pub registered: bool,
    /// Raptr is in its config, but with other arguments than `args` (other tool
    /// groups): setting it up again updates it.
    pub outdated: bool,
    /// The file we'd change, if it's set up through a file.
    pub config: Option<PathBuf>,
    /// What to paste (a terminal command, or the entry for the config file).
    pub snippet: String,
    /// SET UP can do it for the person.
    pub can_set_up: bool,
    /// A word on how it's set up, when it isn't the usual.
    pub note: Option<String>,
    /// The `raptr` arguments it gets (`mcp`, and `--tools …` for more tool groups).
    pub args: Vec<String>,
    format: Format,
}

/// The `raptr` command the tools run as `raptr mcp`: this process if it is `raptr`,
/// else the one shipped next to the app (in `Raptr.app/Contents/MacOS`, the install
/// folder, `/usr/bin`). Falls back to `raptr` on the `PATH`.
pub fn raptr_binary() -> PathBuf {
    let name = format!("raptr{}", std::env::consts::EXE_SUFFIX);
    let Ok(exe) = std::env::current_exe() else {
        return PathBuf::from(name);
    };
    if exe.file_name().is_some_and(|n| n == name.as_str()) {
        return exe;
    }
    exe.parent()
        .map(|dir| dir.join(&name))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// What to do when this copy of the app runs from somewhere temporary on macOS.
pub const MOVE_TO_APPLICATIONS: &str = "Move Raptr to Applications first, then open it from there \
     and set up again. Right now it runs from a temporary place that macOS removes later.";

/// The `raptr` path to give AI tools: one that's still there tomorrow.
///
/// - An AppImage runs from a mount that disappears when it closes, so its `raptr` is
///   copied to `<data folder>/bin/raptr` (refreshed when it changes) and that copy is
///   used. Next to it, `raptr-desktop` links to the AppImage, so `raptr mcp` can open
///   the app; and `~/.local/bin/raptr` links to the copy if there's no `raptr` there.
/// - On macOS, an app run from the download (App Translocation) or the mounted .dmg
///   has no lasting path: the person is asked to move it to Applications first.
pub fn binary_for_tools(data_root: &Path) -> Result<PathBuf> {
    let appimage = std::env::var_os("APPIMAGE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let local_bin = home().map(|h| h.join(".local/bin"));
    stable_binary(
        &raptr_binary(),
        appimage.as_deref(),
        data_root,
        local_bin.as_deref(),
    )
}

fn stable_binary(
    bin: &Path,
    appimage: Option<&Path>,
    data_root: &Path,
    local_bin: Option<&Path>,
) -> Result<PathBuf> {
    if cfg!(target_os = "macos") && is_temporary_mac_path(bin) {
        return Err(Error::Other(MOVE_TO_APPLICATIONS.into()));
    }
    let Some(appimage) = appimage.filter(|_| bin.is_absolute()) else {
        return Ok(bin.to_path_buf());
    };
    let dir = data_root.join("bin");
    let copy = dir.join(bin.file_name().unwrap_or("raptr".as_ref()));
    copy_if_changed(bin, &copy)
        .map_err(|e| Error::Other(format!("couldn't copy raptr to {}: {e}", copy.display())))?;
    #[cfg(unix)]
    {
        // Best effort: neither is needed for the AI tools to work.
        relink(appimage, &dir.join("raptr-desktop"));
        if let Some(local_bin) = local_bin.filter(|d| d.is_dir()) {
            let link = local_bin.join("raptr");
            if link.symlink_metadata().is_err() {
                let _ = std::os::unix::fs::symlink(&copy, link);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = (appimage, local_bin);
    Ok(copy)
}

/// Where macOS runs an app it hasn't let settle: a randomised read-only copy (App
/// Translocation, for an app opened straight from Downloads) or the mounted .dmg (whose
/// window has the `Applications` link to drag it onto).
fn is_temporary_mac_path(bin: &Path) -> bool {
    let text = bin.to_string_lossy();
    if text.contains("/AppTranslocation/") {
        return true;
    }
    let mut parts = bin.components().skip(1);
    match (parts.next(), parts.next()) {
        (Some(volumes), Some(volume)) if volumes.as_os_str() == "Volumes" => Path::new("/Volumes")
            .join(volume)
            .join("Applications")
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink()),
        _ => false,
    }
}

/// Copies `from` to `to` unless `to` already has the same bytes, through a temporary
/// file so a running copy is never half-written.
fn copy_if_changed(from: &Path, to: &Path) -> std::io::Result<()> {
    let new = std::fs::read(from)?;
    if std::fs::read(to).is_ok_and(|old| old == new) {
        return Ok(());
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = to.with_extension("new");
    std::fs::write(&tmp, &new)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, to)
}

/// Points the symlink `link` at `target`, replacing an older link.
#[cfg(unix)]
fn relink(target: &Path, link: &Path) {
    if std::fs::read_link(link).is_ok_and(|t| t == target) {
        return;
    }
    let _ = std::fs::remove_file(link);
    let _ = std::os::unix::fs::symlink(target, link);
}

/// `claude mcp add …` for this copy of the app, to paste into a terminal.
pub fn claude_command(app: &Path, args: &[String]) -> String {
    format!(
        "claude mcp add --scope user {NAME} -- \"{}\" {}",
        app.display(),
        args.join(" ")
    )
}

/// The `raptr` arguments for AI tools with the tool groups named in the settings
/// (`mcp_tools`); unknown names are skipped.
pub fn mcp_args(groups: &[String]) -> Vec<String> {
    let known = groups
        .iter()
        .map(String::as_str)
        .filter(|g| *g == "all" || ToolGroup::from_name(g).is_some());
    let groups = crate::protocol::parse_tool_groups(known).unwrap_or_default();
    crate::protocol::mcp_args(&groups)
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Where the AI tools keep their settings on this computer.
#[derive(Debug, Clone)]
pub struct ToolDirs {
    pub home: PathBuf,
    /// `$CODEX_HOME`, or `~/.codex`.
    pub codex_home: PathBuf,
    /// `$COPILOT_HOME`, or `~/.copilot` (VS Code's Copilot).
    pub copilot_home: PathBuf,
    /// The OS's per-user config folder (`~/Library/Application Support`, `%APPDATA%`,
    /// `~/.config`).
    pub config_dir: Option<PathBuf>,
    /// Zed's `settings.json`.
    pub zed_settings: Option<PathBuf>,
}

impl ToolDirs {
    /// This user's, from the environment.
    pub fn system() -> Self {
        let home = home().unwrap_or_default();
        let config_dir = if cfg!(target_os = "macos") {
            Some(home.join("Library/Application Support"))
        } else if cfg!(windows) {
            env_dir("APPDATA")
        } else {
            env_dir("XDG_CONFIG_HOME").or_else(|| Some(home.join(".config")))
        };
        let zed_settings = if cfg!(windows) {
            env_dir("APPDATA").map(|d| d.join("Zed/settings.json"))
        } else {
            // Zed uses ~/.config/zed on macOS too.
            env_dir("XDG_CONFIG_HOME")
                .filter(|_| cfg!(target_os = "linux"))
                .or_else(|| Some(home.join(".config")))
                .map(|d| d.join("zed/settings.json"))
        };
        ToolDirs {
            codex_home: env_dir("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            copilot_home: env_dir("COPILOT_HOME").unwrap_or_else(|| home.join(".copilot")),
            config_dir,
            zed_settings,
            home,
        }
    }

    /// Everything under `home`, laid out as on this OS, ignoring the environment (tests).
    pub fn under(home: &Path) -> Self {
        let config_dir = if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else if cfg!(windows) {
            home.join("AppData/Roaming")
        } else {
            home.join(".config")
        };
        let zed_settings = if cfg!(windows) {
            config_dir.join("Zed/settings.json")
        } else {
            home.join(".config/zed/settings.json")
        };
        ToolDirs {
            home: home.to_path_buf(),
            codex_home: home.join(".codex"),
            copilot_home: home.join(".copilot"),
            config_dir: Some(config_dir),
            zed_settings: Some(zed_settings),
        }
    }

    /// VS Code's profile `mcp.json` (written by `code --add-mcp`; older setups).
    fn vscode_profile_mcp(&self) -> Option<PathBuf> {
        self.config_dir
            .as_ref()
            .map(|d| d.join("Code/User/mcp.json"))
    }
}

/// The entry for a JSON config.
fn json_entry(app: &Path, typed: bool, args: &[String]) -> Value {
    let mut entry = Map::new();
    if typed {
        entry.insert("type".into(), json!("stdio"));
    }
    entry.insert("command".into(), json!(app.to_string_lossy()));
    entry.insert("args".into(), json!(args));
    Value::Object(entry)
}

fn toml_snippet(app: &Path, args: &[String]) -> String {
    let mut doc = toml_edit::DocumentMut::new();
    let mut table = toml_edit::Table::new();
    table["command"] = toml_edit::value(app.to_string_lossy().as_ref());
    let mut list = toml_edit::Array::new();
    for arg in args {
        list.push(arg.as_str());
    }
    table["args"] = toml_edit::value(list);
    let mut servers = toml_edit::Table::new();
    servers.set_implicit(true);
    servers.insert(NAME, toml_edit::Item::Table(table));
    doc.insert("mcp_servers", toml_edit::Item::Table(servers));
    doc.to_string()
}

fn snippet(format: Format, app: &Path, args: &[String]) -> String {
    match format {
        Format::ClaudeCli => claude_command(app, args),
        Format::Json { container, typed } => {
            let doc = json!({ container: { NAME: json_entry(app, typed, args) } });
            serde_json::to_string_pretty(&doc).unwrap_or_default()
        }
        Format::Toml => toml_snippet(app, args),
        Format::Derived => String::new(),
    }
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// A config to change: `None` if there's none yet. Any other failure (no permission,
/// not text) is an error, so a file Raptr can't read is never replaced.
fn read_for_edit(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", path)(e)),
    }
}

/// Every AI tool Raptr knows, and how each stands, set up to run `app` with `args`
/// ([`mcp_args`]). Reads a few small files and looks for commands: call it off the UI
/// thread.
pub fn statuses(found: &Detected, app: &Path, args: &[String]) -> Vec<AiTool> {
    let dirs = ToolDirs::system();
    let home = &dirs.home;
    let probe = tools::Probe::system();
    let editor = |id: &str| found.editors.iter().any(|e| e.id == id);
    let (codex_home, copilot_home) = (&dirs.codex_home, &dirs.copilot_home);

    // Each tool's `raptr` entry's arguments, if it has one.
    let claude_registered =
        read(&home.join(".claude.json")).and_then(|t| json_args(&t, "mcpServers", NAME));
    let codex_config = codex_home.join("config.toml");
    let codex_registered = read(&codex_config).and_then(|t| toml_args(&t, NAME));

    let json = |container, typed| Format::Json { container, typed };
    let mut list = vec![
        (
            "claude",
            "Claude Code",
            Format::ClaudeCli,
            None,
            found.assistant_path("claude").is_some(),
            claude_registered.clone(),
        ),
        (
            "cursor",
            "Cursor",
            json("mcpServers", false),
            Some(home.join(".cursor/mcp.json")),
            editor("cursor") || home.join(".cursor").is_dir(),
            None,
        ),
        (
            "vscode",
            "VS Code (Copilot)",
            json("mcpServers", true),
            Some(copilot_home.join("mcp-config.json")),
            editor("vscode") || copilot_home.is_dir(),
            dirs.vscode_profile_mcp()
                .and_then(|p| read(&p))
                .and_then(|t| json_args(&t, "servers", NAME)),
        ),
        (
            "windsurf",
            "Windsurf",
            json("mcpServers", false),
            Some(home.join(".codeium/windsurf/mcp_config.json")),
            editor("windsurf") || home.join(".codeium/windsurf").is_dir(),
            None,
        ),
        (
            "zed",
            "Zed",
            json("context_servers", false),
            dirs.zed_settings.clone(),
            editor("zed")
                || dirs
                    .zed_settings
                    .as_ref()
                    .and_then(|p| p.parent().map(Path::is_dir))
                    == Some(true),
            None,
        ),
        (
            "codex",
            "Codex CLI",
            Format::Toml,
            Some(codex_config),
            probe.command(&["codex"]).is_some() || codex_home.is_dir(),
            codex_registered.clone(),
        ),
        (
            "gemini",
            "Gemini CLI",
            json("mcpServers", false),
            Some(home.join(".gemini/settings.json")),
            probe.command(&["gemini"]).is_some() || home.join(".gemini").is_dir(),
            None,
        ),
        (
            "t3code",
            "T3 Code",
            Format::Derived,
            None,
            editor("t3code"),
            // Up to date when the one it uses is (Claude Code's first).
            match (&claude_registered, &codex_registered) {
                (Some(c), _) if c == args => Some(c.clone()),
                (_, Some(c)) if c == args => Some(c.clone()),
                (c, x) => c.clone().or_else(|| x.clone()),
            },
        ),
    ];
    // Tools set up through a JSON file: registered if our entry is there.
    for (_, _, format, config, _, registered) in &mut list {
        if let (Format::Json { container, .. }, Some(path), None) =
            (*format, config.as_ref(), registered.as_ref())
        {
            *registered = read(path).and_then(|t| json_args(&t, container, NAME));
        }
    }
    list.into_iter()
        .map(|(id, name, format, config, installed, registered)| AiTool {
            id,
            name,
            installed,
            outdated: registered.as_ref().is_some_and(|had| had != args),
            registered: registered.is_some(),
            args: args.to_vec(),
            snippet: snippet(format, app, args),
            can_set_up: match format {
                Format::ClaudeCli => found.assistant_path("claude").is_some(),
                Format::Derived => false,
                // Only a file we could merge into.
                _ => config.as_deref().is_some_and(|p| match read(p) {
                    None => true,
                    Some(t) => match format {
                        Format::Toml => t.parse::<toml_edit::DocumentMut>().is_ok(),
                        _ => serde_json::from_str::<Value>(&t).is_ok_and(|v| v.is_object()),
                    },
                }),
            },
            note: match id {
                "t3code" => Some("Uses your Claude Code and Codex setup."),
                "zed" => Some("Zed's settings often have comments; then add this by hand."),
                _ => None,
            }
            .map(str::to_string),
            config,
            format,
        })
        .collect()
}

/// Adds Raptr to `tool`. Returns what to tell the person.
pub fn set_up(tool: &AiTool, found: &Detected, app: &Path) -> Result<String> {
    match tool.format {
        Format::ClaudeCli => {
            let cli = found
                .assistant_path("claude")
                .ok_or_else(|| Error::Other("Claude Code isn't installed.".into()))?;
            register_claude(cli, app, &tool.args)?;
            Ok("Done. Start a new Claude Code session and ask it about your servers.".into())
        }
        Format::Derived => Err(Error::Other(
            "Set up Claude Code or Codex; T3 Code uses theirs.".into(),
        )),
        Format::Json { container, typed } => {
            let path = config_of(tool)?;
            let merged = merge_json(
                read_for_edit(&path)?.as_deref(),
                container,
                NAME,
                json_entry(app, typed, &tool.args),
            )
            .map_err(|e| couldnt(&path, e))?;
            write_config(&path, &merged)?;
            Ok(format!(
                "Added to {}. Restart {} to pick it up.",
                path.display(),
                tool.name
            ))
        }
        Format::Toml => {
            let path = config_of(tool)?;
            let merged = merge_toml(
                read_for_edit(&path)?.as_deref(),
                NAME,
                &app.to_string_lossy(),
                &tool.args,
            )
            .map_err(|e| couldnt(&path, e))?;
            write_config(&path, &merged)?;
            Ok(format!(
                "Added to {}. Start a new {} session.",
                path.display(),
                tool.name
            ))
        }
    }
}

fn config_of(tool: &AiTool) -> Result<PathBuf> {
    tool.config
        .clone()
        .ok_or_else(|| Error::Other(format!("couldn't find {}'s settings", tool.name)))
}

fn couldnt(path: &Path, why: String) -> Error {
    Error::Other(format!(
        "{} wasn't changed: {why}. Add the snippet by hand.",
        path.display()
    ))
}

/// Runs `claude mcp add --scope user raptr -- <app> <args>`, replacing an older entry.
pub fn register_claude(cli: &Path, app: &Path, args: &[String]) -> Result<()> {
    let _ = std::process::Command::new(cli)
        .args(["mcp", "remove", "--scope", "user", NAME])
        .output();
    let output = std::process::Command::new(cli)
        .args(["mcp", "add", "--scope", "user", NAME, "--"])
        .arg(app)
        .args(args)
        .output()
        .map_err(|e| Error::Other(format!("couldn't run Claude Code: {e}")))?;
    if output.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&output.stderr);
    let out = String::from_utf8_lossy(&output.stdout);
    Err(Error::Other(
        if err.trim().is_empty() { out } else { err }
            .trim()
            .to_string(),
    ))
}

// Merging ---------------------------------------------------------------------------

/// Sets `container.name = entry` in a JSON document, keeping everything else (and its
/// order). `None` or blank text starts a new document. Text that isn't a plain JSON
/// object (comments, trailing commas, an array) is refused.
pub fn merge_json(
    existing: Option<&str>,
    container: &str,
    name: &str,
    entry: Value,
) -> Result<String, String> {
    let mut doc = match existing.filter(|t| !t.trim().is_empty()) {
        None => Value::Object(Map::new()),
        Some(text) => {
            serde_json::from_str::<Value>(text).map_err(|e| format!("it isn't plain JSON ({e})"))?
        }
    };
    let root = doc
        .as_object_mut()
        .ok_or("it isn't a JSON object".to_string())?;
    let servers = root
        .entry(container)
        .or_insert_with(|| Value::Object(Map::new()));
    let servers = servers
        .as_object_mut()
        .ok_or(format!("\"{container}\" isn't an object"))?;
    servers.insert(name.to_string(), entry);
    let mut text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// Whether `container.name` is an object. Comments and trailing commas (JSONC, as in
/// Zed's and VS Code's settings) are fine here: this only reads.
pub fn json_has(text: &str, container: &str, name: &str) -> bool {
    serde_json::from_str::<Value>(&strip_jsonc(text)).is_ok_and(|v| v[container][name].is_object())
}

/// The arguments of `container.name`, if it's there (an entry without any has none).
/// JSONC is fine, as for [`json_has`].
pub fn json_args(text: &str, container: &str, name: &str) -> Option<Vec<String>> {
    let v = serde_json::from_str::<Value>(&strip_jsonc(text)).ok()?;
    let entry = v.get(container)?.get(name)?.as_object()?;
    Some(strings(entry.get("args")))
}

fn strings(list: Option<&Value>) -> Vec<String> {
    list.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Drops `//` and `/* */` comments and trailing commas, leaving strings alone.
fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(c) = chars.next() {
                    out.push(c);
                    match c {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            ']' | '}' => {
                let trimmed = out.trim_end().len();
                if out[..trimmed].ends_with(',') {
                    out.truncate(trimmed - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Sets `[mcp_servers.<name>]` in a TOML document, keeping its formatting and comments.
pub fn merge_toml(
    existing: Option<&str>,
    name: &str,
    command: &str,
    args: &[String],
) -> Result<String, String> {
    let mut doc = existing
        .unwrap_or("")
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("it isn't valid TOML ({})", e.message()))?;
    let servers = doc
        .entry("mcp_servers")
        .or_insert_with(|| {
            let mut t = toml_edit::Table::new();
            t.set_implicit(true);
            toml_edit::Item::Table(t)
        })
        .as_table_like_mut()
        .ok_or("mcp_servers isn't a table".to_string())?;
    let mut table = toml_edit::Table::new();
    table["command"] = toml_edit::value(command);
    let mut list = toml_edit::Array::new();
    for arg in args {
        list.push(arg.as_str());
    }
    table["args"] = toml_edit::value(list);
    servers.insert(name, toml_edit::Item::Table(table));
    Ok(doc.to_string())
}

pub fn toml_has(text: &str, name: &str) -> bool {
    text.parse::<toml_edit::DocumentMut>()
        .ok()
        .and_then(|doc| doc.get("mcp_servers")?.get(name).map(|e| e.is_table_like()))
        .unwrap_or(false)
}

/// The arguments of `[mcp_servers.<name>]`, if it's there.
pub fn toml_args(text: &str, name: &str) -> Option<Vec<String>> {
    let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
    let entry = doc.get("mcp_servers")?.get(name)?;
    if !entry.is_table_like() {
        return None;
    }
    Some(
        entry
            .get("args")
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// Writes another app's config: keeps a copy of the original the first time
/// (`<file>.raptr-backup`), then replaces the file atomically. A symlinked file
/// (dotfiles) is written where it points.
pub fn write_config(path: &Path, text: &str) -> Result<()> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
    }
    if path.is_file() {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".raptr-backup");
        let backup = path.with_file_name(name);
        if !backup.exists() {
            std::fs::copy(&path, &backup).map_err(Error::io("back up", &backup))?;
        }
    }
    // Its permissions stay as they were (a private config stays private).
    crate::storage::store::write_atomic_keeping_mode(&path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_an_appimage_the_binary_is_used_where_it_is() {
        let data = tempfile::tempdir().unwrap();
        let bin = Path::new("/opt/raptr/raptr");
        assert_eq!(stable_binary(bin, None, data.path(), None).unwrap(), bin);
        assert!(!data.path().join("bin").exists());
    }

    #[test]
    fn an_appimage_gets_a_lasting_copy_that_follows_updates() {
        let mount = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let bin = mount.path().join("raptr");
        let appimage = mount.path().join("Raptr.AppImage");
        std::fs::write(&bin, b"raptr 1").unwrap();
        std::fs::write(&appimage, b"appimage").unwrap();

        let local_bin = tempfile::tempdir().unwrap();
        let copy =
            stable_binary(&bin, Some(&appimage), data.path(), Some(local_bin.path())).unwrap();
        assert_eq!(copy, data.path().join("bin/raptr"));
        assert_eq!(std::fs::read(&copy).unwrap(), b"raptr 1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&copy).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "the copy runs");
            assert_eq!(
                std::fs::read_link(data.path().join("bin/raptr-desktop")).unwrap(),
                appimage
            );
            assert_eq!(
                std::fs::read_link(local_bin.path().join("raptr")).unwrap(),
                copy,
                "on the PATH too"
            );
        }

        // A newer AppImage: the copy is refreshed.
        std::fs::write(&bin, b"raptr 2").unwrap();
        stable_binary(&bin, Some(&appimage), data.path(), Some(local_bin.path())).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"raptr 2");

        // Someone else's raptr in ~/.local/bin is left alone.
        let theirs = tempfile::tempdir().unwrap();
        std::fs::write(theirs.path().join("raptr"), b"theirs").unwrap();
        stable_binary(&bin, Some(&appimage), data.path(), Some(theirs.path())).unwrap();
        assert_eq!(
            std::fs::read(theirs.path().join("raptr")).unwrap(),
            b"theirs"
        );
    }

    #[test]
    fn macos_temporary_places_are_recognised() {
        assert!(is_temporary_mac_path(Path::new(
            "/private/var/folders/x/T/AppTranslocation/ABC/d/Raptr.app/Contents/MacOS/raptr"
        )));
        assert!(!is_temporary_mac_path(Path::new(
            "/Applications/Raptr.app/Contents/MacOS/raptr"
        )));
        assert!(!is_temporary_mac_path(Path::new(
            "/Volumes/no-such-raptr-volume/Raptr.app/Contents/MacOS/raptr"
        )));
    }

    fn entry() -> Value {
        json_entry(Path::new("/Apps/Raptr"), false, &mcp_args(&[]))
    }

    #[test]
    fn json_merge_keeps_other_keys_and_order() {
        let existing = r#"{
  "theme": "dark",
  "mcpServers": {
    "other": { "command": "x" }
  },
  "z": 1
}"#;
        let merged = merge_json(Some(existing), "mcpServers", NAME, entry()).unwrap();
        let v: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["z"], 1);
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["raptr"]["command"], "/Apps/Raptr");
        assert_eq!(v["mcpServers"]["raptr"]["args"], json!(["mcp"]));
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["theme", "mcpServers", "z"]);
        assert!(json_has(&merged, "mcpServers", NAME));
        // Again: replaced, not duplicated.
        let again = merge_json(Some(&merged), "mcpServers", NAME, entry()).unwrap();
        assert_eq!(again, merged);
    }

    #[test]
    fn json_merge_starts_new_files_and_refuses_what_it_cannot_parse() {
        let new = merge_json(None, "context_servers", NAME, entry()).unwrap();
        assert!(json_has(&new, "context_servers", NAME));
        assert!(merge_json(Some("  \n"), "mcpServers", NAME, entry()).is_ok());
        let commented = "// Zed settings\n{\n  \"theme\": \"One Dark\",\n}\n";
        assert!(merge_json(Some(commented), "context_servers", NAME, entry()).is_err());
        assert!(merge_json(Some("[1, 2]"), "mcpServers", NAME, entry()).is_err());
        assert!(merge_json(Some(r#"{"mcpServers": 3}"#), "mcpServers", NAME, entry()).is_err());
    }

    #[test]
    fn jsonc_is_read_for_status() {
        let text = r#"// comment
{
  /* block */ "url": "http://a//b", // not a comment inside a string
  "context_servers": {
    "raptr": { "command": "/x", "args": ["mcp",], },
  },
}"#;
        assert!(json_has(text, "context_servers", NAME));
        assert!(!json_has(text, "context_servers", "other"));
        assert!(strip_jsonc(text).contains("http://a//b"));
    }

    #[test]
    fn toml_merge_keeps_formatting() {
        let existing =
            "# my codex config\nmodel = \"o4\"  # fast\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let merged = merge_toml(Some(existing), NAME, "/Apps/Raptr", &mcp_args(&[])).unwrap();
        assert!(merged.starts_with(existing), "{merged}");
        assert!(
            merged.contains("[mcp_servers.raptr]\ncommand = \"/Apps/Raptr\"\nargs = [\"mcp\"]")
        );
        assert!(toml_has(&merged, NAME));
        assert!(toml_has(&merged, "other"));
        let again = merge_toml(Some(&merged), NAME, "/Apps/Raptr", &mcp_args(&[])).unwrap();
        assert_eq!(again.matches("[mcp_servers.raptr]").count(), 1);

        let fresh = merge_toml(None, NAME, "/a", &mcp_args(&[])).unwrap();
        assert_eq!(
            fresh,
            "[mcp_servers.raptr]\ncommand = \"/a\"\nargs = [\"mcp\"]\n"
        );
        assert_eq!(fresh, toml_snippet(Path::new("/a"), &mcp_args(&[])));
        assert!(merge_toml(Some("model = [oops"), NAME, "/a", &mcp_args(&[])).is_err());
        assert!(merge_toml(Some("mcp_servers = 1"), NAME, "/a", &mcp_args(&[])).is_err());
    }

    #[test]
    fn writing_keeps_one_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/mcp.json");
        write_config(&path, "{}\n").unwrap();
        // A new file: nothing to back up.
        assert!(!dir.path().join("cfg/mcp.json.raptr-backup").exists());
        write_config(&path, "{\"a\":1}\n").unwrap();
        write_config(&path, "{\"a\":2}\n").unwrap();
        let backup = std::fs::read_to_string(dir.path().join("cfg/mcp.json.raptr-backup")).unwrap();
        assert_eq!(backup, "{}\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":2}\n");
    }

    #[cfg(unix)]
    #[test]
    fn writing_keeps_a_private_config_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "model = \"x\"\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_config(&path, "model = \"y\"\n").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_config_that_cant_be_read_isnt_replaced() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_for_edit(&dir.path().join("none.json")).unwrap(), None);
        // A folder where the file should be can't be read as one.
        assert!(read_for_edit(dir.path()).is_err());
    }

    #[test]
    fn snippets() {
        let app = Path::new("/Apps/Raptr");
        let vscode: Value = serde_json::from_str(&snippet(
            Format::Json {
                container: "mcpServers",
                typed: true,
            },
            app,
            &mcp_args(&[]),
        ))
        .unwrap();
        assert_eq!(vscode["mcpServers"]["raptr"]["type"], "stdio");
        assert_eq!(
            claude_command(app, &mcp_args(&[])),
            "claude mcp add --scope user raptr -- \"/Apps/Raptr\" mcp"
        );
        let more = mcp_args(&["databases".into(), "nope".into()]);
        assert_eq!(
            claude_command(app, &more),
            "claude mcp add --scope user raptr -- \"/Apps/Raptr\" mcp --tools core,databases"
        );
        assert_eq!(mcp_args(&["all".into()]), ["mcp", "--tools", "all"]);
    }

    /// An entry set up with other tool groups reads as there, with its own arguments,
    /// so the app can offer to update it.
    #[test]
    fn set_up_arguments_are_read_back() {
        let more = mcp_args(&["network".into()]);
        let json = merge_json(
            None,
            "mcpServers",
            NAME,
            json_entry(Path::new("/a"), false, &more),
        )
        .unwrap();
        assert_eq!(json_args(&json, "mcpServers", NAME), Some(more.clone()));
        assert_eq!(json_args(&json, "mcpServers", "other"), None);
        let toml = merge_toml(None, NAME, "/a", &more).unwrap();
        assert_eq!(toml_args(&toml, NAME), Some(more));
        assert_eq!(toml_args("model = 1", NAME), None);
        assert_eq!(
            json_args(
                r#"{"mcpServers":{"raptr":{"command":"x"}}}"#,
                "mcpServers",
                NAME
            ),
            Some(vec![])
        );
    }
}

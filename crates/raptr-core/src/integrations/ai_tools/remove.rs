//! Taking Raptr out of the AI tools again (uninstalling): the `raptr` entry goes from
//! each tool's config and nothing else in the file changes. JSON is edited as text, so
//! comments, order and spacing stay as they were (Zed's and VS Code's settings often
//! have comments), and the result is checked to be the old document minus the entry.
//! An entry called `raptr` that runs some other program is left alone.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{NAME, ToolDirs, strip_jsonc};
use crate::{Error, Result};

/// How a config file holds its MCP servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryFormat {
    /// An object of servers under `container`.
    Json { container: &'static str },
    /// `[mcp_servers.<name>]` (Codex).
    Toml,
}

/// A config file Raptr may have put its entry in.
#[derive(Debug, Clone)]
pub struct EntryFile {
    pub tool: &'static str,
    pub path: PathBuf,
    pub format: EntryFormat,
}

/// Every config file Raptr's AI tool setup writes to (and the older VS Code profile file
/// `code --add-mcp` wrote). T3 Code has none of its own.
pub fn entry_files(dirs: &ToolDirs) -> Vec<EntryFile> {
    let json = |tool, path: PathBuf, container| EntryFile {
        tool,
        path,
        format: EntryFormat::Json { container },
    };
    let mut list = vec![
        json("Claude Code", dirs.home.join(".claude.json"), "mcpServers"),
        json("Cursor", dirs.home.join(".cursor/mcp.json"), "mcpServers"),
        json(
            "VS Code (Copilot)",
            dirs.copilot_home.join("mcp-config.json"),
            "mcpServers",
        ),
        json(
            "Windsurf",
            dirs.home.join(".codeium/windsurf/mcp_config.json"),
            "mcpServers",
        ),
        json(
            "Gemini CLI",
            dirs.home.join(".gemini/settings.json"),
            "mcpServers",
        ),
        EntryFile {
            tool: "Codex CLI",
            path: dirs.codex_home.join("config.toml"),
            format: EntryFormat::Toml,
        },
    ];
    if let Some(path) = dirs.vscode_profile_mcp() {
        list.push(json("VS Code", path, "servers"));
    }
    if let Some(path) = &dirs.zed_settings {
        list.push(json("Zed", path.clone(), "context_servers"));
    }
    list
}

/// What happened to an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// There was none.
    Absent,
    Removed,
    /// An entry called `raptr` runs something else (the command): left alone.
    NotOurs(String),
}

impl EntryFile {
    /// Whether Raptr's entry is in the file (one that runs a `raptr`).
    pub fn has_ours(&self) -> bool {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| command_of(&text, self.format))
            .is_some_and(|command| command.as_deref().is_some_and(is_raptr))
    }
}

/// Takes Raptr's entry out of `file`, writing it back atomically (its permissions kept,
/// through a symlink to where it points). A file that can't be read or edited cleanly
/// is left as it was, with an error that says so.
pub fn remove_entry(file: &EntryFile) -> Result<Removal> {
    let text = match std::fs::read_to_string(&file.path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Removal::Absent),
        Err(e) => return Err(Error::io("read", &file.path)(e)),
    };
    match command_of(&text, file.format) {
        None => return Ok(Removal::Absent),
        Some(command) => {
            let command = command.unwrap_or_default();
            if !is_raptr(&command) {
                return Ok(Removal::NotOurs(command));
            }
        }
    }
    let edited = match file.format {
        EntryFormat::Json { container } => remove_json_entry(&text, container, NAME),
        EntryFormat::Toml => remove_toml_entry(&text, NAME),
    }
    .map_err(|why| {
        Error::Other(format!(
            "{} wasn't changed: {why}. Remove the \"{NAME}\" entry by hand.",
            file.path.display()
        ))
    })?;
    let Some(edited) = edited else {
        return Ok(Removal::Absent);
    };
    let path = std::fs::canonicalize(&file.path).unwrap_or_else(|_| file.path.clone());
    crate::storage::store::write_atomic_keeping_mode(&path, edited.as_bytes())?;
    Ok(Removal::Removed)
}

/// Runs `claude mcp remove --scope user raptr` (Claude Code's own way, so a running
/// Claude Code doesn't write the entry back).
pub fn unregister_claude(cli: &Path) -> bool {
    std::process::Command::new(cli)
        .args(["mcp", "remove", "--scope", "user", NAME])
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The command of the `raptr` entry: `None` when there's no entry, `Some(None)` when it
/// has no command.
fn command_of(text: &str, format: EntryFormat) -> Option<Option<String>> {
    match format {
        EntryFormat::Json { container } => {
            let doc = serde_json::from_str::<Value>(&strip_jsonc(text)).ok()?;
            let entry = doc.get(container)?.get(NAME)?;
            Some(entry["command"].as_str().map(str::to_string))
        }
        EntryFormat::Toml => {
            let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
            let entry = doc.get("mcp_servers")?.get(NAME)?;
            Some(
                entry
                    .get("command")
                    .and_then(|c| c.as_str())
                    .map(str::to_string),
            )
        }
    }
}

/// Whether `command` is a `raptr` program (`raptr`, `raptr.exe`, any folder, either
/// kind of slash).
fn is_raptr(command: &str) -> bool {
    let name = command
        .trim_matches('"')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let stem = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .unwrap_or(&name);
    stem.starts_with("raptr")
}

/// `text` without `container.name`, everything else byte for byte (comments, trailing
/// commas and all). `Ok(None)` when there's no such entry.
pub fn remove_json_entry(
    text: &str,
    container: &str,
    name: &str,
) -> std::result::Result<Option<String>, String> {
    let parse = |t: &str| {
        serde_json::from_str::<Value>(&strip_jsonc(t)).map_err(|e| format!("it isn't JSON ({e})"))
    };
    let mut want = parse(text)?;
    let had = want
        .get_mut(container)
        .and_then(Value::as_object_mut)
        .and_then(|servers| servers.remove(name))
        .is_some();
    if !had {
        return Ok(None);
    }
    let mut out = text.to_string();
    // The same name twice is one entry to JSON: take out each.
    for _ in 0..8 {
        match find_member(&out, container, name)? {
            Some(span) => out = splice(&out, &span),
            None => break,
        }
    }
    if parse(&out)? != want {
        return Err("the entry couldn't be taken out cleanly".into());
    }
    Ok(Some(out))
}

/// `text` without `[mcp_servers.<name>]`, keeping the rest's formatting and comments.
pub fn remove_toml_entry(text: &str, name: &str) -> std::result::Result<Option<String>, String> {
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("it isn't valid TOML ({})", e.message()))?;
    let Some(servers) = doc
        .get_mut("mcp_servers")
        .and_then(|s| s.as_table_like_mut())
    else {
        return Ok(None);
    };
    if servers.remove(name).is_none() {
        return Ok(None);
    }
    Ok(Some(doc.to_string()))
}

/// Where a member is in the text: its key to the end of its value, and the commas on
/// either side.
#[derive(Debug)]
struct Span {
    start: usize,
    end: usize,
    next_comma: Option<usize>,
    prev_comma: Option<usize>,
}

/// Cuts the member out with one of its commas; a member on lines of its own takes its
/// lines with it.
fn splice(text: &str, span: &Span) -> String {
    let (mut from, mut to) = match (span.next_comma, span.prev_comma) {
        (Some(comma), _) => (span.start, comma + 1),
        (None, Some(comma)) => (comma, span.end),
        (None, None) => (span.start, span.end),
    };
    if span.next_comma.is_some() {
        // And the space after the comma.
        to += text[to..].len() - text[to..].trim_start_matches([' ', '\t']).len();
    }
    let line_start = text[..from].rfind('\n').map_or(0, |n| n + 1);
    let line_end = text[to..].find('\n').map_or(text.len(), |n| to + n);
    if text[line_start..from].trim().is_empty() && text[to..line_end].trim().is_empty() {
        from = line_start;
        to = (line_end + 1).min(text.len());
    }
    format!("{}{}", &text[..from], &text[to..])
}

/// Finds `container.name` in a JSON (or JSONC) object.
fn find_member(
    text: &str,
    container: &str,
    name: &str,
) -> std::result::Result<Option<Span>, String> {
    let mut s = Scanner {
        text,
        bytes: text.as_bytes(),
        at: 0,
    };
    s.skip();
    s.expect(b'{')?;
    loop {
        s.skip();
        if s.peek() == Some(b'}') {
            return Ok(None);
        }
        let key = s.string()?;
        s.skip();
        s.expect(b':')?;
        s.skip();
        if key == container && s.peek() == Some(b'{') {
            if let Some(span) = find_in(&mut s, name)? {
                return Ok(Some(span));
            }
        } else {
            s.value()?;
        }
        s.skip();
        match s.peek() {
            Some(b',') => s.at += 1,
            Some(b'}') => return Ok(None),
            _ => return Err(s.unexpected()),
        }
    }
}

/// In the object the scanner is at: `name`'s span, or `None` (past the object).
fn find_in(s: &mut Scanner<'_>, name: &str) -> std::result::Result<Option<Span>, String> {
    s.expect(b'{')?;
    let mut prev_comma = None;
    loop {
        s.skip();
        if s.peek() == Some(b'}') {
            s.at += 1;
            return Ok(None);
        }
        let start = s.at;
        let key = s.string()?;
        s.skip();
        s.expect(b':')?;
        s.skip();
        s.value()?;
        let end = s.at;
        s.skip();
        let next = s.peek();
        if key == name {
            return Ok(Some(Span {
                start,
                end,
                next_comma: (next == Some(b',')).then_some(s.at),
                prev_comma,
            }));
        }
        match next {
            Some(b',') => {
                prev_comma = Some(s.at);
                s.at += 1;
            }
            Some(b'}') => {
                s.at += 1;
                return Ok(None);
            }
            _ => return Err(s.unexpected()),
        }
    }
}

/// Just enough of a JSONC reader to find where things are.
struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn unexpected(&self) -> String {
        format!("it isn't JSON (at byte {})", self.at)
    }

    fn expect(&mut self, byte: u8) -> std::result::Result<(), String> {
        if self.peek() == Some(byte) {
            self.at += 1;
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    /// Past whitespace and comments.
    fn skip(&mut self) {
        loop {
            match (self.peek(), self.bytes.get(self.at + 1)) {
                (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => self.at += 1,
                (Some(b'/'), Some(b'/')) => {
                    while self.peek().is_some_and(|b| b != b'\n') {
                        self.at += 1;
                    }
                }
                (Some(b'/'), Some(b'*')) => {
                    self.at += 2;
                    while self.at < self.bytes.len() && !self.bytes[self.at..].starts_with(b"*/") {
                        self.at += 1;
                    }
                    self.at = (self.at + 2).min(self.bytes.len());
                }
                _ => return,
            }
        }
    }

    fn string(&mut self) -> std::result::Result<String, String> {
        let start = self.at;
        self.expect(b'"')?;
        loop {
            match self.peek() {
                None => return Err(self.unexpected()),
                Some(b'\\') => self.at += 2,
                Some(b'"') => {
                    self.at += 1;
                    break;
                }
                Some(_) => self.at += 1,
            }
        }
        let raw = self
            .text
            .get(start..self.at)
            .ok_or_else(|| self.unexpected())?;
        serde_json::from_str(raw).map_err(|e| format!("it isn't JSON ({e})"))
    }

    fn value(&mut self) -> std::result::Result<(), String> {
        match self.peek() {
            Some(b'"') => self.string().map(drop),
            Some(open @ (b'{' | b'[')) => {
                let close = if open == b'{' { b'}' } else { b']' };
                self.at += 1;
                loop {
                    self.skip();
                    if self.peek() == Some(close) {
                        self.at += 1;
                        return Ok(());
                    }
                    if open == b'{' {
                        self.string()?;
                        self.skip();
                        self.expect(b':')?;
                        self.skip();
                    }
                    self.value()?;
                    self.skip();
                    match self.peek() {
                        Some(b',') => self.at += 1,
                        Some(b) if b == close => {}
                        _ => return Err(self.unexpected()),
                    }
                }
            }
            Some(_) => {
                let start = self.at;
                while self.peek().is_some_and(|b| !b",}] \t\r\n/".contains(&b)) {
                    self.at += 1;
                }
                if self.at == start {
                    return Err(self.unexpected());
                }
                Ok(())
            }
            None => Err(self.unexpected()),
        }
    }
}

#[cfg(test)]
mod tests;

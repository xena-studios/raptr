//! The person's own editors and terminals: which are installed, and opening a server's
//! folder (or one file) in them.
//!
//! Two tables in `table.rs`, `EDITORS` and `TERMINALS`, say where each tool lives per
//! OS and how it takes a path. Detection looks on PATH, in the usual install folders, in app bundles
//! (macOS) and flatpak exports (Linux); it's cached and slow enough (many `stat`s) to
//! keep off the UI thread. Building a command is a pure function returning a [`Cmd`],
//! so the per-terminal flags are tested without opening anything.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::{Error, Result};

/// How an editor takes a line number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Line {
    None,
    /// `code -g file:12`
    Goto,
    /// `zed file:12`
    Colon,
    /// `vim +12 file`
    Plus,
    /// `idea --line 12 file`
    Idea,
}

/// How a terminal opens in a folder and runs a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flavor {
    MacTerminal,
    ITerm,
    Warp,
    Ghostty,
    WezTerm,
    Kitty,
    Alacritty,
    Gnome,
    Konsole,
    Xfce,
    Foot,
    /// `x-terminal-emulator -e …` (Debian's alternative), xterm and the like.
    XTerm,
    WindowsTerminal,
    PowerShell,
    Cmd,
}

mod table;
#[cfg(test)]
mod tests;

use table::{Def, EDITORS, LOCAL, PROGRAMS, TERMINALS};

/// How a found tool is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// A program that takes paths as arguments.
    Program(PathBuf),
    /// A macOS app bundle, opened with `open -a`.
    MacApp(PathBuf),
}

/// One editor or terminal on this computer.
#[derive(Debug, Clone)]
pub struct Found {
    pub id: &'static str,
    pub name: &'static str,
    pub launch: Launch,
    def: &'static Def,
}

impl Found {
    /// Runs inside a terminal (Neovim, Vim, Helix, nano).
    pub fn in_terminal(&self) -> bool {
        self.def.in_terminal
    }

    /// Opens folders only (T3 Code).
    pub fn folder_only(&self) -> bool {
        self.def.folder_only
    }

    /// Picked by "automatic": a GUI editor that opens files too.
    fn automatic(&self) -> bool {
        !self.def.in_terminal && !self.def.folder_only
    }
}

/// An AI coding assistant that runs in a terminal: what "Ask AI" (a crash handed over
/// with its log) and "<assistant> here" open.
#[derive(Debug, PartialEq, Eq)]
pub struct Assistant {
    pub id: &'static str,
    pub name: &'static str,
    /// The command it's installed as.
    command: &'static str,
    /// What comes before the first prompt to keep the session open after it
    /// (`gemini -i "…"`); `None` when the prompt is simply the first argument.
    prompt_flag: Option<&'static str>,
}

/// Every assistant Raptr can open, in the order "automatic" tries them.
pub static ASSISTANTS: &[Assistant] = &[
    Assistant {
        id: "claude",
        name: "Claude Code",
        command: "claude",
        prompt_flag: None,
    },
    Assistant {
        id: "codex",
        name: "Codex",
        command: "codex",
        prompt_flag: None,
    },
    Assistant {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        prompt_flag: Some("-i"),
    },
];

/// An assistant that's installed, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundAssistant {
    pub id: &'static str,
    pub name: &'static str,
    pub path: PathBuf,
    def: &'static Assistant,
}

impl FoundAssistant {
    /// The command line that starts it with `prompt` as the first message.
    fn with_prompt(&self, prompt: &str) -> Vec<String> {
        let mut run = vec![text(&self.path)];
        run.extend(self.def.prompt_flag.map(str::to_string));
        run.push(prompt.to_string());
        run
    }
}

/// What's installed. Cheap to clone (behind an `Arc`).
#[derive(Debug, Clone, Default)]
pub struct Detected {
    pub editors: Vec<Found>,
    pub terminals: Vec<Found>,
    /// AI assistants with a terminal CLI (Claude Code, Codex, Gemini CLI), in
    /// [`ASSISTANTS`] order.
    pub assistants: Vec<FoundAssistant>,
}

impl Detected {
    /// The assistant to use: `preferred` if it's installed, else the first one found.
    pub fn assistant(&self, preferred: Option<&str>) -> Option<&FoundAssistant> {
        preferred
            .and_then(|id| self.assistants.iter().find(|a| a.id == id))
            .or_else(|| self.assistants.first())
    }

    /// Where assistant `id` is installed, if it is.
    pub fn assistant_path(&self, id: &str) -> Option<&Path> {
        self.assistants
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.path.as_path())
    }

    /// The editor to use: `preferred` if it's installed, else the first GUI editor.
    pub fn editor(&self, preferred: Option<&str>) -> Option<&Found> {
        pick(&self.editors, preferred, Found::automatic)
    }

    /// The terminal to use: `preferred` if it's installed, else the first one found.
    pub fn terminal(&self, preferred: Option<&str>) -> Option<&Found> {
        pick(&self.terminals, preferred, |_| true)
    }

    /// The editors to list: the preferred one first, then the rest.
    pub fn editors_preferred_first(&self, preferred: Option<&str>) -> Vec<&Found> {
        let first = self.editor(preferred);
        first
            .into_iter()
            .chain(
                self.editors
                    .iter()
                    .filter(|e| Some(e.id) != first.map(|f| f.id)),
            )
            .collect()
    }
}

fn pick<'a>(
    found: &'a [Found],
    preferred: Option<&str>,
    automatic: impl Fn(&Found) -> bool,
) -> Option<&'a Found> {
    preferred
        .and_then(|id| found.iter().find(|f| f.id == id))
        .or_else(|| found.iter().find(|f| automatic(f)))
}

/// Every editor and terminal Raptr knows, as (id, name), for settings and `--help`.
pub fn known_editors() -> impl Iterator<Item = (&'static str, &'static str)> {
    EDITORS.iter().map(|d| (d.id, d.name))
}

pub fn known_terminals() -> impl Iterator<Item = (&'static str, &'static str)> {
    TERMINALS.iter().map(|d| (d.id, d.name))
}

// Detection -------------------------------------------------------------------------

/// Where to look. Built from the environment by [`Probe::system`]; tests make their own.
#[derive(Debug, Default)]
pub(crate) struct Probe {
    /// Folders holding commands (PATH and the usual extras).
    pub dirs: Vec<PathBuf>,
    /// Folders holding `.app` bundles (macOS).
    pub mac_app_dirs: Vec<PathBuf>,
    /// Environment variables for the Windows install paths.
    pub win_env: Vec<(&'static str, PathBuf)>,
    /// Flatpak `exports/bin` folders (Linux).
    pub flatpak_dirs: Vec<PathBuf>,
    /// Executable suffixes to try (`.exe`, `.cmd` on Windows).
    pub suffixes: Vec<&'static str>,
}

pub(crate) fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

impl Probe {
    pub fn system() -> Self {
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        let home = home();
        // Apps opened from the Dock, Finder or Start menu don't get the shell's PATH.
        if let Some(home) = &home {
            for dir in [
                ".local/bin",
                ".cargo/bin",
                "bin",
                ".claude/local",
                ".npm-global/bin",
                ".bun/bin",
                ".volta/bin",
            ] {
                dirs.push(home.join(dir));
            }
            let toolbox = if cfg!(target_os = "macos") {
                "Library/Application Support/JetBrains/Toolbox/scripts"
            } else if cfg!(windows) {
                "AppData/Local/JetBrains/Toolbox/scripts"
            } else {
                ".local/share/JetBrains/Toolbox/scripts"
            };
            dirs.push(home.join(toolbox));
            if cfg!(windows) {
                dirs.push(home.join("AppData/Roaming/npm"));
            }
        }
        if !cfg!(windows) {
            dirs.extend(
                [
                    "/opt/homebrew/bin",
                    "/usr/local/bin",
                    "/usr/bin",
                    "/bin",
                    "/snap/bin",
                ]
                .map(PathBuf::from),
            );
        }
        let mut mac_app_dirs = Vec::new();
        if cfg!(target_os = "macos") {
            mac_app_dirs.extend(
                [
                    "/Applications",
                    "/System/Applications/Utilities",
                    "/Applications/Utilities",
                ]
                .map(PathBuf::from),
            );
            if let Some(home) = &home {
                mac_app_dirs.push(home.join("Applications"));
            }
        }
        let win_env = if cfg!(windows) {
            [LOCAL, PROGRAMS, "SystemRoot"]
                .into_iter()
                .filter_map(|k| std::env::var_os(k).map(|v| (k, PathBuf::from(v))))
                .collect()
        } else {
            Vec::new()
        };
        let mut flatpak_dirs = Vec::new();
        if cfg!(target_os = "linux") {
            flatpak_dirs.push(PathBuf::from("/var/lib/flatpak/exports/bin"));
            if let Some(home) = &home {
                flatpak_dirs.push(home.join(".local/share/flatpak/exports/bin"));
            }
        }
        Self {
            dirs,
            mac_app_dirs,
            win_env,
            flatpak_dirs,
            suffixes: if cfg!(windows) {
                vec![".exe", ".cmd", ".bat"]
            } else {
                vec![""]
            },
        }
    }

    /// The first `name` (with a suffix) in the command folders.
    pub fn command(&self, names: &[&str]) -> Option<PathBuf> {
        self.dirs.iter().find_map(|dir| {
            names.iter().find_map(|name| {
                self.suffixes
                    .iter()
                    .map(|s| dir.join(format!("{name}{s}")))
                    .find(|p| p.is_file())
            })
        })
    }

    fn find(&self, def: &'static Def) -> Option<Launch> {
        if let Some(path) = self.command(def.cli) {
            return Some(Launch::Program(path));
        }
        for app in def.mac_apps {
            for dir in &self.mac_app_dirs {
                let bundle = dir.join(format!("{app}.app"));
                if !bundle.is_dir() {
                    continue;
                }
                return Some(match def.mac_bundle_cli.map(|c| bundle.join(c)) {
                    Some(cli) if cli.is_file() => Launch::Program(cli),
                    _ => Launch::MacApp(bundle),
                });
            }
        }
        for (var, rel) in def.win {
            if let Some((_, base)) = self.win_env.iter().find(|(k, _)| k == var) {
                let path = base.join(rel);
                if path.is_file() {
                    return Some(Launch::Program(path));
                }
            }
        }
        let id = def.flatpak?;
        self.flatpak_dirs
            .iter()
            .map(|d| d.join(id))
            .find(|p| p.is_file())
            .map(Launch::Program)
    }

    pub fn detect(&self) -> Detected {
        let found = |table: &'static [Def]| {
            table
                .iter()
                .filter_map(|def| {
                    Some(Found {
                        id: def.id,
                        name: def.name,
                        launch: self.find(def)?,
                        def,
                    })
                })
                .collect()
        };
        Detected {
            editors: found(EDITORS),
            terminals: found(TERMINALS),
            assistants: ASSISTANTS
                .iter()
                .filter_map(|def| {
                    Some(FoundAssistant {
                        id: def.id,
                        name: def.name,
                        path: self.command(&[def.command])?,
                        def,
                    })
                })
                .collect(),
        }
    }
}

static CACHE: Mutex<Option<Arc<Detected>>> = Mutex::new(None);

/// What's installed, detecting it the first time. Blocks: call it off the UI thread.
pub fn detected() -> Arc<Detected> {
    if let Some(d) = cached() {
        return d;
    }
    redetect()
}

/// What's installed, if it's been detected already.
pub fn cached() -> Option<Arc<Detected>> {
    CACHE.lock().ok()?.clone()
}

/// Looks again (after the person installs something). Blocks.
pub fn redetect() -> Arc<Detected> {
    let found = Arc::new(Probe::system().detect());
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some(found.clone());
    }
    found
}

// Commands --------------------------------------------------------------------------

/// A program to start, built without starting it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Windows: give it a console window of its own (shells).
    pub new_console: bool,
}

impl Cmd {
    fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            cwd: None,
            new_console: false,
        }
    }

    fn in_dir(mut self, dir: &Path) -> Self {
        self.cwd = Some(dir.to_path_buf());
        self
    }

    /// Starts it and lets it run on its own.
    pub fn spawn(&self) -> Result<()> {
        use std::process::{Command, Stdio};
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(dir) = &self.cwd {
            command.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(if self.new_console {
                CREATE_NEW_CONSOLE
            } else {
                CREATE_NO_WINDOW
            });
        }
        let mut child = command
            .spawn()
            .map_err(|e| Error::Other(format!("couldn't start {}: {e}", self.program)))?;
        // Reap it when it exits (most return at once, handing off to the real app).
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn program_of(launch: &Launch) -> String {
    match launch {
        Launch::Program(p) | Launch::MacApp(p) => text(p),
    }
}

/// Quotes one word for a POSIX shell.
pub fn sh_quote(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=+@%,".contains(c));
    if safe {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Quotes one word for PowerShell (single quotes; a quote is doubled). PowerShell
/// also takes the curly quotes U+2018 to U+201B as single quotes, so they're doubled too.
fn ps_quote(word: &str) -> String {
    let mut out = String::with_capacity(word.len() + 2);
    out.push('\'');
    for c in word.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// `& 'word' 'word' …`: runs a program with these arguments in PowerShell.
fn ps_call(run: &[String]) -> String {
    let words: Vec<String> = run.iter().map(|w| ps_quote(w)).collect();
    format!("& {}", words.join(" "))
}

/// Runs a PowerShell script given as `-EncodedCommand` (base64 of its UTF-16LE text):
/// letters, digits, `+`, `/` and `=` only, which no shell or terminal changes.
fn powershell_encoded(script: &str) -> Vec<String> {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                encoded.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                encoded.push('=');
            }
        }
    }
    vec![
        "powershell.exe".into(),
        "-NoProfile".into(),
        "-EncodedCommand".into(),
        encoded,
    ]
}

/// A word cmd.exe passes on as it is, needing no quotes.
fn cmd_safe(word: &str) -> bool {
    !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || r"-_.:\/+=,@".contains(c))
}

/// Windows: an assistant started with the prompt in `prompt_file`, which it reads and
/// then deletes. Consoles there re-read command lines (cmd.exe runs `&` and `|`;
/// PowerShell takes curly quotes as quotes), so the prompt is never on one.
fn reading_prompt(assistant: &FoundAssistant, prompt_file: &Path) -> Vec<String> {
    let flag = assistant
        .def
        .prompt_flag
        .map(|f| format!("{} ", ps_quote(f)))
        .unwrap_or_default();
    powershell_encoded(&format!(
        "$f = {}; $p = Get-Content -Raw -Encoding UTF8 -LiteralPath $f; \
         Remove-Item -LiteralPath $f; & {} {flag}$p",
        ps_quote(&text(prompt_file)),
        ps_quote(&text(&assistant.path))
    ))
}

/// `cd <dir> && <run…>`, for terminals that only take a shell line.
fn shell_line(dir: &Path, run: &[String]) -> String {
    let words: Vec<String> = run.iter().map(|w| sh_quote(w)).collect();
    format!("cd {} && {}", sh_quote(&text(dir)), words.join(" "))
}

/// AppleScript that takes the shell line as its argument (so nothing is spliced into
/// the script itself).
fn osascript(lines: &[&str], arg: String) -> Cmd {
    let mut args = vec!["-e".to_string(), "on run argv".into()];
    for line in lines {
        args.extend(["-e".to_string(), line.to_string()]);
    }
    args.extend(["-e".to_string(), "end run".into(), arg]);
    Cmd::new("osascript", args)
}

/// Opens `terminal` in `dir`, running `run` there if given. `None` when this terminal
/// can't be told to run a command (Warp).
pub fn terminal_command(terminal: &Found, dir: &Path, run: Option<&[String]>) -> Option<Cmd> {
    let term = terminal.def.term?;
    let d = text(dir);
    let run = run.filter(|r| !r.is_empty());
    let program = program_of(&terminal.launch);
    let rest = |flag: Option<&str>| -> Vec<String> {
        match run {
            Some(run) => flag
                .map(str::to_string)
                .into_iter()
                .chain(run.iter().cloned())
                .collect(),
            None => Vec::new(),
        }
    };
    // Terminal-specific arguments, for a program that takes them directly.
    let args: Vec<String> = match term {
        Flavor::MacTerminal | Flavor::ITerm | Flavor::Warp => {
            let open = || Cmd::new("open", vec!["-a".into(), program.clone(), d.clone()]);
            return match (term, run) {
                (_, None) => Some(open()),
                (Flavor::MacTerminal, Some(run)) => Some(osascript(
                    &[
                        "tell application \"Terminal\"",
                        "do script (item 1 of argv)",
                        "activate",
                        "end tell",
                    ],
                    shell_line(dir, run),
                )),
                (Flavor::ITerm, Some(run)) => Some(osascript(
                    &[
                        "tell application \"iTerm\"",
                        "set w to (create window with default profile)",
                        "tell current session of w to write text (item 1 of argv)",
                        "activate",
                        "end tell",
                    ],
                    shell_line(dir, run),
                )),
                _ => None,
            };
        }
        Flavor::Ghostty => [format!("--working-directory={d}")]
            .into_iter()
            .chain(rest(Some("-e")))
            .collect(),
        Flavor::WezTerm => ["start".to_string(), "--cwd".into(), d.clone()]
            .into_iter()
            .chain(rest(Some("--")))
            .collect(),
        Flavor::Kitty => ["--directory".to_string(), d.clone()]
            .into_iter()
            .chain(rest(None))
            .collect(),
        Flavor::Alacritty => ["--working-directory".to_string(), d.clone()]
            .into_iter()
            .chain(rest(Some("-e")))
            .collect(),
        Flavor::Gnome => [format!("--working-directory={d}")]
            .into_iter()
            .chain(rest(Some("--")))
            .collect(),
        Flavor::Konsole => ["--workdir".to_string(), d.clone()]
            .into_iter()
            .chain(rest(Some("-e")))
            .collect(),
        Flavor::Xfce => [format!("--working-directory={d}")]
            .into_iter()
            .chain(rest(Some("-x")))
            .collect(),
        Flavor::Foot => [format!("--working-directory={d}")]
            .into_iter()
            .chain(rest(None))
            .collect(),
        Flavor::XTerm => rest(Some("-e")),
        // `;` separates wt's own commands; a literal one is `\;`.
        Flavor::WindowsTerminal => ["-d".to_string(), d.replace(';', r"\;")]
            .into_iter()
            .chain(rest(None).into_iter().map(|a| a.replace(';', r"\;")))
            .collect(),
        Flavor::PowerShell => {
            let mut args = vec!["-NoExit".to_string()];
            if let Some(run) = run {
                args.extend(["-Command".into(), ps_call(run)]);
            }
            let mut cmd = Cmd::new(program, args).in_dir(dir);
            cmd.new_console = true;
            return Some(cmd);
        }
        Flavor::Cmd => {
            // cmd.exe re-reads what follows /K: it can drop the quotes around words
            // with spaces, and then `&` or `|` in them run. Those go through PowerShell.
            let args = match run {
                Some(run) if !run.iter().all(|w| cmd_safe(w)) => ["/K".to_string()]
                    .into_iter()
                    .chain(powershell_encoded(&ps_call(run)))
                    .collect(),
                _ => rest(Some("/K")),
            };
            let mut cmd = Cmd::new(program, args).in_dir(dir);
            cmd.new_console = true;
            return Some(cmd);
        }
    };
    Some(match &terminal.launch {
        Launch::Program(p) => Cmd::new(text(p), args).in_dir(dir),
        // A bundle without a usable command inside (Ghostty): a new instance, with the
        // same arguments.
        Launch::MacApp(bundle) => Cmd::new(
            "open",
            ["-na".to_string(), text(bundle), "--args".into()]
                .into_iter()
                .chain(args)
                .collect(),
        ),
    })
}

/// The words that open `path` (at `line`, if the editor can) with `editor`'s command.
fn editor_args(editor: &Found, path: &Path, line: Option<u32>) -> Vec<String> {
    let p = text(path);
    let line = line.filter(|_| path.is_file() || path.extension().is_some());
    match (editor.def.line, line) {
        (Line::Goto, Some(n)) => vec!["-g".into(), format!("{p}:{n}")],
        (Line::Colon, Some(n)) => vec![format!("{p}:{n}")],
        (Line::Plus, Some(n)) => vec![format!("+{n}"), p],
        (Line::Idea, Some(n)) => vec!["--line".into(), n.to_string(), p],
        _ => vec![p],
    }
}

/// Opens `path` with `editor`. A terminal editor runs inside `terminal` (needed then),
/// in the file's folder.
pub fn editor_command(
    editor: &Found,
    path: &Path,
    line: Option<u32>,
    terminal: Option<&Found>,
) -> Option<Cmd> {
    if editor.def.in_terminal {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let run: Vec<String> = std::iter::once(program_of(&editor.launch))
            .chain(editor_args(editor, path, line))
            .collect();
        return terminal_command(terminal?, dir, Some(&run));
    }
    Some(match &editor.launch {
        Launch::Program(p) => Cmd::new(
            text(p),
            editor
                .def
                .prefix
                .iter()
                .map(|w| w.to_string())
                .chain(editor_args(editor, path, line))
                .collect(),
        ),
        Launch::MacApp(bundle) if editor.def.folder_only => {
            Cmd::new("open", vec!["-a".into(), text(bundle)])
        }
        Launch::MacApp(bundle) => Cmd::new("open", vec!["-a".into(), text(bundle), text(path)]),
    })
}

/// Opens `path` with whatever the system uses for it.
pub fn system_open_command(path: &Path) -> Cmd {
    let p = text(path);
    if cfg!(target_os = "macos") {
        Cmd::new("open", vec![p])
    } else if cfg!(windows) {
        Cmd::new("explorer", vec![p])
    } else {
        Cmd::new("xdg-open", vec![p])
    }
}

/// Opens `path` for editing when no editor is installed. The system's opener would run
/// a script (`explorer run.bat`, `open start.command`), so a file goes to the plain
/// text editor instead; a folder opens in the file manager.
pub fn editor_fallback_command(path: &Path) -> Cmd {
    if path.is_dir() {
        system_open_command(path)
    } else if cfg!(target_os = "macos") {
        Cmd::new("open", vec!["-t".into(), text(path)])
    } else if cfg!(windows) {
        Cmd::new("notepad.exe", vec![text(path)])
    } else {
        system_open_command(path)
    }
}

/// Shows `path` in Finder / Explorer / the file manager.
pub fn reveal_command(path: &Path) -> Cmd {
    if cfg!(target_os = "macos") {
        Cmd::new("open", vec!["-R".into(), text(path)])
    } else if cfg!(windows) {
        Cmd::new("explorer", vec!["/select,".into(), text(path)])
    } else {
        system_open_command(if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        })
    }
}

/// "Show in Finder" in this OS's words.
pub fn file_manager_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Finder"
    } else if cfg!(windows) {
        "Explorer"
    } else {
        "Files"
    }
}

// Opening ---------------------------------------------------------------------------

/// Opens `path` in `editor` (an id; `None` = automatic), falling back to the system's
/// opener when no editor is installed. Terminal editors use `terminal`.
pub fn open_in_editor(
    found: &Detected,
    editor: Option<&str>,
    terminal: Option<&str>,
    path: &Path,
    line: Option<u32>,
) -> Result<()> {
    let Some(chosen) = found.editor(editor) else {
        if let Some(id) = editor {
            return Err(Error::Other(format!("{id} isn't installed.")));
        }
        return editor_fallback_command(path).spawn();
    };
    let term = found.terminal(terminal);
    editor_command(chosen, path, line, term)
        .ok_or_else(|| Error::Other(format!("{} needs a terminal; none was found.", chosen.name)))?
        .spawn()
}

/// Opens a terminal in `dir`, running `run` there if given. If the chosen terminal
/// can't run commands, the next one that can is used.
pub fn open_terminal(
    found: &Detected,
    terminal: Option<&str>,
    dir: &Path,
    run: Option<&[String]>,
) -> Result<()> {
    if let Some(id) = terminal
        && !found.terminals.iter().any(|t| t.id == id)
    {
        return Err(Error::Other(format!("{id} isn't installed.")));
    }
    let chosen = found.terminal(terminal).into_iter();
    let others = found.terminals.iter();
    chosen
        .chain(others)
        .find_map(|t| terminal_command(t, dir, run))
        .ok_or_else(|| Error::Other("No terminal was found on this computer.".into()))?
        .spawn()
}

/// No assistant installed (or the preferred one, when that's all there is).
fn no_assistant() -> Error {
    Error::Other(
        "No AI assistant was found. Install Claude Code, Codex or Gemini CLI, or copy the \
         prompt instead."
            .into(),
    )
}

/// Opens the AI assistant (`preferred`, else the first installed) in a terminal in `dir`.
pub fn open_assistant(
    found: &Detected,
    preferred: Option<&str>,
    terminal: Option<&str>,
    dir: &Path,
) -> Result<()> {
    let assistant = found.assistant(preferred).ok_or_else(no_assistant)?;
    open_terminal(found, terminal, dir, Some(&[text(&assistant.path)]))
}

/// "Ask AI": opens the assistant in a terminal in `dir`, starting it with `prompt`. On
/// Windows the prompt goes through a file (see [`reading_prompt`]).
pub fn ask_assistant(
    found: &Detected,
    preferred: Option<&str>,
    terminal: Option<&str>,
    dir: &Path,
    prompt: &str,
) -> Result<()> {
    let assistant = found.assistant(preferred).ok_or_else(no_assistant)?;
    if !cfg!(windows) {
        return open_terminal(found, terminal, dir, Some(&assistant.with_prompt(prompt)));
    }
    let file = write_prompt_file(&std::env::temp_dir(), prompt)?;
    let run = reading_prompt(assistant, &file);
    open_terminal(found, terminal, dir, Some(&run)).inspect_err(|_| {
        let _ = std::fs::remove_file(&file);
    })
}

/// Saves a prompt for [`reading_prompt`] in a new file in `dir`. A Windows console
/// hands the assistant one line, and a `.cmd` shim passes it through cmd.exe, so
/// the lines are joined and double quotes become single ones.
fn write_prompt_file(dir: &Path, prompt: &str) -> Result<PathBuf> {
    use std::io::Write as _;
    let prompt = prompt
        .lines()
        .collect::<Vec<_>>()
        .join(" / ")
        .replace('"', "'");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let path = dir.join(format!("raptr-prompt-{}-{stamp}.txt", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(Error::io("create", &path))?;
    file.write_all(prompt.as_bytes())
        .map_err(Error::io("write", &path))?;
    Ok(path)
}

pub fn reveal(path: &Path) -> Result<()> {
    reveal_command(path).spawn()
}

/// The desktop app's executable: next to this `raptr` (inside `Raptr.app`, the install
/// folder, `/usr/bin`), or where the installers put it.
pub fn desktop_app() -> Option<PathBuf> {
    let name = format!("raptr-desktop{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(PathBuf::from))
    {
        candidates.push(dir.join(&name));
    }
    if cfg!(target_os = "macos") {
        let app = "Raptr.app/Contents/MacOS";
        candidates.push(PathBuf::from("/Applications").join(app).join(&name));
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(
                PathBuf::from(home)
                    .join("Applications")
                    .join(app)
                    .join(&name),
            );
        }
    } else if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join("Raptr").join(&name));
        }
        if let Some(programs) = std::env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(programs).join("Raptr").join(&name));
        }
    } else {
        candidates.push(PathBuf::from("/usr/bin").join(&name));
    }
    candidates.into_iter().find(|p| p.is_file())
}

//! Raptr's own crashes: a panic hook (the app and `raptr serve`) writes
//! `<data>/crashes/<time>.txt` with the version, OS, backtrace and the last log lines,
//! and the next launch offers to copy it. Nothing is ever sent anywhere.
//!
//! Panics that something caught (a background task) are written too, but a run that
//! ends normally marks its own reports as seen (see [`clean_exit`]), so the notice only
//! shows after Raptr really went down.

use std::collections::VecDeque;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::storage::paths::Paths;
use crate::storage::settings::AppSettings;

/// How many log lines a report keeps.
const LOG_LINES: usize = 200;
/// Reports kept in the folder; older ones are removed.
const KEEP: usize = 20;

/// The last log lines, and the start of a line not finished yet.
static RECENT: Mutex<(VecDeque<String>, String)> = Mutex::new((VecDeque::new(), String::new()));
/// Reports this process wrote, to mark as seen on a clean exit.
static WRITTEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn dir(paths: &Paths) -> PathBuf {
    paths.root().join("crashes")
}

/// A log writer that keeps the last lines in memory for crash reports. Add it as one
/// more `tracing_subscriber::fmt` layer: `.with_writer(|| raptr_core::crash::LogTail)`.
pub struct LogTail;

impl std::io::Write for LogTail {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut guard = RECENT.lock().unwrap_or_else(|e| e.into_inner());
        let (lines, partial) = &mut *guard;
        partial.push_str(&String::from_utf8_lossy(buf));
        while let Some(end) = partial.find('\n') {
            let line: String = partial.drain(..=end).collect();
            let line = line.trim_end();
            if line.is_empty() {
                continue;
            }
            if lines.len() == LOG_LINES {
                lines.pop_front();
            }
            lines.push_back(line.to_string());
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The last log lines of this run (oldest first).
pub fn recent_log() -> Vec<String> {
    RECENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .0
        .iter()
        .cloned()
        .collect()
}

/// Writes a report for every panic, then runs the usual hook (which prints it).
/// `what` names the process: "app" or "serve".
pub fn install_hook(paths: &Paths, what: &'static str) {
    let folder = dir(paths);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let text = report_text(
            what,
            &format!("{message} (at {location}, thread {thread})"),
            &backtrace,
            &recent_log(),
        );
        if let Ok(path) = write(&folder, &text, chrono::Utc::now()) {
            WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).push(path);
        }
        previous(info);
    }));
}

/// The text of a crash report, with secrets and personal paths hidden.
pub fn report_text(what: &str, panic: &str, backtrace: &str, log: &[String]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Raptr {} ({what}) closed unexpectedly\nOS: {} {}\n\nPanic: {panic}\n\nBacktrace:\n{backtrace}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str(&format!("\nLast {} log lines:\n", log.len()));
    for line in log {
        out.push_str("  ");
        out.push_str(line);
        out.push('\n');
    }
    redact(&out)
}

/// Saves a report as `<dir>/<time>.txt` and keeps only the newest few.
pub fn write(
    dir: &Path,
    text: &str,
    when: chrono::DateTime<chrono::Utc>,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = when.format("%Y-%m-%dT%H-%M-%SZ");
    let mut path = dir.join(format!("{stamp}.txt"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{stamp}_{n:02}.txt"));
    }
    std::fs::File::create(&path)?.write_all(text.as_bytes())?;
    prune(dir);
    Ok(path)
}

fn reports(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    all.retain(|p| p.extension().is_some_and(|e| e == "txt"));
    // Names start with the time, so they sort oldest first.
    all.sort();
    all
}

fn prune(dir: &Path) {
    let all = reports(dir);
    for old in &all[..all.len().saturating_sub(KEEP)] {
        let _ = std::fs::remove_file(old);
    }
}

fn is_seen(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".seen.txt")
}

fn mark_seen(path: &Path) {
    if is_seen(path) {
        return;
    }
    let seen = path.with_extension("seen.txt");
    let _ = std::fs::rename(path, seen);
}

/// The newest report nobody has seen yet: Raptr closed unexpectedly last time.
pub fn pending(paths: &Paths) -> Option<PathBuf> {
    reports(&dir(paths)).into_iter().rev().find(|p| !is_seen(p))
}

/// The newest report, seen or not (for "Copy report").
pub fn latest(paths: &Paths) -> Option<PathBuf> {
    reports(&dir(paths)).pop()
}

/// DISMISS (or COPY REPORT): no more notice for the reports there are now.
pub fn dismiss(paths: &Paths) {
    for path in reports(&dir(paths)) {
        mark_seen(&path);
    }
}

/// Call when Raptr quits normally: panics this run survived don't need a notice.
pub fn clean_exit() {
    let written = std::mem::take(&mut *WRITTEN.lock().unwrap_or_else(|e| e.into_inner()));
    for path in written {
        mark_seen(&path);
    }
}

/// The app settings that matter for a bug report, without the webhook address.
pub fn settings_summary(s: &AppSettings) -> String {
    format!(
        "Settings: theme {:?}/{:?}, text size {}, check for updates {} ({:?}), open at login {}, \
         keep running in menu bar {}, notifications {}, keep awake {}, webhook {}",
        s.theme,
        s.theme_style,
        s.text_size,
        s.check_for_updates,
        s.update_channel,
        s.open_at_login,
        s.keep_running_in_menu_bar,
        s.notifications,
        s.keep_awake,
        if s.webhook_url.is_some() {
            "set"
        } else {
            "off"
        },
    )
}

/// Hides what a report shouldn't carry: the home folder (shown as `~`), webhook
/// addresses, and anything that looks like `password=…` or `token: …`.
pub fn redact(text: &str) -> String {
    use std::sync::LazyLock;
    static SECRET: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)\b((?:rcon[_.-]?)?password|passwd|secret|token|api[_-]?key|auth(?:orization)?)(\s*[=:]\s*)("[^"]*"|\S+)"#,
        )
        .unwrap()
    });
    static WEBHOOK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"https://(?:\S*discord(?:app)?\.com/api/webhooks|hooks\.slack\.com)/\S+")
            .unwrap()
    });
    let mut out = text.to_string();
    if let Some(home) = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()) {
        let home = home.to_string_lossy();
        if home.len() > 1 {
            out = out.replace(home.as_ref(), "~");
        }
    }
    let out = WEBHOOK.replace_all(&out, "[webhook hidden]");
    SECRET.replace_all(&out, "$1$2[hidden]").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_are_written_listed_and_dismissed() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        assert!(pending(&paths).is_none());
        let text = report_text(
            "app",
            "boom (at src/x.rs:1, thread main)",
            "0: raptr::main",
            &["INFO started".into(), "rcon.password=hunter2".into()],
        );
        assert!(text.contains("boom"));
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        assert!(text.contains(std::env::consts::ARCH));
        assert!(text.contains("INFO started"));
        assert!(!text.contains("hunter2"));

        let when = chrono::DateTime::parse_from_rfc3339("2026-12-07T10:00:00Z")
            .unwrap()
            .to_utc();
        let first = write(&dir_of(&paths), &text, when).unwrap();
        let second = write(&dir_of(&paths), &text, when).unwrap();
        assert_ne!(first, second);
        assert!(first.ends_with("2026-12-07T10-00-00Z.txt"));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), text);
        assert_eq!(pending(&paths), Some(second.clone()));
        dismiss(&paths);
        assert!(pending(&paths).is_none());
        assert!(latest(&paths).is_some());
    }

    fn dir_of(paths: &Paths) -> PathBuf {
        dir(paths)
    }

    #[test]
    fn only_the_newest_reports_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let start = chrono::Utc::now();
        for n in 0..(KEEP as i64 + 5) {
            write(dir.path(), "x", start + chrono::TimeDelta::seconds(n)).unwrap();
        }
        assert_eq!(reports(dir.path()).len(), KEEP);
    }

    #[test]
    fn secrets_are_hidden() {
        let text = redact(
            "password: abc\nTOKEN=\"x y\"\nhttps://discord.com/api/webhooks/1/abc ok\nfine line",
        );
        assert!(!text.contains("abc"));
        assert!(!text.contains("x y"));
        assert!(text.contains("[webhook hidden] ok"));
        assert!(text.contains("fine line"));
    }

    #[test]
    fn the_log_tail_keeps_the_last_lines() {
        let mut tail = LogTail;
        for n in 0..(LOG_LINES + 10) {
            writeln!(tail, "line {n}").unwrap();
        }
        let log = recent_log();
        assert_eq!(log.len(), LOG_LINES);
        assert_eq!(log.last().unwrap(), &format!("line {}", LOG_LINES + 9));
    }
}

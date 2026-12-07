//! Each server's activity log: what happened and when (started, crashed, backed up,
//! files deleted, add-ons changed…), kept as JSON lines in `<data>/activity/<id>.jsonl`.

use std::io::Write;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;

/// Kept per server; older lines are dropped.
const KEEP: usize = 5000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Power,
    Crash,
    Install,
    Settings,
    Backup,
    Files,
    Addons,
    Schedule,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Power => "POWER",
            Kind::Crash => "CRASH",
            Kind::Install => "INSTALL",
            Kind::Settings => "SETTINGS",
            Kind::Backup => "BACKUP",
            Kind::Files => "FILES",
            Kind::Addons => "ADD-ONS",
            Kind::Schedule => "SCHEDULE",
        }
    }

    pub const ALL: [Kind; 8] = [
        Kind::Power,
        Kind::Crash,
        Kind::Install,
        Kind::Settings,
        Kind::Backup,
        Kind::Files,
        Kind::Addons,
        Kind::Schedule,
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub time: DateTime<Local>,
    pub kind: Kind,
    pub text: String,
}

fn path(paths: &Paths, id: &str) -> std::path::PathBuf {
    paths.root().join("activity").join(format!("{id}.jsonl"))
}

pub fn record(paths: &Paths, id: &str, kind: Kind, text: impl Into<String>) {
    let entry = Entry {
        time: Local::now(),
        kind,
        text: text.into(),
    };
    let path = path(paths, id);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
    // Trim now and then, when the file is clearly over the limit.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > (KEEP as u64) * 400) {
        let all = list(paths, id, usize::MAX);
        let kept: Vec<String> = all
            .into_iter()
            .take(KEEP)
            .rev()
            .filter_map(|e| serde_json::to_string(&e).ok())
            .collect();
        let _ = std::fs::write(&path, kept.join("\n") + "\n");
    }
}

/// Newest first, up to `limit`.
pub fn list(paths: &Paths, id: &str, limit: usize) -> Vec<Entry> {
    let Ok(text) = std::fs::read_to_string(path(paths, id)) else {
        return Vec::new();
    };
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str(line).ok())
        .take(limit)
        .collect()
}

pub fn remove(paths: &Paths, id: &str) {
    let _ = std::fs::remove_file(path(paths, id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        record(&paths, "s", Kind::Power, "Started");
        record(&paths, "s", Kind::Crash, "Crashed (exit code 1)");
        let list = list(&paths, "s", 10);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].kind, Kind::Crash);
        assert_eq!(list[1].text, "Started");
    }
}

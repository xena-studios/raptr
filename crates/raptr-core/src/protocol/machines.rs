//! Machines reached over SSH, chunked file transfer (so a machine elsewhere can take and
//! give files without a shared path), and the version rule between an app and an engine.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// Chunked files ----------------------------------------------------------------------

/// The most bytes one `file_upload_chunk` or `file_download` carries (before base64).
pub const CHUNK_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileUploadBegin {
    /// The server's id, from list_servers.
    pub id: String,
    /// Where the file goes, relative to the server's folder (its folders are made).
    pub path: String,
    /// The file's size in bytes.
    pub size: u64,
    /// Replace a file already there (otherwise the upload is refused).
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StagingUploadBegin {
    /// The file's name, e.g. `smp.zip` (no folders).
    pub name: String,
    /// The file's size in bytes.
    pub size: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UploadStarted {
    /// The upload's id, for file_upload_chunk, file_upload_end and file_upload_abort.
    pub upload: String,
    /// The most bytes a chunk may carry.
    pub chunk_size: u64,
    /// Where the file will be once it's finished: relative to the server's folder, or
    /// for a staging upload, the absolute path on the engine's machine to pass to
    /// import_server or egg_import.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileUploadChunk {
    /// The upload's id, from file_upload_begin.
    pub upload: String,
    /// Where these bytes start in the file. Sending bytes already received again is
    /// harmless; an empty chunk at offset 0 just asks how much has arrived (to resume).
    pub offset: u64,
    /// The bytes, base64 (at most chunk_size of them).
    pub data: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UploadProgress {
    /// How many bytes have arrived: the offset to send next.
    pub received: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileUploadEnd {
    /// The upload's id, from file_upload_begin.
    pub upload: String,
    /// The whole file's SHA-256, in hex: it's checked before the file is put in place.
    pub sha256: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UploadDone {
    /// Where the file is now (as in file_upload_begin's result).
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UploadRef {
    /// The upload's id, from file_upload_begin.
    pub upload: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UploadAborted {
    /// False if there was no such upload (it had finished, or expired).
    pub aborted: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileDownload {
    /// The server's id, from list_servers.
    pub id: String,
    /// The file, relative to the server's folder.
    pub path: String,
    /// Where to start reading, in bytes (default 0).
    #[serde(default)]
    pub offset: u64,
    /// How many bytes to read (default and most: 1 MiB).
    #[serde(default)]
    pub length: Option<u64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FileChunk {
    /// The bytes read, base64.
    pub data: String,
    /// The whole file's size in bytes.
    pub size: u64,
    /// Whether this chunk reaches the end of the file.
    pub eof: bool,
}

// Machines ---------------------------------------------------------------------------

/// The computer an engine runs on (in `hello`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MachineInfo {
    /// Its host name.
    pub name: String,
    /// `macos`, `linux` or `windows`.
    pub os: String,
    /// `aarch64` or `x86_64`.
    pub arch: String,
}

/// How to reach a machine with `ssh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SshTarget {
    /// A host name, an address, or a `Host` from ~/.ssh/config.
    pub host: String,
    /// The user to sign in as (default: ssh's, from ~/.ssh/config or your own name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The SSH port (default: ssh's, usually 22).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// A private key file to sign in with (default: your SSH agent and usual keys).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct MachineView {
    /// Its id: `local` for this computer.
    pub id: String,
    /// Its name, to show.
    pub name: String,
    /// This computer (the engine answering).
    pub local: bool,
    /// How it's reached; none for this computer.
    pub ssh: Option<SshTarget>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MachineAdd {
    /// A host name, an address, or a `Host` from ~/.ssh/config. `user@host` works too.
    pub host: String,
    /// The user to sign in as (default: ssh's).
    #[serde(default)]
    pub user: Option<String>,
    /// The SSH port (default: ssh's).
    #[serde(default)]
    pub port: Option<u16>,
    /// A private key file to sign in with (default: your SSH agent and usual keys).
    #[serde(default)]
    pub identity: Option<String>,
    /// A name to show (default: the host).
    #[serde(default)]
    pub name: Option<String>,
}

/// What a machine said when it was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MachineStatus {
    /// Raptr answers there.
    Ready,
    /// SSH works, but there's no `raptr` command there: machine_install puts it there.
    NotInstalled,
    /// `raptr` is there but isn't running: machine_start starts it.
    NotRunning,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MachineAdded {
    pub machine: MachineView,
    pub status: MachineStatus,
    /// The engine's Raptr version, when it answered.
    pub version: Option<String>,
    /// The engine's computer, when it answered.
    pub info: Option<MachineInfo>,
    /// Whether this app and that engine work together (`ok`, `update_engine` or
    /// `update_app`), when it answered.
    pub compat: Option<Compat>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MachineRename {
    /// The machine's id, from machines_list.
    pub id: String,
    /// Its new name.
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MachineId {
    /// The machine's id, from machines_list.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MachineInstall {
    /// The machine's id, from machines_list.
    pub id: String,
    /// Signed in as root: make this user there (if it doesn't exist), let the SSH keys
    /// that sign in as root sign in as it, keep its services running after logout, and
    /// install Raptr for it. The machine signs in as this user from then on. The run
    /// without it says `root` when it's needed.
    #[serde(default)]
    pub user: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct MachineRemoved {
    pub removed: bool,
}

/// How a command run on a machine over SSH went (its lines also came as
/// `machine_output` events while it ran).
#[derive(Debug, Serialize, JsonSchema)]
pub struct MachineRun {
    pub ok: bool,
    /// Its exit code, when it exited.
    pub code: Option<i32>,
    /// What went wrong, in plain words, when it failed.
    pub error: Option<String>,
    /// Its last lines of output.
    pub output: Vec<String>,
    /// machine_install only: it stopped because SSH signs in as root there, and Raptr
    /// runs game servers as a normal user. Run it again with `user` (like "raptr") to
    /// make one and install for it.
    #[serde(default)]
    pub root: bool,
    /// Something to do by hand that it couldn't (like turning on lingering, so Raptr
    /// keeps running after logout), in plain words.
    pub warning: Option<String>,
}

// Versions ---------------------------------------------------------------------------

/// Whether an app and an engine work together (see [`compatible`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Compat {
    Ok,
    /// The engine is too old for this app: update it (`raptr update` there).
    UpdateEngine,
    /// The engine is too new for this app: update the app.
    UpdateApp,
}

/// How many minor versions an app and an engine may be apart (older or newer).
pub const MINOR_SKEW: u64 = 1;

/// A version's `(major, minor, patch)`, ignoring a leading `v` and any prerelease or
/// build suffix (`0.2.0-rc.1` is `0.2.0`).
pub fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().unwrap_or(Some(0))?;
    let patch = parts.next().unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

/// The rule for which engines an app works with: the same major version and at most
/// [`MINOR_SKEW`] minor versions apart, either way. The side that's behind updates. An
/// engine whose version can't be read is treated as too old; an app whose version can't
/// be read (a development build) works with anything.
pub fn compatible(app_version: &str, engine_version: &str) -> Compat {
    let Some(engine) = parse_version(engine_version) else {
        return Compat::UpdateEngine;
    };
    let Some(app) = parse_version(app_version) else {
        return Compat::Ok;
    };
    let behind = |a: (u64, u64, u64), b: (u64, u64, u64)| {
        a.0 < b.0 || (a.0 == b.0 && b.1.saturating_sub(a.1) > MINOR_SKEW)
    };
    if behind(engine, app) {
        Compat::UpdateEngine
    } else if behind(app, engine) {
        Compat::UpdateApp
    } else {
        Compat::Ok
    }
}

/// Whether `candidate` is a newer release than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(c), Some(v)) => c > v,
        _ => false,
    }
}

/// Worked examples of [`compatible`], published in protocol.json so the TypeScript copy
/// of the rule is tested against the same cases.
pub const COMPAT_EXAMPLES: &[(&str, &str, Compat)] = &[
    ("0.1.0", "0.1.0", Compat::Ok),
    ("0.1.3", "0.1.0", Compat::Ok),
    ("0.2.0", "0.1.5", Compat::Ok),
    ("0.1.0", "0.2.0", Compat::Ok),
    ("0.3.0", "0.1.9", Compat::UpdateEngine),
    ("0.1.0", "0.3.0", Compat::UpdateApp),
    ("1.0.0", "0.9.0", Compat::UpdateEngine),
    ("0.9.0", "1.0.0", Compat::UpdateApp),
    ("0.2.0-rc.1", "0.1.0", Compat::Ok),
    ("v0.4.0", "0.2.0", Compat::UpdateEngine),
    ("0.1.0", "nonsense", Compat::UpdateEngine),
    ("dev", "0.1.0", Compat::Ok),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compat_rule_matches_its_examples() {
        for (app, engine, want) in COMPAT_EXAMPLES {
            assert_eq!(compatible(app, engine), *want, "app {app}, engine {engine}");
        }
    }

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("0.2"), Some((0, 2, 0)));
        assert_eq!(parse_version("0.2.0-rc.1+abc"), Some((0, 2, 0)));
        assert_eq!(parse_version("x.1"), None);
        assert!(is_newer("v0.1.1", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }
}

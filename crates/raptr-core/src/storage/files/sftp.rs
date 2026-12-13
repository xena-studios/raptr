//! Importing files from another computer over SFTP (an old host, a NAS, a VPS). The
//! server's key is checked against the fingerprint the person saw and accepted, files
//! already in the server's folder are never replaced, and links on the other side are
//! skipped rather than followed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::transfers::Job;
use super::{check_name, ensure_inside, resolve};
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// The most one import copies.
pub const MAX_IMPORT_BYTES: u64 = 50 * 1024 * 1024 * 1024;
/// The most files and folders one import copies.
const MAX_ENTRIES: usize = 500_000;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Progress is reported after this many bytes.
const CHUNK: usize = 256 * 1024;

/// A server's host key, as people compare it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKey {
    /// "ssh-ed25519", "rsa-sha2-512", …
    pub algorithm: String,
    /// "SHA256:" and the base64 of its SHA-256, as `ssh` shows it.
    pub fingerprint: String,
}

/// Where to connect and how to sign in. Never logged: `Debug` leaves the secrets out.
#[derive(Clone)]
pub struct Login {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<String>,
    pub private_key: Option<String>,
    pub passphrase: Option<String>,
    /// Only public addresses may be reached (a Raptr Cloud caller's import), as
    /// `files_pull` does: not this computer or its network.
    pub public_only: bool,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Login")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl Login {
    /// Checks what can be checked without connecting.
    pub fn check(&self) -> Result<()> {
        check_host(&self.host, self.port)?;
        if self.user.trim().is_empty() {
            return Err(Error::InvalidState("Enter a user name.".into()));
        }
        if self.secret_key().is_none() && self.password().is_none() {
            return Err(Error::InvalidState(
                "Enter a password or a private key.".into(),
            ));
        }
        Ok(())
    }

    /// "user@host:path", for the transfer list.
    pub fn label(&self, remote_path: &str) -> String {
        let host = if self.port == 22 {
            self.host.trim().to_string()
        } else {
            format!("{}:{}", self.host.trim(), self.port)
        };
        format!("{}@{host}:{remote_path}", self.user.trim())
    }

    fn password(&self) -> Option<&str> {
        self.password.as_deref().filter(|p| !p.is_empty())
    }

    fn secret_key(&self) -> Option<&str> {
        self.private_key.as_deref().filter(|k| !k.trim().is_empty())
    }
}

/// A host name or address someone typed, and a port.
pub fn check_host(host: &str, port: u16) -> Result<()> {
    let host = host.trim();
    if host.is_empty() {
        return Err(Error::InvalidState("Enter the server's address.".into()));
    }
    if host.len() > 253 || host.contains(|c: char| c.is_whitespace() || "/@".contains(c)) {
        return Err(Error::InvalidState(
            "That isn't a host name or address.".into(),
        ));
    }
    if port == 0 {
        return Err(Error::InvalidState("Pick a port from 1 to 65535.".into()));
    }
    Ok(())
}

/// Whether two fingerprints are the same, however they were pasted: with or without
/// "SHA256:", with or without base64's trailing "=".
pub fn same_fingerprint(a: &str, b: &str) -> bool {
    fn bare(f: &str) -> &str {
        let f = f.trim();
        f.strip_prefix("SHA256:").unwrap_or(f).trim_end_matches('=')
    }
    let (a, b) = (bare(a), bare(b));
    !a.is_empty() && a == b
}

fn host_key_of(key: &PublicKeyOrCertificate) -> HostKey {
    match key {
        PublicKeyOrCertificate::PublicKey { key, .. } => HostKey {
            algorithm: key.algorithm().as_str().to_string(),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        },
        PublicKeyOrCertificate::Certificate(cert) => HostKey {
            algorithm: cert.algorithm().as_str().to_string(),
            fingerprint: cert.public_key().fingerprint(HashAlg::Sha256).to_string(),
        },
    }
}

/// Records the server's key, and accepts it only if it's the one expected.
struct Client {
    seen: Arc<Mutex<Option<HostKey>>>,
    expected: Option<String>,
}

impl russh::client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let seen = host_key_of(key);
        let accept = self
            .expected
            .as_deref()
            .is_some_and(|e| same_fingerprint(e, &seen.fingerprint));
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(seen);
        Ok(accept)
    }
}

fn unreachable(host: &str, port: u16, why: impl std::fmt::Display) -> Error {
    Error::InvalidState(format!("Couldn't connect to {host}:{port}: {why}"))
}

/// Connects; with `expected` the server's key must match it, without it the key is
/// only recorded (the connection then fails). Returns the handle and the key seen.
/// russh's algorithms without ECDSA P-521 host keys. ecdsa 0.17.0 and p521 0.14.0 check
/// P-521 signatures wrongly (fixed in ecdsa 0.17.1 and p521 0.14.1, 2026-12-09/10); until
/// those are two weeks old and in the lockfile, the import doesn't accept P-521 host keys.
/// Servers offer Ed25519, P-256 or RSA host keys too, so nothing loses access.
fn preferred() -> russh::Preferred {
    let key: Vec<_> = russh::Preferred::DEFAULT
        .key
        .iter()
        .filter(|a| {
            !matches!(
                a,
                russh::keys::Algorithm::Ecdsa {
                    curve: russh::keys::EcdsaCurve::NistP521
                }
            )
        })
        .cloned()
        .collect();
    russh::Preferred {
        key: key.into(),
        ..russh::Preferred::DEFAULT
    }
}

/// Where to connect: the host's addresses, all public when `public_only` (then the
/// connection goes to exactly the address checked, so a second lookup can't move it).
async fn addresses(host: &str, port: u16, public_only: bool) -> Result<Vec<std::net::SocketAddr>> {
    let name = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((name.as_str(), port))
        .await
        .map_err(|_| Error::InvalidState(format!("Couldn't find {host}.")))?
        .collect();
    if addrs.is_empty() {
        return Err(Error::InvalidState(format!("Couldn't find {host}.")));
    }
    if public_only && addrs.iter().any(|a| !super::is_public_ip(a.ip())) {
        return Err(Error::InvalidState(
            "That address is on the computer or a private network. Through Raptr Cloud, only \
             public addresses can be imported from."
                .into(),
        ));
    }
    Ok(addrs)
}

async fn connect(
    host: &str,
    port: u16,
    expected: Option<&str>,
    public_only: bool,
) -> (
    Result<russh::client::Handle<Client>, String>,
    Option<HostKey>,
) {
    let addrs = match addresses(host, port, public_only).await {
        Ok(addrs) => addrs,
        Err(e) => return (Err(e.to_string()), None),
    };
    let seen = Arc::new(Mutex::new(None));
    let client = Client {
        seen: seen.clone(),
        expected: expected.map(str::to_string),
    };
    let config = Arc::new(russh::client::Config {
        inactivity_timeout: Some(Duration::from_secs(60)),
        preferred: preferred(),
        ..Default::default()
    });
    let result = tokio::time::timeout(
        CONNECT_TIMEOUT,
        russh::client::connect(config, addrs.as_slice(), client),
    )
    .await;
    let result = match result {
        Err(_) => Err("no answer in time".to_string()),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(handle)) => Ok(handle),
    };
    let seen = seen.lock().unwrap_or_else(|e| e.into_inner()).take();
    (result, seen)
}

/// Connects without signing in, to show the server's key to the person first.
pub async fn host_key(host: &str, port: u16, public_only: bool) -> Result<HostKey> {
    check_host(host, port)?;
    let host = host.trim();
    if public_only {
        addresses(host, port, true).await?;
    }
    match connect(host, port, None, public_only).await {
        (_, Some(key)) => Ok(key),
        (Err(why), None) => Err(unreachable(host, port, why)),
        (Ok(_), None) => Err(unreachable(host, port, "it sent no key")),
    }
}

/// Connects, checks the key, signs in and opens SFTP.
async fn open(
    login: &Login,
    fingerprint: &str,
) -> Result<(
    russh::client::Handle<Client>,
    russh_sftp::client::SftpSession,
)> {
    let host = login.host.trim();
    if login.public_only {
        addresses(host, login.port, true).await?;
    }
    let (handle, seen) = connect(host, login.port, Some(fingerprint), login.public_only).await;
    let mut handle = match (handle, seen) {
        (Ok(handle), _) => handle,
        (Err(_), Some(seen)) if !same_fingerprint(fingerprint, &seen.fingerprint) => {
            return Err(Error::InvalidState(format!(
                "{host}'s key is {}, not the one you accepted. Something may be in the way: check with whoever runs it.",
                seen.fingerprint
            )));
        }
        (Err(why), _) => return Err(unreachable(host, login.port, why)),
    };
    let ssh = |e: russh::Error| unreachable(host, login.port, e);
    let user = login.user.trim();
    let auth = if let Some(key) = login.secret_key() {
        let key =
            russh::keys::decode_secret_key(key, login.passphrase.as_deref()).map_err(|_| {
                Error::InvalidState(
                    "That private key couldn't be read. Check it, and its passphrase.".into(),
                )
            })?;
        let hash = handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();
        handle
            .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await
            .map_err(ssh)?
    } else {
        let password = login.password().unwrap_or_default();
        handle
            .authenticate_password(user, password)
            .await
            .map_err(ssh)?
    };
    if !auth.success() {
        return Err(Error::InvalidState(format!(
            "{host} didn't accept that user name and {}.",
            if login.secret_key().is_some() {
                "key"
            } else {
                "password"
            }
        )));
    }
    let channel = handle.channel_open_session().await.map_err(ssh)?;
    channel.request_subsystem(true, "sftp").await.map_err(ssh)?;
    let sftp = russh_sftp::client::SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| unreachable(host, login.port, format!("SFTP: {e}")))?;
    Ok((handle, sftp))
}

/// One thing to copy: where it is there, and its path under the destination folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    pub remote: String,
    pub parts: Vec<String>,
    pub size: u64,
    pub dir: bool,
}

/// The name a remote path's last part gets here.
pub(super) fn local_name(remote_path: &str) -> Result<String> {
    let last = remote_path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let last = if last.is_empty() || last == "~" {
        "import"
    } else {
        last
    };
    check_name(last).map(str::to_string)
}

/// Walks what to copy, adding up its size. Links are skipped (counted in the second
/// number), as are names that can't be used here.
async fn plan(
    sftp: &russh_sftp::client::SftpSession,
    remote_path: &str,
    stopped: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(Vec<Item>, u64)> {
    let failed = |e: russh_sftp::client::error::Error| {
        Error::InvalidState(format!("Couldn't read {remote_path}: {e}"))
    };
    let root = sftp.metadata(remote_path).await.map_err(failed)?;
    let name = local_name(remote_path)?;
    if !root.is_dir() {
        return Ok((
            vec![Item {
                remote: remote_path.to_string(),
                parts: vec![name],
                size: root.len(),
                dir: false,
            }],
            0,
        ));
    }
    let mut items = Vec::new();
    let mut skipped = 0;
    let mut total = 0u64;
    let mut folders = vec![(remote_path.trim_end_matches('/').to_string(), vec![name])];
    while let Some((remote, parts)) = folders.pop() {
        // A big tree takes a while to walk: Stop works here too.
        if stopped() {
            return Err(cancelled());
        }
        items.push(Item {
            remote: remote.clone(),
            parts: parts.clone(),
            size: 0,
            dir: true,
        });
        for entry in sftp.read_dir(remote.as_str()).await.map_err(failed)? {
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let kind = entry.file_type();
            // A name that isn't UTF-8 arrives with U+FFFD in it and can't be opened.
            if kind.is_symlink() || name.contains('\u{FFFD}') || check_name(&name).is_err() {
                skipped += 1;
                continue;
            }
            let path = format!("{remote}/{name}");
            let mut parts = parts.clone();
            parts.push(name);
            if kind.is_dir() {
                folders.push((path, parts));
            } else if kind.is_file() {
                let size = entry.metadata().len();
                total += size;
                items.push(Item {
                    remote: path,
                    parts,
                    size,
                    dir: false,
                });
            }
            if total > MAX_IMPORT_BYTES {
                return Err(Error::InvalidState(
                    "That's more than 50 GB. Copy it in parts.".into(),
                ));
            }
            if items.len() > MAX_ENTRIES {
                return Err(Error::InvalidState(
                    "That has too many files (500,000 at most). Copy it in parts.".into(),
                ));
            }
        }
    }
    Ok((items, skipped))
}

/// Makes `path`'s folder (which must stay inside `real_root`) and creates the file,
/// never replacing one: `None` if something is already there.
pub(super) fn place_file(real_root: &Path, path: &Path) -> Result<Option<std::fs::File>> {
    let parent = path.parent().unwrap_or(real_root);
    ensure_inside(real_root, parent)?;
    std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
    ensure_inside(real_root, parent)?;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
        Err(e) => Err(Error::io("create", path)(e)),
    }
}

/// Makes a folder inside `real_root`.
fn place_folder(real_root: &Path, path: &Path) -> Result<()> {
    ensure_inside(real_root, path)?;
    std::fs::create_dir_all(path).map_err(Error::io("create folder", path))?;
    ensure_inside(real_root, path)
}

fn cancelled() -> Error {
    Error::InvalidState("Cancelled.".into())
}

/// Copies one remote file into `file`, counting bytes into the job.
async fn copy_file(
    sftp: &russh_sftp::client::SftpSession,
    item: &Item,
    file: std::fs::File,
    local: &Path,
    job: &Job,
    done: &mut u64,
) -> Result<()> {
    let mut remote = sftp
        .open(item.remote.as_str())
        .await
        .map_err(|e| Error::InvalidState(format!("Couldn't read {}: {e}", item.remote)))?;
    let mut file = tokio::fs::File::from_std(file);
    let mut buf = vec![0u8; CHUNK];
    let mut copied = 0u64;
    loop {
        if job.cancelled() {
            return Err(cancelled());
        }
        let n = remote
            .read(&mut buf)
            .await
            .map_err(|e| Error::InvalidState(format!("Couldn't read {}: {e}", item.remote)))?;
        if n == 0 {
            break;
        }
        copied += n as u64;
        // It may have grown since it was planned; don't let that run away.
        if copied > item.size.saturating_add(MAX_IMPORT_BYTES / 10) {
            return Err(Error::InvalidState(format!(
                "{} kept growing while it was copied.",
                item.remote
            )));
        }
        file.write_all(&buf[..n])
            .await
            .map_err(Error::io("write", local))?;
        *done += n as u64;
        let now = *done;
        job.update(|t| t.done = now);
    }
    file.flush().await.map_err(Error::io("write", local))
}

/// What an import did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Imported {
    pub files: u64,
    pub skipped: u64,
}

/// Copies `remote_path` (a file or folder) into `dir` of the server's files over
/// SFTP, reporting progress through `job`. Files already there are left alone.
pub async fn import(
    paths: &Paths,
    id: &str,
    dir: &str,
    login: &Login,
    remote_path: &str,
    fingerprint: &str,
    job: &Job,
) -> Result<Imported> {
    let dest = resolve(paths, id, dir)?;
    if !dest.is_dir() {
        return Err(Error::InvalidState("Import into a folder.".into()));
    }
    let real_root = paths
        .server(id)
        .canonicalize()
        .map_err(Error::io("open", paths.server(id)))?;
    let (handle, sftp) = open(login, fingerprint).await?;
    let result = copy_all(&sftp, &real_root, &dest, remote_path, job).await;
    let _ = sftp.close().await;
    let _ = handle
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await;
    result
}

async fn copy_all(
    sftp: &russh_sftp::client::SftpSession,
    real_root: &Path,
    dest: &Path,
    remote_path: &str,
    job: &Job,
) -> Result<Imported> {
    let (items, unusable) = plan(sftp, remote_path, &|| job.cancelled()).await?;
    let total: u64 = items.iter().map(|i| i.size).sum();
    let mut done = 0u64;
    let mut imported = Imported {
        files: 0,
        skipped: unusable,
    };
    job.update(|t| {
        t.total = Some(total);
        t.files = Some(0);
        t.skipped = Some(unusable);
    });
    for item in &items {
        if job.cancelled() {
            return Err(cancelled());
        }
        let local: PathBuf = item
            .parts
            .iter()
            .fold(dest.to_path_buf(), |p, part| p.join(part));
        if item.dir {
            place_folder(real_root, &local)?;
            continue;
        }
        let shown = item.parts.join("/");
        job.update(|t| t.current = Some(shown));
        match place_file(real_root, &local)? {
            None => {
                imported.skipped += 1;
                done += item.size;
            }
            Some(file) => {
                if let Err(e) = copy_file(sftp, item, file, &local, job, &mut done).await {
                    let _ = std::fs::remove_file(&local);
                    return Err(e);
                }
                imported.files += 1;
            }
        }
        let (now, files, skipped) = (done, imported.files, imported.skipped);
        job.update(|t| {
            t.done = now;
            t.files = Some(files);
            t.skipped = Some(skipped);
        });
    }
    Ok(imported)
}

#[cfg(test)]
mod p521_tests {
    use super::preferred;

    #[test]
    fn p521_host_keys_are_not_offered() {
        let keys = preferred().key;
        assert!(!keys.is_empty());
        assert!(keys.iter().all(|a| !matches!(
            a,
            russh::keys::Algorithm::Ecdsa {
                curve: russh::keys::EcdsaCurve::NistP521
            }
        )));
    }
}

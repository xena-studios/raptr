//! Passwords: 32 random letters and digits, sealed (ChaCha20-Poly1305, the extended-nonce
//! variant so random nonces are safe) in `<data>/databases/secrets.json` (0600) with a
//! key in `<data>/databases/secrets.key` (0600). Never logged, never in errors or the
//! activity log.
//!
//! Keys name what a password is for: `db:<database id>`, `admin:<host id>`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::storage::store::write_atomic_private;
use crate::{Error, Result};

const PASSWORD_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// One change to the secrets file at a time (read, change, write).
static LOCK: Mutex<()> = Mutex::new(());

/// What's in `secrets.json`: the sealed map, base64.
#[derive(Serialize, Deserialize)]
struct Sealed {
    version: u32,
    sealed: String,
}

fn key_file(paths: &Paths) -> PathBuf {
    super::store::dir(paths).join("secrets.key")
}

fn secrets_file(paths: &Paths) -> PathBuf {
    super::store::dir(paths).join("secrets.json")
}

/// 32 random letters and digits.
pub fn new_password() -> String {
    let mut out = String::with_capacity(PASSWORD_LEN);
    // Bytes at or above the largest multiple of the alphabet's size are skipped, so
    // every character is equally likely.
    let limit = 256 - 256 % ALPHABET.len();
    while out.len() < PASSWORD_LEN {
        let mut bytes = [0u8; 64];
        getrandom::fill(&mut bytes).expect("the system has a random number source");
        for b in bytes {
            if (b as usize) < limit && out.len() < PASSWORD_LEN {
                out.push(ALPHABET[b as usize % ALPHABET.len()] as char);
            }
        }
    }
    out
}

fn damaged(what: &str) -> Error {
    Error::Other(format!(
        "databases/{what} is damaged, so database passwords can't be read. Restore it from a \
         copy of your data folder, or set new passwords."
    ))
}

/// The key, made the first time.
fn cipher(paths: &Paths) -> Result<XChaCha20Poly1305> {
    let path = key_file(paths);
    let key = match std::fs::read(&path) {
        Ok(text) => B64
            .decode(text.trim_ascii())
            .ok()
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .ok_or_else(|| damaged("secrets.key"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if secrets_file(paths).exists() {
                // A new key would make the saved passwords unreadable for good.
                return Err(Error::Other(
                    "databases/secrets.key is missing, so database passwords can't be read. \
                     Put it back from a copy of your data folder."
                        .into(),
                ));
            }
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).expect("the system has a random number source");
            let dir = super::store::dir(paths);
            std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
            write_atomic_private(&path, B64.encode(key).as_bytes())?;
            key
        }
        Err(e) => return Err(Error::io("read", &path)(e)),
    };
    Ok(XChaCha20Poly1305::new(&key.into()))
}

fn load(paths: &Paths) -> Result<BTreeMap<String, String>> {
    let path = secrets_file(paths);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(Error::io("read", &path)(e)),
    };
    let file: Sealed = serde_json::from_slice(&bytes).map_err(|_| damaged("secrets.json"))?;
    let sealed = B64
        .decode(&file.sealed)
        .map_err(|_| damaged("secrets.json"))?;
    if file.version != 1 || sealed.len() < NONCE_LEN {
        return Err(damaged("secrets.json"));
    }
    let (nonce, body) = sealed.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| damaged("secrets.json"))?;
    let plain = cipher(paths)?
        .decrypt(&XNonce::from(nonce), body)
        .map_err(|_| damaged("secrets.json"))?;
    serde_json::from_slice(&plain).map_err(|_| damaged("secrets.json"))
}

fn save(paths: &Paths, map: &BTreeMap<String, String>) -> Result<()> {
    let cipher = cipher(paths)?;
    let plain = serde_json::to_vec(map).expect("a map of strings serializes");
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).expect("the system has a random number source");
    let mut sealed = nonce.to_vec();
    sealed.extend(
        cipher
            .encrypt(&XNonce::from(nonce), plain.as_slice())
            .expect("encrypting in memory doesn't fail"),
    );
    let file = Sealed {
        version: 1,
        sealed: B64.encode(sealed),
    };
    let dir = super::store::dir(paths);
    std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
    write_atomic_private(
        &secrets_file(paths),
        &serde_json::to_vec(&file).expect("serializes"),
    )
}

/// The password saved under `key`, if any.
pub(crate) fn get(paths: &Paths, key: &str) -> Result<Option<String>> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    Ok(load(paths)?.remove(key))
}

/// The password saved under `key`, or an error saying it's missing.
pub(crate) fn require(paths: &Paths, key: &str) -> Result<String> {
    get(paths, key)?.ok_or_else(|| {
        Error::Other(format!(
            "Raptr has no saved password for {key}. Set a new one with \"New password\"."
        ))
    })
}

pub(crate) fn set(paths: &Paths, key: &str, password: &str) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load(paths)?;
    map.insert(key.to_string(), password.to_string());
    save(paths, &map)
}

pub(crate) fn remove(paths: &Paths, key: &str) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = load(paths)?;
    if map.remove(key).is_some() {
        save(paths, &map)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_letters_and_digits() {
        let a = new_password();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(a, new_password());
    }

    #[test]
    fn sealed_and_unsealed() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        assert_eq!(get(&paths, "db:mariadb/a").unwrap(), None);
        set(&paths, "db:mariadb/a", "hunter2hunter2").unwrap();
        set(&paths, "admin:mariadb", "rootpw").unwrap();
        assert_eq!(
            get(&paths, "db:mariadb/a").unwrap().as_deref(),
            Some("hunter2hunter2")
        );
        // Nothing readable on disk.
        let text = std::fs::read_to_string(secrets_file(&paths)).unwrap();
        assert!(!text.contains("hunter2") && !text.contains("mariadb"));
        remove(&paths, "db:mariadb/a").unwrap();
        assert_eq!(get(&paths, "db:mariadb/a").unwrap(), None);
        assert_eq!(require(&paths, "admin:mariadb").unwrap(), "rootpw");
        assert!(require(&paths, "admin:other").is_err());

        // Another key can't open it.
        std::fs::remove_file(key_file(&paths)).unwrap();
        assert!(get(&paths, "admin:mariadb").is_err());
        let mut other = [7u8; 32];
        other[0] = 1;
        std::fs::write(key_file(&paths), B64.encode(other)).unwrap();
        assert!(get(&paths, "admin:mariadb").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        set(&paths, "admin:mariadb", "x").unwrap();
        for file in [key_file(&paths), secrets_file(&paths)] {
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{}", file.display());
        }
    }
}

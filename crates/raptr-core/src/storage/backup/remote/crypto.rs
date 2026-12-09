//! Encrypting a destination's backups with a password.
//!
//! The password goes through Argon2id (64 MiB, 3 passes) with a random salt to make a
//! 32-byte master key. `raptr-key.json` at the destination's root holds the salt and
//! the settings, plus a known value encrypted with the key, so a wrong password is
//! caught with a clear message rather than as damaged backups. Raptr keeps the master
//! key on this computer (never the password).
//!
//! Every object (chunks and manifests) is a 24-byte random nonce followed by the
//! XChaCha20-Poly1305 ciphertext of its zstd bytes. Chunks are named by a keyed BLAKE3
//! hash of their plaintext hash, so the names say nothing about the content.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

pub(crate) const KEY_FILE: &str = "raptr-key.json";
const MEMORY_KIB: u32 = 64 * 1024;
const ITERATIONS: u32 = 3;
const PARALLELISM: u32 = 1;
const NONCE_LEN: usize = 24;
const CHECK: &[u8] = b"raptr backups key check";

/// What's in `raptr-key.json`: how to turn the password into the key, and a check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeyFile {
    pub version: u32,
    pub kdf: String,
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    /// Base64.
    pub salt: String,
    /// Base64: a known value encrypted with the key.
    pub check: String,
}

/// The key a destination's backups are encrypted with.
#[derive(Clone)]
pub(crate) struct Key {
    master: [u8; 32],
    cipher: XChaCha20Poly1305,
    names: [u8; 32],
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    bytes
}

fn wrong_password() -> Error {
    Error::InvalidState(
        "That password doesn't match the one these backups were encrypted with.".into(),
    )
}

impl Key {
    pub fn from_master(master: [u8; 32]) -> Self {
        let enc = blake3::derive_key("raptr backups 2026-12 encryption", &master);
        let names = blake3::derive_key("raptr backups 2026-12 chunk names", &master);
        Self {
            master,
            cipher: XChaCha20Poly1305::new(&enc.into()),
            names,
        }
    }

    /// The master key, base64, to keep on this computer.
    pub fn export(&self) -> String {
        B64.encode(self.master)
    }

    pub fn import(text: &str) -> Result<Self> {
        let bytes = B64
            .decode(text)
            .ok()
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .ok_or_else(|| Error::Other("the saved encryption key is damaged".into()))?;
        Ok(Self::from_master(bytes))
    }

    /// A new key from a password: the key file to store at the destination, and the key.
    pub fn create(password: &str) -> Result<(KeyFile, Self)> {
        let salt: [u8; 16] = random();
        let master = derive(password, &salt, MEMORY_KIB, ITERATIONS, PARALLELISM)?;
        let key = Self::from_master(master);
        let file = KeyFile {
            version: 1,
            kdf: "argon2id".into(),
            memory_kib: MEMORY_KIB,
            iterations: ITERATIONS,
            parallelism: PARALLELISM,
            salt: B64.encode(salt),
            check: B64.encode(key.seal(CHECK)),
        };
        Ok((file, key))
    }

    /// The key from a password and the destination's key file. A wrong password is an
    /// error saying so.
    pub fn unlock(file: &KeyFile, password: &str) -> Result<Self> {
        if file.version != 1 || file.kdf != "argon2id" {
            return Err(Error::InvalidState(
                "These backups were encrypted by a newer version of Raptr. Update Raptr to use them."
                    .into(),
            ));
        }
        // Bounds, so a tampered file can't make Raptr allocate gigabytes.
        if !(8..=1024 * 1024).contains(&file.memory_kib)
            || !(1..=16).contains(&file.iterations)
            || !(1..=16).contains(&file.parallelism)
        {
            return Err(Error::Other(format!("{KEY_FILE} is damaged")));
        }
        let salt = B64
            .decode(&file.salt)
            .map_err(|_| Error::Other(format!("{KEY_FILE} is damaged")))?;
        let master = derive(
            password,
            &salt,
            file.memory_kib,
            file.iterations,
            file.parallelism,
        )?;
        let key = Self::from_master(master);
        if key.matches(file) {
            Ok(key)
        } else {
            Err(wrong_password())
        }
    }

    /// Whether this is the key the key file was made with.
    pub fn matches(&self, file: &KeyFile) -> bool {
        B64.decode(&file.check)
            .ok()
            .and_then(|sealed| self.open(&sealed).ok())
            .is_some_and(|plain| plain == CHECK)
    }

    /// Nonce, then ciphertext.
    pub fn seal(&self, plain: &[u8]) -> Vec<u8> {
        let nonce: [u8; NONCE_LEN] = random();
        let sealed = self
            .cipher
            .encrypt(&XNonce::from(nonce), plain)
            .expect("encrypting in memory doesn't fail");
        let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        out
    }

    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>> {
        let damaged = || {
            Error::Other(
                "a backup at the destination couldn't be decrypted (damaged, or encrypted with \
                 another password)"
                    .into(),
            )
        };
        if sealed.len() < NONCE_LEN {
            return Err(damaged());
        }
        let (nonce, body) = sealed.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| damaged())?;
        self.cipher
            .decrypt(&XNonce::from(nonce), body)
            .map_err(|_| damaged())
    }

    /// A chunk's name at the destination: a keyed hash of its content hash.
    pub fn chunk_name(&self, hash: &str) -> String {
        blake3::keyed_hash(&self.names, hash.as_bytes())
            .to_hex()
            .to_string()
    }
}

fn derive(
    password: &str,
    salt: &[u8],
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
) -> Result<[u8; 32]> {
    let params = argon2::Params::new(memory_kib, iterations, lanes, Some(32))
        .map_err(|e| Error::Other(format!("couldn't set up encryption: {e}")))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    argon
        .hash_password_into(password.as_bytes(), salt, &mut out)
        .map_err(|e| Error::Other(format!("couldn't set up encryption: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_wrong_password() {
        let (file, key) = Key::create("correct horse").unwrap();
        assert_eq!(file.memory_kib, 64 * 1024);
        let sealed = key.seal(b"hello");
        assert_ne!(&sealed[NONCE_LEN..], b"hello");
        assert_eq!(key.open(&sealed).unwrap(), b"hello");
        // The same plaintext seals differently each time (random nonces).
        assert_ne!(key.seal(b"hello"), sealed);
        // Tampering is caught.
        let mut bad = sealed.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(key.open(&bad).is_err());

        let again = Key::unlock(&file, "correct horse").unwrap();
        assert_eq!(again.open(&sealed).unwrap(), b"hello");
        assert_eq!(again.chunk_name("ab"), key.chunk_name("ab"));
        let wrong = Key::unlock(&file, "wrong").unwrap_err();
        assert!(wrong.to_string().contains("doesn't match"), "{wrong}");

        // Saved locally and loaded back.
        let loaded = Key::import(&key.export()).unwrap();
        assert!(loaded.matches(&file));
        assert_eq!(loaded.open(&sealed).unwrap(), b"hello");

        // Names don't reveal hashes, and differ between keys.
        let (_, other) = Key::create("another").unwrap();
        let hash = "0".repeat(64);
        assert_ne!(key.chunk_name(&hash), hash);
        assert_ne!(key.chunk_name(&hash), other.chunk_name(&hash));
        assert!(!other.matches(&file));
    }
}

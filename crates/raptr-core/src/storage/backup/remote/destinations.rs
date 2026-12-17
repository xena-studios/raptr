//! Destinations: the places backups are copied to, shared by every server, saved in
//! `<data>/backup-destinations.json` (readable only by this user: it holds S3 keys and
//! encryption keys, which are never sent back to the app).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::crypto::{KEY_FILE, Key, KeyFile};
use super::repo::{REPO_FILE, Repo};
use super::store::{FolderStore, ObjectStoreBackend, Store, s3_error};
use crate::protocol::{
    Destination, DestinationInput, DestinationKind, DestinationTest, S3Input, S3View,
};
use crate::storage::paths::Paths;
use crate::{Error, Result};

const FILE: &str = "backup-destinations.json";
const DEFAULT_PREFIX: &str = "raptr";

/// Reading, changing and writing the file never interleave.
static WRITE: Mutex<()> = Mutex::new(());

/// Its `Debug` leaves the encryption key and the S3 secret out.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Saved {
    pub id: String,
    pub name: String,
    pub kind: DestinationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s3: Option<S3Saved>,
    /// The encryption key (base64), when backups there are encrypted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// A copy of the destination's `raptr-key.json`, to put back if it goes missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<KeyFile>,
    /// What a newer Raptr saved that this one doesn't know, kept as it is.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct S3Saved {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub path_style: bool,
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("folder", &self.folder)
            .field("s3", &self.s3)
            .field("key", &self.key.as_ref().map(|_| "‹hidden›"))
            .field("key_file", &self.key_file.is_some())
            .finish()
    }
}

impl std::fmt::Debug for S3Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Saved")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("access_key_id", &self.access_key_id)
            .field("secret_access_key", &"‹hidden›")
            .field("path_style", &self.path_style)
            .finish()
    }
}

#[derive(Default, Serialize, Deserialize)]
struct DestinationsFile {
    #[serde(default)]
    destinations: Vec<Saved>,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

fn file_path(paths: &Paths) -> PathBuf {
    paths.root().join(FILE)
}

/// The saved destinations, for showing and using them. One that can't be read reads as
/// none here (and is logged); changing them fails instead (see [`update`]).
pub(crate) fn load(paths: &Paths) -> Vec<Saved> {
    read(paths).map(|f| f.destinations).unwrap_or_else(|e| {
        tracing::warn!("{e}");
        Vec::new()
    })
}

/// The file. Only a missing one is empty: one that can't be read is an error, so it's
/// never saved over (it holds S3 keys and encryption keys).
fn read(paths: &Paths) -> Result<DestinationsFile> {
    let path = file_path(paths);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| Error::Config {
            path: path.clone(),
            message: format!(
                "{e}\nIt holds your backup destinations and their keys, so Raptr won't change \
                 it. Fix it, or put back {FILE}.bak from the same folder."
            ),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DestinationsFile::default()),
        Err(e) => Err(Error::io("read", &path)(e)),
    }
}

/// Changes the saved list under the write lock. Fails, changing nothing, when the file
/// can't be read. The file before is kept as `backup-destinations.json.bak`.
pub(crate) fn update<T>(
    paths: &Paths,
    change: impl FnOnce(&mut Vec<Saved>) -> Result<T>,
) -> Result<T> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = read(paths)?;
    let out = change(&mut file.destinations)?;
    let json = serde_json::to_vec_pretty(&file).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::keep_bak(&file_path(paths))?;
    write_private(&file_path(paths), &json)?;
    Ok(out)
}

/// Writes through a new temporary file that only this user can read, then renames it.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
    }
    // A fresh random name: a fixed one could be left by a process that crashed and whose
    // id came round again, or be planted by someone else.
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).expect("the system has a random number source");
    let tmp = path.with_file_name(format!(".{FILE}.{}.tmp", hex::encode(nonce)));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::io("write", &tmp)(e));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::io("write", path)(e)
    })
}

pub(crate) fn find(paths: &Paths, id: &str) -> Result<Saved> {
    read(paths)?
        .destinations
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| {
            Error::InvalidState(format!(
                "There's no destination \"{id}\" any more. Pick one from the list."
            ))
        })
}

impl Saved {
    pub fn encrypted(&self) -> bool {
        self.key.is_some()
    }

    pub fn store(&self) -> Result<Arc<dyn Store>> {
        match self.kind {
            DestinationKind::Folder => {
                let folder = self.folder.as_deref().unwrap_or_default();
                Ok(Arc::new(FolderStore::new(PathBuf::from(folder))))
            }
            DestinationKind::S3 => {
                let s3 = self
                    .s3
                    .as_ref()
                    .ok_or_else(|| Error::Other("the destination has no S3 settings".into()))?;
                Ok(Arc::new(ObjectStoreBackend::new(
                    s3_client(s3)?,
                    &s3.prefix,
                )))
            }
        }
    }

    pub fn key(&self) -> Result<Option<Key>> {
        self.key.as_deref().map(Key::import).transpose()
    }

    /// The server's backups there, as this computer made them.
    pub fn repo(&self, paths: &Paths, server: &str) -> Result<Repo> {
        let machine = super::repo::machine_id(paths)?;
        Ok(Repo::new(self.store()?, &machine, server, self.key()?))
    }

    pub fn view(&self, servers: Vec<String>) -> Destination {
        Destination {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind,
            folder: self.folder.clone(),
            s3: self.s3.as_ref().map(|s| S3View {
                endpoint: s.endpoint.clone(),
                region: s.region.clone(),
                bucket: s.bucket.clone(),
                prefix: s.prefix.clone(),
                access_key_id: s.access_key_id.clone(),
                path_style: s.path_style,
            }),
            encrypted: self.encrypted(),
            servers,
        }
    }
}

// S3 ---------------------------------------------------------------------------------

fn s3_client(s3: &S3Saved) -> Result<Arc<dyn object_store::ObjectStore>> {
    let url = reqwest::Url::parse(&s3.endpoint)
        .map_err(|_| Error::InvalidState("The endpoint isn't a web address.".into()))?;
    let endpoint = if s3.path_style {
        s3.endpoint.trim_end_matches('/').to_string()
    } else {
        // Virtual-hosted: the bucket goes in front of the host.
        let host = url.host_str().unwrap_or_default();
        let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        format!("{}://{}.{host}{port}", url.scheme(), s3.bucket)
    };
    let options = object_store::ClientOptions::new()
        .with_allow_http(url.scheme() == "http")
        .with_connect_timeout(Duration::from_secs(10))
        .with_timeout(Duration::from_secs(120));
    let retry = object_store::RetryConfig {
        max_retries: 3,
        retry_timeout: Duration::from_secs(60),
        ..Default::default()
    };
    super::super::install_tls_provider();
    let store = object_store::aws::AmazonS3Builder::new()
        .with_endpoint(endpoint)
        .with_region(&s3.region)
        .with_bucket_name(&s3.bucket)
        .with_access_key_id(&s3.access_key_id)
        .with_secret_access_key(&s3.secret_access_key)
        .with_virtual_hosted_style_request(!s3.path_style)
        .with_client_options(options)
        .with_retry(retry)
        .build()
        .map_err(s3_error)?;
    Ok(Arc::new(store))
}

/// The region an endpoint is in: `s3.<region>.amazonaws.com` (and the same shape at
/// Backblaze and Wasabi), `auto` for Cloudflare R2, otherwise `us-east-1`.
pub(crate) fn region_for(endpoint: &str) -> String {
    let host = reqwest::Url::parse(endpoint)
        .ok()
        .and_then(|u| u.host_str().map(str::to_lowercase))
        .unwrap_or_default();
    if host.ends_with(".r2.cloudflarestorage.com") || host == "r2.cloudflarestorage.com" {
        return "auto".into();
    }
    let labels: Vec<&str> = host.split('.').collect();
    // s3.<region>.amazonaws.com, <bucket>.s3.<region>.amazonaws.com,
    // s3.dualstack.<region>.amazonaws.com, s3-<region>.amazonaws.com,
    // s3.<region>.backblazeb2.com, s3.<region>.wasabisys.com.
    let known = ["amazonaws.com", "backblazeb2.com", "wasabisys.com"];
    if known.iter().any(|k| host.ends_with(k))
        && let Some(i) = labels
            .iter()
            .position(|l| *l == "s3" || l.starts_with("s3-"))
    {
        if let Some(region) = labels[i].strip_prefix("s3-")
            && region != "external-1"
        {
            return region.to_string();
        }
        let next = labels.get(i + 1).copied().unwrap_or_default();
        let next = if next == "dualstack" {
            labels.get(i + 2).copied().unwrap_or_default()
        } else {
            next
        };
        let is_region = next.contains('-') && !known.iter().any(|k| k.starts_with(next));
        if is_region {
            return next.to_string();
        }
    }
    "us-east-1".into()
}

fn is_aws(endpoint: &str) -> bool {
    reqwest::Url::parse(endpoint)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.to_lowercase().ends_with(".amazonaws.com"))
        })
        .unwrap_or(false)
}

// Checking and saving ------------------------------------------------------------------

fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidState(message.into())
}

/// The input as a destination to save (with no key yet), and the password.
fn resolve(paths: &Paths, input: &DestinationInput) -> Result<(Saved, Option<Saved>)> {
    let existing = match &input.id {
        Some(id) => Some(find(paths, id)?),
        None => None,
    };
    let name = input.name.trim();
    if name.is_empty() {
        return Err(invalid("Give the destination a name."));
    }
    if name.chars().count() > 60 {
        return Err(invalid("Keep the name under 60 characters."));
    }
    if let Some(old) = &existing
        && old.kind != input.kind
    {
        return Err(invalid(
            "A destination can't change between a folder and S3. Add a new one instead.",
        ));
    }
    let mut saved = Saved {
        id: existing.as_ref().map(|e| e.id.clone()).unwrap_or_default(),
        name: name.to_string(),
        kind: input.kind,
        folder: None,
        s3: None,
        key: existing.as_ref().and_then(|e| e.key.clone()),
        key_file: existing.as_ref().and_then(|e| e.key_file.clone()),
        extra: existing
            .as_ref()
            .map(|e| e.extra.clone())
            .unwrap_or_default(),
    };
    match input.kind {
        DestinationKind::Folder => {
            let folder = input
                .folder
                .as_deref()
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .ok_or_else(|| invalid("Choose a folder."))?;
            let path = Path::new(folder);
            if !path.is_absolute() {
                return Err(invalid("Choose a folder by its full path."));
            }
            if !path.is_dir() {
                return Err(invalid(if path.exists() {
                    "That's a file, not a folder. Choose a folder."
                } else {
                    "That folder doesn't exist. If it's on a drive, plug the drive in; or choose \
                     another folder."
                }));
            }
            if path.starts_with(paths.root()) {
                return Err(invalid(
                    "Choose a folder outside Raptr's own data folder (an external drive or a \
                     NAS is best).",
                ));
            }
            saved.folder = Some(folder.to_string());
        }
        DestinationKind::S3 => {
            let s3 = input
                .s3
                .as_ref()
                .ok_or_else(|| invalid("Fill in the S3 settings."))?;
            saved.s3 = Some(resolve_s3(
                s3,
                existing.as_ref().and_then(|e| e.s3.as_ref()),
            )?);
        }
    }
    Ok((saved, existing))
}

fn resolve_s3(input: &S3Input, existing: Option<&S3Saved>) -> Result<S3Saved> {
    let endpoint = input.endpoint.trim().trim_end_matches('/').to_string();
    let endpoint = if endpoint.contains("://") || endpoint.is_empty() {
        endpoint
    } else {
        format!("https://{endpoint}")
    };
    match reqwest::Url::parse(&endpoint) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => {}
        _ => {
            return Err(invalid(
                "Enter the service's endpoint, like https://s3.us-west-004.backblazeb2.com.",
            ));
        }
    }
    let bucket = input.bucket.trim();
    if bucket.is_empty() || bucket.contains('/') {
        return Err(invalid("Enter the bucket's name (just the name)."));
    }
    let access_key_id = input.access_key_id.trim();
    if access_key_id.is_empty() {
        return Err(invalid("Enter the access key ID."));
    }
    let secret = match input
        .secret_access_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(secret) => secret.to_string(),
        None => existing
            .map(|e| e.secret_access_key.clone())
            .ok_or_else(|| invalid("Enter the secret key."))?,
    };
    let prefix = input
        .prefix
        .as_deref()
        .map(|p| p.trim().trim_matches('/'))
        .unwrap_or(DEFAULT_PREFIX)
        .to_string();
    if prefix.split('/').any(|p| p == ".." || p == ".") || prefix.contains("//") {
        return Err(invalid(
            "Use a plain folder name for the prefix, like raptr.",
        ));
    }
    let region = input
        .region
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| region_for(&endpoint));
    Ok(S3Saved {
        path_style: input.path_style.unwrap_or(!is_aws(&endpoint)),
        endpoint,
        region,
        bucket: bucket.to_string(),
        prefix,
        access_key_id: access_key_id.to_string(),
        secret_access_key: secret,
    })
}

/// A checked destination, ready to save.
struct Checked {
    saved: Saved,
    found: Vec<String>,
    /// A key file to write there on saving (a new password, or the saved copy).
    write_key_file: Option<KeyFile>,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Other(format!("a background task failed: {e}")))?
}

fn folder_error(saved: &Saved, e: Error) -> Error {
    match (&saved.kind, &e) {
        (DestinationKind::Folder, Error::Io { source, .. }) => match source.kind() {
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
                invalid(
                    "Raptr can't write to that folder. Check it isn't read-only and that Raptr \
                     is allowed to use it (on a Mac: System Settings → Privacy & Security → \
                     Files and Folders).",
                )
            }
            std::io::ErrorKind::NotFound => {
                invalid("That folder isn't there any more. If it's on a drive, plug the drive in.")
            }
            _ => invalid(format!("Raptr couldn't use that folder: {source}.")),
        },
        _ => e,
    }
}

async fn check(paths: &Paths, input: &DestinationInput) -> Result<Checked> {
    let (mut saved, existing) = resolve(paths, input)?;
    let password = input
        .password
        .as_deref()
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    if let Some(password) = &password {
        if existing.as_ref().is_some_and(|e| !e.encrypted()) {
            return Err(invalid(
                "Encryption can only be turned on when adding a destination. Add a new one \
                 with a password instead.",
            ));
        }
        if existing.is_none() && password.chars().count() < 8 {
            return Err(invalid("Use a password of at least 8 characters."));
        }
    }
    let store = saved.store()?;

    // Write, read back and delete a test file.
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).expect("random numbers");
    let probe = format!(".raptr-test-{}", hex::encode(nonce));
    let body = format!("Raptr checked it can store backups here ({probe}).").into_bytes();
    store
        .put(&probe, body.clone())
        .await
        .map_err(|e| folder_error(&saved, e))?;
    let read = store.get(&probe).await.map_err(|e| folder_error(&saved, e));
    let deleted = store
        .delete(&probe)
        .await
        .map_err(|e| folder_error(&saved, e));
    if read?.as_deref() != Some(&body[..]) {
        return Err(invalid(
            "Raptr wrote a test file there but couldn't read it back the same.",
        ));
    }
    deleted?;

    // Encryption: one key file for the whole destination.
    let key_file: Option<KeyFile> = match store.get(KEY_FILE).await? {
        Some(bytes) => Some(serde_json::from_slice(&bytes).map_err(|_| {
            invalid(format!(
                "There's a {KEY_FILE} here Raptr can't read. Choose another place."
            ))
        })?),
        None => None,
    };
    let mut write_key_file = None;
    let existing_key = match &existing {
        Some(e) => e.key()?,
        None => None,
    };
    match (existing_key, password, key_file) {
        // A destination already set up with a key.
        (Some(key), _, Some(file)) => {
            if !key.matches(&file) {
                return Err(invalid(
                    "The backups here are encrypted with a different password than this \
                     destination's. Choose another place, or add it as a new destination with \
                     that password.",
                ));
            }
        }
        (Some(_), _, None) => write_key_file = saved.key_file.clone(),
        // New, with a password: unlock what's there, or make a key.
        (None, Some(password), Some(file)) => {
            let unlocked = blocking({
                let file = file.clone();
                move || Key::unlock(&file, &password)
            })
            .await?;
            saved.key = Some(unlocked.export());
            saved.key_file = Some(file);
        }
        (None, Some(password), None) => {
            let (file, key) = blocking(move || Key::create(&password)).await?;
            saved.key = Some(key.export());
            saved.key_file = Some(file.clone());
            write_key_file = Some(file);
        }
        (None, None, Some(_)) => {
            return Err(invalid(
                "Backups here are encrypted with a password. Enter it to use this place.",
            ));
        }
        (None, None, None) => {}
    }

    // Backups already there, from this computer or another.
    // (`<machine-id>/<server-id>/repo.json`; see [`super::repo`].)
    let mut found = Vec::new();
    for machine in store.folders("").await? {
        if !super::repo::is_machine_id(&machine) {
            continue;
        }
        for server in store.folders(&machine).await? {
            if store
                .exists(&format!("{machine}/{server}/{REPO_FILE}"))
                .await?
            {
                found.push(server);
            }
        }
    }
    found.sort();
    found.dedup();
    Ok(Checked {
        saved,
        found,
        write_key_file,
    })
}

/// Checks a destination works: writes, reads and deletes a test file, checks the
/// password against backups already there, and lists the servers with backups there.
pub(crate) async fn test(paths: &Paths, input: &DestinationInput) -> DestinationTest {
    match check(paths, input).await {
        Ok(checked) => DestinationTest {
            ok: true,
            message: match checked.found.len() {
                0 => "It works: Raptr can store backups here.".into(),
                1 => "It works. There are backups of 1 server here already.".into(),
                n => format!("It works. There are backups of {n} servers here already."),
            },
            found: checked.found,
        },
        Err(e) => DestinationTest {
            ok: false,
            message: e.to_string(),
            found: Vec::new(),
        },
    }
}

/// Adds or changes a destination after checking it works.
pub(crate) async fn save(paths: &Paths, input: &DestinationInput) -> Result<Saved> {
    let checked = check(paths, input).await?;
    let mut saved = checked.saved;
    if let Some(file) = checked.write_key_file {
        let json = serde_json::to_vec_pretty(&file).expect("serializes");
        saved.store()?.put(KEY_FILE, json).await?;
    }
    update(paths, |all| {
        if saved.id.is_empty() {
            saved.id = new_id(&saved.name, all);
        }
        match all.iter_mut().find(|d| d.id == saved.id) {
            Some(old) => *old = saved.clone(),
            None => all.push(saved.clone()),
        }
        Ok(saved.clone())
    })
}

/// "Backblaze" → `backblaze`, then `backblaze-2`.
fn new_id(name: &str, all: &[Saved]) -> String {
    let mut base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = base.trim_matches('-').chars().take(30).collect::<String>();
    let base = if base.is_empty() || base == "local" {
        "destination".to_string()
    } else {
        base
    };
    let mut id = base.clone();
    let mut n = 2;
    while all.iter().any(|d| d.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_come_from_endpoints() {
        let cases = [
            ("https://s3.us-west-2.amazonaws.com", "us-west-2"),
            ("https://s3.amazonaws.com", "us-east-1"),
            ("https://s3-eu-west-1.amazonaws.com", "eu-west-1"),
            (
                "https://s3.dualstack.ap-south-1.amazonaws.com",
                "ap-south-1",
            ),
            ("https://s3.us-west-004.backblazeb2.com", "us-west-004"),
            ("https://s3.eu-central-2.wasabisys.com", "eu-central-2"),
            ("https://s3.wasabisys.com", "us-east-1"),
            ("https://abc123.r2.cloudflarestorage.com", "auto"),
            ("http://localhost:9000", "us-east-1"),
            ("https://minio.example.com", "us-east-1"),
        ];
        for (endpoint, region) in cases {
            assert_eq!(region_for(endpoint), region, "{endpoint}");
        }
        assert!(is_aws("https://s3.us-west-2.amazonaws.com"));
        assert!(!is_aws("https://s3.us-west-004.backblazeb2.com"));
    }

    fn s3_input() -> S3Input {
        S3Input {
            endpoint: "s3.us-west-004.backblazeb2.com/".into(),
            region: None,
            bucket: "my-bucket".into(),
            prefix: None,
            access_key_id: "key".into(),
            secret_access_key: Some("secret".into()),
            path_style: None,
        }
    }

    #[test]
    fn s3_settings_are_filled_in() {
        let s = resolve_s3(&s3_input(), None).unwrap();
        assert_eq!(s.endpoint, "https://s3.us-west-004.backblazeb2.com");
        assert_eq!(s.region, "us-west-004");
        assert_eq!(s.prefix, "raptr");
        assert!(s.path_style);
        // Building the client doesn't touch the network.
        s3_client(&s).unwrap();
        let virtual_hosted = S3Saved {
            path_style: false,
            ..s.clone()
        };
        s3_client(&virtual_hosted).unwrap();
        // Debug output (logs, panics) never shows the secret or the encryption key.
        let saved = Saved {
            id: "b2".into(),
            name: "B2".into(),
            kind: DestinationKind::S3,
            folder: None,
            s3: Some(s.clone()),
            key: Some("the-encryption-key".into()),
            key_file: None,
            extra: Default::default(),
        };
        let shown = format!("{saved:?}");
        assert!(shown.contains("my-bucket"), "{shown}");
        assert!(
            !shown.contains("secret\"") && !shown.contains("the-encryption-key"),
            "{shown}"
        );

        // Leaving the secret out keeps the saved one; a new one has to give it.
        let mut input = s3_input();
        input.secret_access_key = None;
        assert_eq!(
            resolve_s3(&input, Some(&s)).unwrap().secret_access_key,
            "secret"
        );
        assert!(resolve_s3(&input, None).is_err());
        input.endpoint = "".into();
        assert!(resolve_s3(&input, Some(&s)).is_err());
    }

    #[test]
    fn ids_are_unique() {
        let saved = |id: &str| Saved {
            id: id.into(),
            name: id.into(),
            kind: DestinationKind::Folder,
            folder: None,
            s3: None,
            key: None,
            key_file: None,
            extra: Default::default(),
        };
        assert_eq!(new_id("Backblaze B2", &[]), "backblaze-b2");
        assert_eq!(
            new_id("Backblaze B2", &[saved("backblaze-b2")]),
            "backblaze-b2-2"
        );
        assert_eq!(new_id("local", &[]), "destination");
        assert_eq!(new_id("!!", &[]), "destination");
    }

    #[tokio::test]
    async fn folders_are_checked_and_saved_privately() {
        let data = tempfile::tempdir().unwrap();
        let paths = Paths::at(data.path().to_path_buf());
        let drive = tempfile::tempdir().unwrap();
        let input = |folder: &str, password: Option<&str>| DestinationInput {
            id: None,
            name: "External drive".into(),
            kind: DestinationKind::Folder,
            folder: Some(folder.into()),
            s3: None,
            password: password.map(str::to_string),
            confirm: false,
        };
        // Absolute on every system ("/no/such" has no drive on Windows).
        let nowhere = drive.path().join("no").join("such").join("folder");
        let missing = test(&paths, &input(&nowhere.to_string_lossy(), None)).await;
        assert!(!missing.ok);
        assert!(
            missing.message.contains("doesn't exist"),
            "{}",
            missing.message
        );
        let relative = test(&paths, &input("relative", None)).await;
        assert!(!relative.ok);

        let folder = drive.path().to_string_lossy().into_owned();
        let ok = test(&paths, &input(&folder, None)).await;
        assert!(ok.ok, "{}", ok.message);
        assert!(ok.found.is_empty());
        // The probe is gone.
        assert_eq!(std::fs::read_dir(drive.path()).unwrap().count(), 0);

        let saved = save(&paths, &input(&folder, Some("a long password")))
            .await
            .unwrap();
        assert_eq!(saved.id, "external-drive");
        assert!(saved.encrypted());
        assert!(drive.path().join(KEY_FILE).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(file_path(&paths))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let view = saved.view(vec![]);
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains(saved.key.as_deref().unwrap()));

        // Another destination at the same place needs the same password.
        let wrong = test(&paths, &input(&folder, Some("not the password"))).await;
        assert!(!wrong.ok);
        assert!(wrong.message.contains("doesn't match"), "{}", wrong.message);
        let none = test(&paths, &input(&folder, None)).await;
        assert!(!none.ok);
        assert!(none.message.contains("encrypted"), "{}", none.message);
        let right = test(&paths, &input(&folder, Some("a long password"))).await;
        assert!(right.ok, "{}", right.message);

        // Changing it keeps its key; turning encryption on later isn't allowed.
        let mut rename = input(&folder, None);
        rename.id = Some(saved.id.clone());
        rename.name = "Drive".into();
        let renamed = save(&paths, &rename).await.unwrap();
        assert_eq!(renamed.key, saved.key);
        assert_eq!(load(&paths).len(), 1);
        assert_eq!(load(&paths)[0].name, "Drive");
    }

    #[test]
    fn a_file_that_cant_be_read_is_never_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let damaged = r#"{"destinations":[{"id":"b2","name":"B2","kind":"s3","s3":{"#;
        std::fs::write(file_path(&paths), damaged).unwrap();
        assert!(load(&paths).is_empty());
        assert!(find(&paths, "b2").is_err());
        let changed = update(&paths, |all| {
            all.clear();
            Ok(())
        });
        assert!(changed.is_err());
        assert_eq!(std::fs::read_to_string(file_path(&paths)).unwrap(), damaged);
    }

    #[test]
    fn saving_keeps_unknown_fields_and_the_file_before() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let before = r#"{"destinations":[{"id":"usb","name":"USB","kind":"folder","folder":"/x","later":true}],"also":1}"#;
        std::fs::write(file_path(&paths), before).unwrap();
        update(&paths, |all| {
            all[0].name = "Drive".into();
            Ok(())
        })
        .unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(file_path(&paths)).unwrap()).unwrap();
        assert_eq!(saved["destinations"][0]["later"], true);
        assert_eq!(saved["destinations"][0]["name"], "Drive");
        assert_eq!(saved["also"], 1);
        let bak = dir.path().join(format!("{FILE}.bak"));
        assert_eq!(std::fs::read_to_string(bak).unwrap(), before);
    }
}

//! "Download from URL": checking the address (public hosts only), naming the file,
//! and streaming it into the server's folder with progress.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Local;

use crate::storage::paths::Paths;
use crate::{Error, Result};

use super::{check_name, free_name, join_inside, join_rel, resolve};

/// The biggest file "Download from URL" fetches.
pub const MAX_DOWNLOAD_BYTES: u64 = 10 * 1024 * 1024 * 1024;
const MAX_URL_CHARS: usize = 2048;
const MAX_REDIRECTS: usize = 5;
/// Downloads are written to a hidden file with this prefix, then renamed.
const PARTIAL_PREFIX: &str = ".raptr-download-";

/// How far a download from a URL has got.
#[derive(Debug, Clone)]
pub struct UrlDownloadProgress {
    /// The name it will get (it may still change if that's taken when it finishes).
    pub name: String,
    pub done: u64,
    pub total: Option<u64>,
}

/// Checks an address a person typed: http(s) only, no username or password, not too
/// long. Where it points is checked separately, after looking it up.
pub fn check_download_url(url: &str) -> Result<reqwest::Url> {
    let url = url.trim();
    if url.is_empty() {
        return Err(Error::InvalidState("Enter an address.".into()));
    }
    if url.chars().count() > MAX_URL_CHARS {
        return Err(Error::InvalidState(
            "That address is too long (2048 characters at most).".into(),
        ));
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| Error::InvalidState("That isn't a web address.".into()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::InvalidState(
            "Addresses must start with http:// or https://".into(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(Error::InvalidState(
            "Addresses with a username or password aren't allowed.".into(),
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(Error::InvalidState("That address has no host.".into()));
    }
    Ok(parsed)
}

/// Whether an address is on the public internet (not this computer, the local
/// network, link-local, multicast or reserved).
pub fn is_public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            !(v4.is_unspecified()
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                || (a == 100 && (64..128).contains(&b)) // carrier-grade NAT
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (b == 18 || b == 19)) // benchmarking
                || a >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let seg = v6.segments();
            // NAT64 (64:ff9b::/96) carries an IPv4 address in its last 32 bits.
            if seg[0] == 0x64 && seg[1] == 0xff9b && seg[2..6] == [0, 0, 0, 0] {
                let v4 = std::net::Ipv4Addr::new(
                    (seg[6] >> 8) as u8,
                    seg[6] as u8,
                    (seg[7] >> 8) as u8,
                    seg[7] as u8,
                );
                return is_public_ip(IpAddr::V4(v4));
            }
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // unique local
                || (seg[0] & 0xffc0) == 0xfe80 // link-local
                || (seg[0] & 0xffc0) == 0xfec0 // site-local (old)
                || (seg[0] == 0x2001 && seg[1] == 0x0db8) // documentation
                || seg[..6] == [0, 0, 0, 0, 0, 0]) // IPv4-compatible (old)
        }
    }
}

/// Looks the address's host up and returns where to connect, refusing anything that
/// isn't public. The download then connects to exactly these addresses.
async fn public_addrs(url: &reqwest::Url) -> Result<Vec<std::net::SocketAddr>> {
    let host = url
        .host_str()
        .ok_or_else(|| Error::InvalidState("That address has no host.".into()))?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<std::net::SocketAddr> = tokio::task::spawn_blocking(move || {
        use std::net::ToSocketAddrs;
        (host.as_str(), port)
            .to_socket_addrs()
            .map(|a| a.collect::<Vec<_>>())
    })
    .await
    .map_err(|e| Error::Other(format!("lookup failed: {e}")))?
    .map_err(|_| Error::InvalidState("Couldn't find that address.".into()))?;
    if addrs.is_empty() {
        return Err(Error::InvalidState("Couldn't find that address.".into()));
    }
    if addrs.iter().any(|a| !is_public_ip(a.ip())) {
        return Err(Error::InvalidState(
            "That address is on this computer or a private network. Only public addresses can be downloaded from.".into(),
        ));
    }
    Ok(addrs)
}

/// Decodes `%xx` in a URL path part.
pub(super) fn percent_decode(text: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        (b as char).to_digit(16).map(|d| d as u8)
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The name a download gets: the one given, or the address's last path part.
pub fn download_name(url: &reqwest::Url, name: Option<&str>) -> Result<String> {
    let given = name.map(str::trim).filter(|n| !n.is_empty());
    let name = match given {
        Some(name) => name.to_string(),
        None => {
            let last = url
                .path_segments()
                .and_then(|mut s| s.next_back())
                .map(percent_decode)
                .unwrap_or_default();
            let last = last.trim().to_string();
            if last.is_empty() || last == "." || last == ".." {
                return Err(Error::InvalidState(
                    "That address doesn't end in a file name. Give it a name.".into(),
                ));
            }
            last
        }
    };
    let name = check_name(&name)?;
    if name.starts_with(PARTIAL_PREFIX) {
        return Err(Error::InvalidState("Choose another name.".into()));
    }
    Ok(name.to_string())
}

/// A name in `dir` that isn't taken: "name.ext", then "name (2).ext", …
pub(super) fn free_download_name(dir: &Path, name: &str) -> String {
    free_name(dir, name, |stem, n, ext| format!("{stem} ({}){ext}", n + 1))
}

/// GETs a checked address (see [`check_download_url`]) from public hosts only,
/// following redirects by hand and checking each hop's address the same way.
pub(crate) async fn get_public(
    mut url: reqwest::Url,
    http_timeout: std::time::Duration,
    stopped: &(dyn Fn() -> bool + Send + Sync),
) -> Result<reqwest::Response> {
    let mut response = None;
    for _ in 0..=MAX_REDIRECTS {
        if stopped() {
            return Err(Error::InvalidState("Cancelled.".into()));
        }
        let addrs = public_addrs(&url).await?;
        let mut builder = reqwest::Client::builder()
            .user_agent(crate::USER_AGENT)
            .connect_timeout(http_timeout)
            .read_timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy();
        // Pin a name to the addresses just checked, so it can't be looked up again
        // to somewhere else. (IP addresses are used as they are.)
        if let Some(host) = url.host_str()
            && !host.starts_with('[')
            && host.parse::<std::net::IpAddr>().is_err()
        {
            builder = builder.resolve_to_addrs(host, &addrs);
        }
        let client = builder.build()?;
        // Waiting for the server to answer can take a while: keep checking for Stop.
        let send = client.get(url.clone()).send();
        tokio::pin!(send);
        let r = loop {
            if stopped() {
                return Err(Error::InvalidState("Cancelled.".into()));
            }
            match tokio::time::timeout(std::time::Duration::from_millis(500), &mut send).await {
                Ok(r) => break r?,
                Err(_) => continue,
            }
        };
        if r.status().is_redirection() {
            let location = r
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .ok_or_else(|| Error::InvalidState("The server sent a bad redirect.".into()))?;
            let next = url
                .join(location)
                .map_err(|_| Error::InvalidState("The server sent a bad redirect.".into()))?;
            url = check_download_url(next.as_str())?;
            continue;
        }
        response = Some(r.error_for_status()?);
        break;
    }
    response.ok_or_else(|| Error::InvalidState("Too many redirects.".into()))
}

/// Downloads `url` into `dir` of the server's files. Returns where it went. Setting
/// `cancel` stops it (within half a second), removing what it had written.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_url(
    http_timeout: std::time::Duration,
    paths: &Paths,
    id: &str,
    dir: &str,
    url: &str,
    name: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(UrlDownloadProgress) + Send + Sync),
) -> Result<String> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let stopped = || cancel.load(Ordering::Relaxed);
    let url = check_download_url(url)?;
    let folder = resolve(paths, id, dir)?;
    if !folder.is_dir() {
        return Err(Error::InvalidState("Download into a folder.".into()));
    }
    let wanted = download_name(&url, name)?;

    let response = get_public(url, http_timeout, &stopped).await?;
    let total = response.content_length();
    if total.is_some_and(|t| t > MAX_DOWNLOAD_BYTES) {
        return Err(Error::InvalidState(
            "That file is bigger than 10 GB.".into(),
        ));
    }

    let partial = folder.join(format!(
        "{PARTIAL_PREFIX}{}-{}",
        Local::now().format("%Y%m%d%H%M%S%3f"),
        std::process::id()
    ));
    let written = async {
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .await
            .map_err(Error::io("create", &partial))?;
        let mut done = 0u64;
        let mut last_report = 0u64;
        on_progress(UrlDownloadProgress {
            name: wanted.clone(),
            done,
            total,
        });
        let mut stream = response.bytes_stream();
        loop {
            if stopped() {
                return Err(Error::InvalidState("Cancelled.".into()));
            }
            // Wake up now and then to see whether it was cancelled.
            let next =
                tokio::time::timeout(std::time::Duration::from_millis(500), stream.next()).await;
            let chunk = match next {
                Err(_) => continue,
                Ok(None) => break,
                Ok(Some(chunk)) => chunk?,
            };
            done += chunk.len() as u64;
            if done > MAX_DOWNLOAD_BYTES {
                return Err(Error::InvalidState(
                    "That file is bigger than 10 GB.".into(),
                ));
            }
            file.write_all(&chunk)
                .await
                .map_err(Error::io("write", &partial))?;
            // Report every 256 KB, so the UI isn't flooded.
            if done - last_report >= 256 * 1024 {
                last_report = done;
                on_progress(UrlDownloadProgress {
                    name: wanted.clone(),
                    done,
                    total,
                });
            }
        }
        file.flush().await.map_err(Error::io("write", &partial))?;
        on_progress(UrlDownloadProgress {
            name: wanted.clone(),
            done,
            total,
        });
        Ok(())
    }
    .await;
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(e);
    }
    // Never replace: if the name was taken meanwhile, pick the next free one.
    let final_name = free_download_name(&folder, &wanted);
    let target = match join_inside(&folder, &final_name) {
        Ok(target) => target,
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&partial, &target) {
        let _ = std::fs::remove_file(&partial);
        return Err(Error::io("move", &target)(e));
    }
    Ok(join_rel(dir, &final_name))
}

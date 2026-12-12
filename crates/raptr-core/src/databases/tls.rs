//! Each host's own certificate authority, made the first time it's opened to other
//! computers, and the server certificate its engine uses, issued afresh at every start
//! (and when its names change) for the names and addresses clients use.
//!
//! - The CA's key is sealed with the passwords (`ca:<host>` in `secrets`); its
//!   certificate is public, in `<data>/databases/tls/<host>-ca.pem`, for "Download CA
//!   certificate".
//! - The server's key is made with its certificate and never kept outside the container
//!   (`/etc/raptr-tls`, the engine's user's only).
//!
//! Both are ECDSA P-256. TLS is the database's own, end to end: Raptr's forwarder only
//! checks who connects and that they start TLS.

use std::net::IpAddr;
use std::path::PathBuf;

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, SerialNumber,
};

use super::secrets;
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// How long the CA lasts: clients keep it, so long.
const CA_DAYS: i64 = 20 * 365;
/// How long a server certificate lasts. It's issued again at every start; under the 398
/// days some clients insist on.
const SERVER_DAYS: i64 = 397;

fn key_secret(host: &str) -> String {
    format!("ca:{host}")
}

/// Where the host's CA certificate is kept (public).
pub fn ca_file(paths: &Paths, host: &str) -> PathBuf {
    super::store::dir(paths)
        .join("tls")
        .join(format!("{host}-ca.pem"))
}

/// What to call the CA certificate when it's saved elsewhere.
pub fn ca_download_name(host: &str) -> String {
    format!("raptr-{host}-ca.pem")
}

/// Whether the host has its CA (it was opened to other computers once).
pub fn has_ca(paths: &Paths, host: &str) -> bool {
    ca_file(paths, host).exists()
}

/// The CA's name: the same each time it's rebuilt to sign, so certificates chain to it.
fn ca_params(host: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::OrganizationName, "Raptr");
    dn.push(DnType::CommonName, format!("Raptr database CA ({host})"));
    params.distinguished_name = dn;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Other(format!("Raptr couldn't make a certificate: {e}"))
}

fn serial() -> SerialNumber {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    // Positive, as X.509 wants.
    bytes[0] &= 0x7f;
    SerialNumber::from_slice(&bytes)
}

/// Valid from yesterday (for clocks a little behind) for `days`.
fn set_validity(params: &mut CertificateParams, days: i64) {
    use chrono::Datelike;
    let day = |d: chrono::DateTime<chrono::Utc>| {
        rcgen::date_time_ymd(d.year(), d.month() as u8, d.day() as u8)
    };
    let now = chrono::Utc::now();
    params.not_before = day(now - chrono::Duration::days(1));
    params.not_after = day(now + chrono::Duration::days(days));
}

/// The host's CA certificate (PEM), made the first time.
pub fn ensure_ca(paths: &Paths, host: &str) -> Result<String> {
    let file = ca_file(paths, host);
    if let Ok(pem) = std::fs::read_to_string(&file)
        && secrets::get(paths, &key_secret(host))?.is_some()
    {
        return Ok(pem);
    }
    let key = KeyPair::generate().map_err(failed)?;
    let mut params = ca_params(host);
    set_validity(&mut params, CA_DAYS);
    params.serial_number = Some(serial());
    let cert = params.self_signed(&key).map_err(failed)?;
    secrets::set(paths, &key_secret(host), &key.serialize_pem())?;
    let dir = file.parent().expect("has a folder").to_path_buf();
    std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
    crate::storage::store::write_atomic(&file, cert.pem().as_bytes())?;
    Ok(cert.pem())
}

/// Forgets the host's CA (the host is deleted).
pub fn remove(paths: &Paths, host: &str) {
    let _ = std::fs::remove_file(ca_file(paths, host));
    let _ = secrets::remove(paths, &key_secret(host));
}

/// A server certificate, its key and the CA's certificate, as PEM.
#[derive(Clone)]
pub struct ServerCert {
    pub cert: String,
    pub key: String,
    pub ca: String,
}

impl std::fmt::Debug for ServerCert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerCert").finish_non_exhaustive()
    }
}

/// A new server certificate for `names` (DNS names and addresses), signed by the host's
/// CA (made the first time).
pub fn issue(paths: &Paths, host: &str, names: &[String]) -> Result<ServerCert> {
    let ca = ensure_ca(paths, host)?;
    let ca_key = KeyPair::from_pem(&secrets::require(paths, &key_secret(host))?).map_err(failed)?;
    let issuer = Issuer::new(ca_params(host), ca_key);
    let key = KeyPair::generate().map_err(failed)?;
    let mut params = CertificateParams::new(names.to_vec()).map_err(failed)?;
    let mut dn = DistinguishedName::new();
    dn.push(DnType::OrganizationName, "Raptr");
    dn.push(
        DnType::CommonName,
        names.first().cloned().unwrap_or_else(|| host.to_string()),
    );
    params.distinguished_name = dn;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    set_validity(&mut params, SERVER_DAYS);
    params.serial_number = Some(serial());
    let cert = params.signed_by(&key, &issuer).map_err(failed)?;
    Ok(ServerCert {
        cert: cert.pem(),
        key: key.serialize_pem(),
        ca,
    })
}

/// The names a host's certificate is for: how this computer and the host's containers
/// reach it (`localhost`, 127.0.0.1, `db-<host>`), this computer's name and address on
/// the network, its internet address, and names given in its settings. Each once,
/// addresses as written by Rust (so they match what clients use).
pub fn server_names(
    host: &str,
    computer: Option<&str>,
    lan: Option<IpAddr>,
    public: Option<IpAddr>,
    extra: &[String],
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |n: String| {
        let n = n.trim().trim_end_matches('.').to_lowercase();
        if !n.is_empty() && !names.contains(&n) && valid_name(&n) {
            names.push(n);
        }
    };
    for e in extra {
        add(e.clone());
    }
    if let Some(c) = computer {
        // "Zachs-MacBook-Pro.local" and "zachs-macbook-pro" both reach it on a LAN.
        let c = c.trim().to_lowercase();
        let short = c.strip_suffix(".local").unwrap_or(&c).to_string();
        add(format!("{short}.local"));
        add(short);
    }
    for ip in [lan, public].into_iter().flatten() {
        add(ip.to_canonical().to_string());
    }
    add("localhost".into());
    add("127.0.0.1".into());
    add("::1".into());
    add(super::host::alias(host));
    names
}

/// Whether `name` can go in a certificate: an address, or a DNS name (letters, digits,
/// `-`, dots; a leading `*.` for a wildcard).
pub fn valid_name(name: &str) -> bool {
    if name.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = name.strip_prefix("*.").unwrap_or(name);
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cover_every_way_in() {
        let names = server_names(
            "mariadb",
            Some("Zachs-Mac.local"),
            Some("192.168.1.20".parse().unwrap()),
            Some("203.0.113.9".parse().unwrap()),
            &[
                "DB.Example.com.".into(),
                "bad name".into(),
                "192.168.1.20".into(),
            ],
        );
        assert_eq!(
            names,
            [
                "db.example.com",
                "192.168.1.20",
                "zachs-mac.local",
                "zachs-mac",
                "203.0.113.9",
                "localhost",
                "127.0.0.1",
                "::1",
                "db-mariadb",
            ]
        );
        let bare = server_names("pg", None, None, None, &[]);
        assert_eq!(bare, ["localhost", "127.0.0.1", "::1", "db-pg"]);
        // An IPv4 client address seen through IPv6 is written as IPv4.
        let mapped = server_names(
            "pg",
            None,
            Some("::ffff:10.0.0.2".parse().unwrap()),
            None,
            &[],
        );
        assert_eq!(mapped[0], "10.0.0.2");
    }

    #[test]
    fn names_are_checked() {
        for ok in [
            "db.example.com",
            "localhost",
            "*.example.com",
            "10.0.0.1",
            "fd00::1",
            "a-b",
        ] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in [
            "",
            "a b",
            "-a.com",
            "a..b",
            "a_b.com",
            "*",
            "ex ample",
            &"a".repeat(64),
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_ca_is_made_once_and_signs_server_certificates() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        assert!(!has_ca(&paths, "mariadb"));
        let ca = ensure_ca(&paths, "mariadb").unwrap();
        assert!(ca.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(has_ca(&paths, "mariadb"));
        assert_eq!(ensure_ca(&paths, "mariadb").unwrap(), ca);
        // The key is sealed, never in the public file.
        let key = secrets::get(&paths, "ca:mariadb").unwrap().unwrap();
        assert!(key.contains("PRIVATE KEY"));
        assert!(
            !std::fs::read_to_string(ca_file(&paths, "mariadb"))
                .unwrap()
                .contains("PRIVATE")
        );

        let names = server_names(
            "mariadb",
            None,
            Some("192.168.1.20".parse().unwrap()),
            None,
            &[],
        );
        let one = issue(&paths, "mariadb", &names).unwrap();
        assert_eq!(one.ca, ca);
        assert!(one.cert.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(one.key.contains("BEGIN PRIVATE KEY"));
        assert!(!format!("{one:?}").contains("PRIVATE"));
        let two = issue(&paths, "mariadb", &names).unwrap();
        assert_ne!(one.cert, two.cert);
        assert_ne!(one.key, two.key);

        // Another host has its own CA.
        assert_ne!(ensure_ca(&paths, "postgres").unwrap(), ca);
        remove(&paths, "mariadb");
        assert!(!has_ca(&paths, "mariadb"));
        assert!(secrets::get(&paths, "ca:mariadb").unwrap().is_none());
        assert_ne!(ensure_ca(&paths, "mariadb").unwrap(), ca);
    }

    #[test]
    fn server_certificates_verify_against_the_ca() {
        use rustls::client::danger::ServerCertVerifier as _;
        use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let names = server_names("pg", None, Some("192.168.1.20".parse().unwrap()), None, &[]);
        let issued = issue(&paths, "pg", &names).unwrap();
        let der = |pem: &str| -> CertificateDer<'static> {
            use base64::Engine as _;
            let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
            CertificateDer::from(
                base64::engine::general_purpose::STANDARD
                    .decode(body)
                    .unwrap(),
            )
        };
        let mut roots = rustls::RootCertStore::empty();
        roots.add(der(&issued.ca)).unwrap();
        // ring lacks post-quantum key exchange; that's what the deprecation is about.
        #[allow(deprecated)]
        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(
            std::sync::Arc::new(roots),
            provider,
        )
        .build()
        .unwrap();
        let check = |name: &str| {
            verifier.verify_server_cert(
                &der(&issued.cert),
                &[],
                &ServerName::try_from(name.to_string()).unwrap(),
                &[],
                UnixTime::now(),
            )
        };
        assert!(check("192.168.1.20").is_ok());
        assert!(check("localhost").is_ok());
        assert!(check("db-pg").is_ok());
        assert!(check("192.168.1.21").is_err());
        assert!(check("example.com").is_err());
    }
}

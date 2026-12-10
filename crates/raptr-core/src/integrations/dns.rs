//! DNS lookups for a server's own domain: its A, AAAA and CNAME records, and the SRV
//! record Minecraft Java reads for the port. Plain DNS through the system's resolvers.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::{RData, RecordType};

use crate::{Error, Result};

/// An SRV record: where `_minecraft._tcp.<domain>` points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Srv {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    /// Without the final dot, lowercase.
    pub target: String,
}

impl Srv {
    /// "0 5 25566 play.example.com", as DNS providers write it.
    pub fn value(&self) -> String {
        format!(
            "{} {} {} {}",
            self.priority, self.weight, self.port, self.target
        )
    }
}

/// What a domain has now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The addresses it leads to (following a CNAME).
    pub a: Vec<Ipv4Addr>,
    pub aaaa: Vec<Ipv6Addr>,
    /// Where its CNAME points, without the final dot, lowercase.
    pub cname: Option<String>,
    /// `_minecraft._tcp.<domain>`'s SRV records.
    pub srv: Vec<Srv>,
}

fn host(name: &impl std::fmt::Display) -> String {
    name.to_string().trim_end_matches('.').to_lowercase()
}

/// Looks up what `domain` has now. A name with no records of a kind reads as none of
/// that kind; failing to reach DNS at all is an error.
pub async fn lookup(domain: &str) -> Result<Found> {
    let resolver = TokioResolver::builder_tokio()
        .map_err(|e| Error::Other(format!("Couldn't read this computer's DNS settings: {e}")))?
        .build()
        .map_err(|e| Error::Other(format!("Couldn't set up DNS lookups: {e}")))?;
    let fqdn = format!("{}.", domain.trim_end_matches('.'));
    let srv_name = format!("_minecraft._tcp.{fqdn}");

    let ask = |name: String, kind: RecordType| {
        let resolver = resolver.clone();
        async move {
            match tokio::time::timeout(Duration::from_secs(8), resolver.lookup(name.as_str(), kind))
                .await
            {
                Err(_) => Err(Error::Other("DNS didn't answer in time.".into())),
                Ok(Ok(lookup)) => Ok(lookup.answers().iter().map(|r| r.data.clone()).collect()),
                Ok(Err(e)) if e.is_no_records_found() => Ok(Vec::new()),
                Ok(Err(e)) => Err(Error::Other(format!("Couldn't look up {name}: {e}"))),
            }
        }
    };
    let (a, aaaa, cname, srv) = tokio::join!(
        ask(fqdn.clone(), RecordType::A),
        ask(fqdn.clone(), RecordType::AAAA),
        ask(fqdn.clone(), RecordType::CNAME),
        ask(srv_name, RecordType::SRV),
    );
    let (a, aaaa, cname, srv): (Vec<RData>, Vec<RData>, Vec<RData>, Vec<RData>) = (
        a?,
        aaaa.unwrap_or_default(),
        cname.unwrap_or_default(),
        srv.unwrap_or_default(),
    );

    let mut found = Found::default();
    for data in a.iter().chain(&aaaa).chain(&cname).chain(&srv) {
        match data {
            RData::A(v4) => found.a.push(v4.0),
            RData::AAAA(v6) => found.aaaa.push(v6.0),
            RData::CNAME(name) if found.cname.is_none() => found.cname = Some(host(&name.0)),
            RData::SRV(s) => found.srv.push(Srv {
                priority: s.priority,
                weight: s.weight,
                port: s.port,
                target: host(&s.target),
            }),
            _ => {}
        }
    }
    found.a.dedup();
    found.aaaa.dedup();
    found.srv.dedup();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs the internet: `RAPTR_LIVE_DNS=1 cargo test -p raptr-core dns -- --ignored`.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn looks_up_a_real_domain() {
        if std::env::var_os("RAPTR_LIVE_DNS").is_none() {
            return;
        }
        let found = lookup("example.com").await.unwrap();
        assert!(!found.a.is_empty() || !found.aaaa.is_empty());
    }

    #[test]
    fn srv_values_read_like_dns_providers_write_them() {
        let srv = Srv {
            priority: 0,
            weight: 5,
            port: 25566,
            target: "play.example.com".into(),
        };
        assert_eq!(srv.value(), "0 5 25566 play.example.com");
    }
}

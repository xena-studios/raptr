//! Who may connect from other computers: single addresses and networks (CIDR), IPv4 and
//! IPv6. Raptr's forwarder checks each connection's address against a host's list
//! before it reaches the database (see `reach`).

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// An address (`192.168.1.20`, `fd00::7`) or a network (`192.168.1.0/24`,
/// `2001:db8::/32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Net {
    addr: IpAddr,
    prefix: u8,
}

impl Net {
    /// Reads an entry. An IPv4 address written as IPv6 (`::ffff:192.0.2.1`) is taken as
    /// IPv4. A network with bits set past its prefix (`192.168.1.5/24`) is refused with
    /// the network it probably means, rather than guessed.
    pub fn parse(text: &str) -> Result<Net, String> {
        let text = text.trim();
        let (addr, prefix) = match text.split_once('/') {
            Some((a, p)) => (a.trim(), Some(p.trim())),
            None => (text, None),
        };
        let addr = addr.trim_start_matches('[').trim_end_matches(']');
        let bad = || {
            format!(
                "\"{text}\" isn't an address or a network. Write one like 192.168.1.20, \
                 192.168.1.0/24 or 2001:db8::/32."
            )
        };
        if addr.is_empty() || addr.contains('%') {
            return Err(bad());
        }
        let ip: IpAddr = addr.parse().map_err(|_| bad())?;
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let prefix: u8 = match prefix {
            None => max,
            Some(p) => p.parse().ok().filter(|p| *p <= max).ok_or_else(bad)?,
        };
        // ::ffff:a.b.c.d/n is a.b.c.d/(n - 96).
        let (ip, prefix) = match ip {
            IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some() && prefix >= 96 => (
                IpAddr::V4(v6.to_ipv4_mapped().expect("checked")),
                prefix - 96,
            ),
            ip => (ip, prefix),
        };
        let net = Net {
            addr: masked(ip, prefix),
            prefix,
        };
        if net.addr != ip {
            return Err(format!(
                "\"{text}\" has an address inside the network, not the network itself. Did \
                 you mean {net}?"
            ));
        }
        Ok(net)
    }

    /// Whether `ip` is this address or in this network.
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        ip.is_ipv4() == self.addr.is_ipv4() && masked(ip, self.prefix) == self.addr
    }

    /// `0.0.0.0/0` or `::/0`: every address.
    pub fn is_everyone(&self) -> bool {
        self.prefix == 0
    }

    /// Its last address (`192.168.1.255` for `192.168.1.0/24`).
    pub fn last(&self) -> IpAddr {
        match self.addr {
            IpAddr::V4(v4) => {
                let host = u32::MAX.checked_shr(u32::from(self.prefix)).unwrap_or(0);
                IpAddr::V4(Ipv4Addr::from(u32::from(v4) | host))
            }
            IpAddr::V6(v6) => {
                let host = u128::MAX.checked_shr(u32::from(self.prefix)).unwrap_or(0);
                IpAddr::V6(Ipv6Addr::from(u128::from(v6) | host))
            }
        }
    }

    /// Whether every address of `other` is in this one.
    pub fn covers(&self, other: &Net) -> bool {
        self.contains(other.addr) && self.contains(other.last())
    }

    /// Whether every address in it is on a local network ([`is_local`]).
    pub fn is_local(&self) -> bool {
        // The local ranges are networks themselves: one covering it means all of it is.
        local_ranges().any(|n| n.covers(self))
    }
}

impl fmt::Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let max = if self.addr.is_ipv4() { 32 } else { 128 };
        if self.prefix == max {
            write!(f, "{}", self.addr)
        } else {
            write!(f, "{}/{}", self.addr, self.prefix)
        }
    }
}

fn masked(ip: IpAddr, prefix: u8) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
            IpAddr::V4(Ipv4Addr::from(u32::from(v4) & mask))
        }
        IpAddr::V6(v6) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & mask))
        }
    }
}

/// The local ranges: private IPv4 (10/8, 172.16/12, 192.168/16), shared (100.64/10, as
/// Tailscale uses), link-local, loopback; IPv6 unique-local (fc00::/7), link-local and
/// loopback.
const LOCAL: [&str; 9] = [
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "100.64.0.0/10",
    "169.254.0.0/16",
    "127.0.0.0/8",
    "fc00::/7",
    "fe80::/10",
    "::1",
];

fn local_ranges() -> impl Iterator<Item = Net> {
    LOCAL.iter().map(|n| Net::parse(n).expect("valid"))
}

/// Whether `ip` is on a local network (not the internet).
pub fn is_local(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    local_ranges().any(|n| n.contains(ip))
}

/// The network a person would allow to let in the other computers on this one's local
/// network: `192.168.1.0/24` for `192.168.1.20` (IPv6: its /64).
pub fn network_of(ip: IpAddr) -> Option<Net> {
    let ip = ip.to_canonical();
    if !is_local(ip) || ip.is_loopback() {
        return None;
    }
    let prefix = if ip.is_ipv4() { 24 } else { 64 };
    Some(Net {
        addr: masked(ip, prefix),
        prefix,
    })
}

/// A host's list, read: who may connect.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowlist(Vec<Net>);

impl Allowlist {
    /// Reads every entry; the first that won't do is the error.
    pub fn parse<'a>(entries: impl IntoIterator<Item = &'a str>) -> Result<Allowlist, String> {
        let mut nets = Vec::new();
        for e in entries {
            let net = Net::parse(e)?;
            if !nets.contains(&net) {
                nets.push(net);
            }
        }
        Ok(Allowlist(nets))
    }

    pub fn allows(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|n| n.contains(ip))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether it lets in every address (has `0.0.0.0/0` or `::/0`).
    pub fn has_everyone(&self) -> bool {
        self.0.iter().any(Net::is_everyone)
    }

    /// Whether it lets in a large part of the internet: public networks adding up to at
    /// least a /8 of IPv4 (16 million addresses) or a /32 of IPv6, in one entry or
    /// several (`0.0.0.0/1` and `128.0.0.0/1` are everyone too). Local networks don't
    /// count.
    pub fn is_wide(&self) -> bool {
        const V4: u128 = 1 << 24;
        const V6: u128 = 1 << 96;
        let (mut v4, mut v6) = (0u128, 0u128);
        for (i, n) in self.0.iter().enumerate() {
            if n.is_local() {
                continue;
            }
            // Counted once: inside another entry (the first of equal ones) it adds nothing.
            let inside = self
                .0
                .iter()
                .enumerate()
                .any(|(j, o)| j != i && o.covers(n) && (o.prefix < n.prefix || j < i));
            if inside {
                continue;
            }
            let bits = if n.addr.is_ipv4() { 32 } else { 128 } - u32::from(n.prefix);
            let size = 1u128.checked_shl(bits).unwrap_or(u128::MAX);
            if n.addr.is_ipv4() {
                v4 = v4.saturating_add(size);
            } else {
                v6 = v6.saturating_add(size);
            }
        }
        v4 >= V4 || v6 >= V6
    }

    pub fn nets(&self) -> &[Net] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn single_addresses() {
        let n = Net::parse(" 192.168.1.20 ").unwrap();
        assert_eq!(n.to_string(), "192.168.1.20");
        assert!(n.contains(ip("192.168.1.20")));
        assert!(!n.contains(ip("192.168.1.21")));
        let n = Net::parse("2001:db8::1").unwrap();
        assert_eq!(n.to_string(), "2001:db8::1");
        assert!(n.contains(ip("2001:db8::1")));
        assert!(!n.contains(ip("2001:db8::2")));
        assert_eq!(Net::parse("[fe80::1]").unwrap().to_string(), "fe80::1");
        assert_eq!(Net::parse("10.0.0.1/32").unwrap().to_string(), "10.0.0.1");
    }

    #[test]
    fn networks() {
        let n = Net::parse("192.168.1.0/24").unwrap();
        assert!(n.contains(ip("192.168.1.0")));
        assert!(n.contains(ip("192.168.1.255")));
        assert!(!n.contains(ip("192.168.2.1")));
        let n = Net::parse("172.16.0.0/12").unwrap();
        assert!(n.contains(ip("172.31.255.255")));
        assert!(!n.contains(ip("172.32.0.0")));
        let n = Net::parse("2001:db8::/32").unwrap();
        assert!(n.contains(ip("2001:db8:ffff::1")));
        assert!(!n.contains(ip("2001:db9::1")));
        let n = Net::parse("fd12:3456:789a:1::/64").unwrap();
        assert!(n.contains(ip("fd12:3456:789a:1:abcd::9")));
        assert!(!n.contains(ip("fd12:3456:789a:2::9")));
    }

    #[test]
    fn families_never_mix_but_mapped_addresses_are_ipv4() {
        let v4 = Net::parse("192.168.1.0/24").unwrap();
        // What a dual-stack listener sees for an IPv4 client.
        assert!(v4.contains(ip("::ffff:192.168.1.7")));
        assert!(!v4.contains(ip("fe80::1")));
        let v6 = Net::parse("::/0").unwrap();
        assert!(v6.contains(ip("2001:db8::1")));
        assert!(!v6.contains(ip("192.168.1.7")));
        assert!(!v6.contains(ip("::ffff:192.168.1.7")));
        let mapped = Net::parse("::ffff:192.168.1.0/120").unwrap();
        assert_eq!(mapped.to_string(), "192.168.1.0/24");
        assert_eq!(
            Net::parse("::ffff:10.0.0.1").unwrap().to_string(),
            "10.0.0.1"
        );
    }

    #[test]
    fn everyone_and_edges() {
        let all = Net::parse("0.0.0.0/0").unwrap();
        assert!(all.is_everyone());
        assert!(all.contains(ip("8.8.8.8")) && all.contains(ip("0.0.0.0")));
        assert!(all.contains(ip("255.255.255.255")));
        assert!(Net::parse("::/0").unwrap().is_everyone());
        assert!(!Net::parse("0.0.0.0/1").unwrap().is_everyone());
        let top = Net::parse("128.0.0.0/1").unwrap();
        assert!(top.contains(ip("255.0.0.1")) && !top.contains(ip("127.0.0.1")));
        assert!(Net::parse("::1/128").unwrap().contains(ip("::1")));
    }

    #[test]
    fn mistakes_are_refused_clearly() {
        for bad in [
            "",
            "   ",
            "/24",
            "192.168.1",
            "192.168.1.256",
            "192.168.1.0/33",
            "::/129",
            "192.168.1.0/-1",
            "192.168.1.0/24/8",
            "fe80::1%en0",
            "example.com",
            "192.168.1.0/ab",
        ] {
            assert!(Net::parse(bad).is_err(), "{bad}");
        }
        let e = Net::parse("192.168.1.5/24").unwrap_err();
        assert!(e.contains("Did you mean 192.168.1.0/24?"), "{e}");
        let e = Net::parse("2001:db8::1/32").unwrap_err();
        assert!(e.contains("2001:db8::/32"), "{e}");
    }

    #[test]
    fn local_networks() {
        for local in [
            "192.168.1.9",
            "10.1.2.3",
            "172.20.0.1",
            "100.100.1.1",
            "169.254.3.3",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.0.2",
        ] {
            assert!(is_local(ip(local)), "{local}");
        }
        for public in ["8.8.8.8", "172.32.0.1", "2001:db8::1", "100.128.0.1"] {
            assert!(!is_local(ip(public)), "{public}");
        }
        assert!(Net::parse("192.168.0.0/16").unwrap().is_local());
        assert!(Net::parse("192.168.1.0/24").unwrap().is_local());
        assert!(!Net::parse("192.0.0.0/8").unwrap().is_local());
        assert!(!Net::parse("0.0.0.0/0").unwrap().is_local());
        assert!(!Net::parse("::/0").unwrap().is_local());
        assert!(Net::parse("fd00::/8").unwrap().is_local());
        let wide = Net::parse("10.0.0.0/8").unwrap();
        assert!(wide.covers(&Net::parse("10.1.0.0/16").unwrap()));
        assert!(wide.covers(&Net::parse("10.1.2.3").unwrap()));
        assert!(!wide.covers(&Net::parse("0.0.0.0/0").unwrap()));
        assert_eq!(wide.last().to_string(), "10.255.255.255");
        assert_eq!(
            network_of(ip("192.168.1.20")).unwrap().to_string(),
            "192.168.1.0/24"
        );
        assert_eq!(network_of(ip("fd12::5")).unwrap().to_string(), "fd12::/64");
        assert_eq!(network_of(ip("8.8.8.8")), None);
        assert_eq!(network_of(ip("127.0.0.1")), None);
    }

    #[test]
    fn lists() {
        let list = Allowlist::parse(["192.168.1.0/24", "10.0.0.5", "192.168.1.0/24"]).unwrap();
        assert_eq!(list.nets().len(), 2);
        assert!(list.allows(ip("192.168.1.50")));
        assert!(list.allows(ip("10.0.0.5")));
        assert!(!list.allows(ip("10.0.0.6")));
        assert!(!list.has_everyone());
        assert!(Allowlist::parse(["::/0"]).unwrap().has_everyone());
    }

    #[test]
    fn wide_lists_are_told_apart() {
        let wide = |l: &[&str]| Allowlist::parse(l.iter().copied()).unwrap().is_wide();
        assert!(wide(&["0.0.0.0/0"]));
        assert!(wide(&["::/0"]));
        // Two halves are everyone too, and so is any public /8 or wider.
        assert!(wide(&["0.0.0.0/1", "128.0.0.0/1"]));
        assert!(wide(&["0.0.0.0/1"]));
        assert!(wide(&["44.0.0.0/8"]));
        assert!(wide(&["2000::/3"]));
        assert!(wide(&["2001:db8::/32"]));
        // Several smaller ones adding up.
        assert!(wide(&["44.0.0.0/9", "45.0.0.0/9"]));
        // Not: a few addresses, local networks, the same network twice.
        assert!(!wide(&["203.0.113.0/24", "198.51.100.7"]));
        assert!(!wide(&["10.0.0.0/8", "192.168.0.0/16", "fc00::/7"]));
        assert!(!wide(&["44.0.0.0/9", "44.0.0.0/10"]));
        assert!(!wide(&["2001:db8::/33"]));
        assert!(!wide(&["44.0.0.0/9"]));
        assert!(Allowlist::parse(["10.0.0.1", "nope"]).is_err());
        let empty = Allowlist::parse([]).unwrap();
        assert!(empty.is_empty() && !empty.allows(ip("127.0.0.1")));
    }
}

//! Addresses players use, and UPnP port forwarding on the router (opt-in per server).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use igd_next::PortMappingProtocol;
use igd_next::aio::tokio::search_gateway;

use crate::catalog::recipe::Protocol;
use crate::{Error, Result};

/// How long a forward lasts on the router before it must be renewed. Short, so a
/// forward from a crashed Raptr doesn't stay open for long.
const LEASE_SECS: u32 = 3600;

/// This computer's address on the local network, as other devices see it.
pub fn lan_ip() -> Option<IpAddr> {
    // Connecting a UDP socket sends nothing; it only asks the OS which interface it would use.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?; // TEST-NET-1: never routed anywhere
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

// This network's internet address -----------------------------------------------------

/// How a service answers with the address it sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The address alone, as text.
    Plain,
    /// `key=value` lines, the address as `ip=` (Cloudflare's trace).
    Trace,
}

/// The services asked for this network's internet address, in order. Each is sent a bare
/// request (no cookies, nothing about the person or the computer, a plain user agent),
/// over IPv4.
const ADDRESS_SERVICES: &[(&str, Answer)] = &[
    ("https://api.ipify.org", Answer::Plain),
    ("https://icanhazip.com", Answer::Plain),
    ("https://ifconfig.me/ip", Answer::Plain),
    ("https://1.1.1.1/cdn-cgi/trace", Answer::Trace),
];

/// How long each service gets to answer.
const ADDRESS_WAIT: Duration = Duration::from_secs(3);

/// An address a service answered with: a public IPv4 address, or nothing.
fn read_answer(how: Answer, body: &str) -> Option<Ipv4Addr> {
    let text = match how {
        Answer::Plain => body.trim(),
        Answer::Trace => body
            .lines()
            .find_map(|l| l.trim().strip_prefix("ip="))?
            .trim(),
    };
    let ip: Ipv4Addr = text.parse().ok()?;
    let public = !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation());
    public.then_some(ip)
}

/// The address the services agree on so far: one that two of them gave, or `None` (ask
/// another).
fn agreed(answers: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    answers
        .iter()
        .find(|ip| answers.iter().filter(|a| a == ip).count() >= 2)
        .copied()
}

/// Once every service was asked: what they agree on, or the one answer when only one
/// answered at all; `None` when none did or they all disagree.
fn settled(answers: &[Ipv4Addr]) -> Option<Ipv4Addr> {
    match answers {
        [one] => Some(*one),
        _ => agreed(answers),
    }
}

/// This network's internet (IPv4) address, as the services in [`ADDRESS_SERVICES`] see
/// it: asked in order, a few seconds each, until two agree. Nothing is asked when the
/// computer has no network to ask over (offline), and `None` when no answer can be
/// trusted.
pub async fn internet_address() -> Option<Ipv4Addr> {
    // Offline: nothing to ask over.
    lan_ip()?;
    let client = reqwest::Client::builder()
        // IPv4 only: the services that do IPv6 would answer with another address.
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .user_agent("raptr")
        .timeout(ADDRESS_WAIT)
        .connect_timeout(ADDRESS_WAIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut answers = Vec::new();
    for (url, how) in ADDRESS_SERVICES {
        let body = async {
            client
                .get(*url)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await
        };
        match body.await {
            Ok(text) => answers.extend(read_answer(*how, &text)),
            Err(e) => tracing::debug!("{url} didn't say this network's address: {e}"),
        }
        if let Some(ip) = agreed(&answers) {
            return Some(ip);
        }
    }
    settled(&answers)
}

#[derive(Debug, Clone)]
pub struct RouterInfo {
    /// What the router says its internet address is.
    pub external_ip: IpAddr,
    /// The router's own address is private, so the internet provider shares one public
    /// address between customers (CGNAT) and forwarding can't reach this computer.
    pub behind_cgnat: bool,
    /// The router's own address on the network.
    pub gateway: IpAddr,
}

fn is_shared_or_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(_) => false,
    }
}

fn options() -> igd_next::SearchOptions {
    let mut options = igd_next::SearchOptions::default();
    options.timeout = Some(Duration::from_secs(3));
    options
}

fn no_router(e: impl std::fmt::Display) -> Error {
    Error::Other(format!(
        "Couldn't find a router that allows port forwarding (UPnP). It may be turned off in the \
         router's settings. ({e})"
    ))
}

/// Asks the router (via UPnP) for its internet address.
pub async fn router_info() -> Result<RouterInfo> {
    let gateway = search_gateway(options()).await.map_err(no_router)?;
    let external_ip = gateway
        .get_external_ip()
        .await
        .map_err(|e| Error::Other(format!("The router didn't say its address: {e}")))?;
    Ok(RouterInfo {
        behind_cgnat: is_shared_or_private(external_ip),
        external_ip,
        gateway: gateway.addr.ip(),
    })
}

/// One of the router's port forwards.
#[derive(Debug, Clone, PartialEq)]
pub struct Mapping {
    pub external_port: u16,
    /// "tcp" or "udp".
    pub protocol: &'static str,
    /// The address on the network it goes to.
    pub internal_client: String,
    pub internal_port: u16,
    pub description: String,
    /// Seconds left; 0 is permanent.
    pub lease_secs: u32,
    pub enabled: bool,
}

/// The router's port forwards (UPnP), as it lists them.
pub async fn mappings() -> Result<Vec<Mapping>> {
    let gateway = search_gateway(options()).await.map_err(no_router)?;
    list_mappings(&gateway).await
}

type Gateway = igd_next::aio::Gateway<igd_next::aio::tokio::Tokio>;

async fn list_mappings(gateway: &Gateway) -> Result<Vec<Mapping>> {
    use igd_next::GetGenericPortMappingEntryError as E;
    let mut out = Vec::new();
    // Routers list them by index until the index runs out; some never say it ran out.
    for index in 0..1024u32 {
        let entry = tokio::time::timeout(
            Duration::from_secs(3),
            gateway.get_generic_port_mapping_entry(index),
        )
        .await;
        match entry {
            Ok(Ok(e)) => out.push(Mapping {
                external_port: e.external_port,
                protocol: match e.protocol {
                    PortMappingProtocol::TCP => "tcp",
                    PortMappingProtocol::UDP => "udp",
                },
                internal_client: e.internal_client,
                internal_port: e.internal_port,
                description: e.port_mapping_description,
                lease_secs: e.lease_duration,
                enabled: e.enabled,
            }),
            Ok(Err(E::ActionNotAuthorized)) if index == 0 => {
                return Err(Error::Other(
                    "The router doesn't let Raptr list its port forwards.".into(),
                ));
            }
            Ok(Err(E::RequestError(e))) if index == 0 => {
                return Err(Error::Other(format!(
                    "The router didn't list its port forwards: {e}"
                )));
            }
            Ok(Err(_)) | Err(_) => break,
        }
    }
    Ok(out)
}

/// Whether `client` (a mapping's internal client) is this computer.
pub fn is_this_computer(client: &str) -> bool {
    let Ok(ip) = client.trim().parse::<IpAddr>() else {
        return false;
    };
    lan_ip() == Some(ip) || ip.is_loopback()
}

/// Whether something answers TCP connections at `addr` within `wait`.
pub async fn tcp_answers(addr: SocketAddr, wait: Duration) -> bool {
    matches!(
        tokio::time::timeout(wait, tokio::net::TcpStream::connect(addr)).await,
        Ok(Ok(_))
    )
}

/// RakNet's "unconnected ping", what Bedrock's server list sends. Returns the server's
/// answer (its MOTD line) when it answers within `wait`.
pub async fn bedrock_answers(addr: SocketAddr, wait: Duration) -> Option<String> {
    const MAGIC: [u8; 16] = [
        0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56,
        0x78,
    ];
    let bind = if addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = tokio::net::UdpSocket::bind(bind).await.ok()?;
    let mut ping = vec![0x01];
    ping.extend_from_slice(&1i64.to_be_bytes());
    ping.extend_from_slice(&MAGIC);
    ping.extend_from_slice(&7i64.to_be_bytes());
    socket.send_to(&ping, addr).await.ok()?;
    let mut buf = [0u8; 2048];
    let (n, _) = tokio::time::timeout(wait, socket.recv_from(&mut buf))
        .await
        .ok()?
        .ok()?;
    // 0x1c, time (8), server guid (8), magic (16), string length (2), string.
    if n < 35 || buf[0] != 0x1c {
        return None;
    }
    let len = u16::from_be_bytes([buf[33], buf[34]]) as usize;
    let text = buf.get(35..35 + len.min(n.saturating_sub(35)))?;
    Some(String::from_utf8_lossy(text).into_owned())
}

/// The player count in a Bedrock server's answer to the server-list ping
/// (`MCPE;motd;protocol;version;online;max;…`): `(online, max)`.
pub fn bedrock_players(answer: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = answer.split(';').collect();
    Some((parts.get(4)?.parse().ok()?, parts.get(5)?.parse().ok()?))
}

/// Whether TCP and UDP can be bound on every address at `port` (nothing else has it).
pub fn bindable(port: u16) -> (bool, bool) {
    let tcp = std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok();
    let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok();
    (tcp, udp)
}

/// The macOS firewall's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firewall {
    Off,
    On,
    /// On, and blocking every incoming connection.
    BlockAll,
}

/// Reads the macOS application firewall's state (read-only). `None` elsewhere, or
/// when it can't be read.
pub async fn firewall() -> Option<Firewall> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    const TOOL: &str = "/usr/libexec/ApplicationFirewall/socketfilterfw";
    let run = |arg: &'static str| async move {
        let out = tokio::time::timeout(
            Duration::from_secs(3),
            tokio::process::Command::new(TOOL)
                .arg(arg)
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .ok()?
        .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let global = run("--getglobalstate").await?;
    let block_all = run("--getblockall").await.unwrap_or_default();
    parse_firewall(&global, &block_all)
}

/// Reads `socketfilterfw --getglobalstate` and `--getblockall`: "Firewall is enabled.
/// (State = 1)", "Firewall has block all state set to enabled." (older: "Block all
/// ENABLED!").
fn parse_firewall(global: &str, block_all: &str) -> Option<Firewall> {
    let on = |text: &str| {
        let t = text.to_lowercase();
        t.contains("enabled") && !t.contains("disabled")
    };
    let g = global.to_lowercase();
    if !g.contains("enabled") && !g.contains("disabled") {
        return None;
    }
    Some(if !on(global) {
        Firewall::Off
    } else if on(block_all) {
        Firewall::BlockAll
    } else {
        Firewall::On
    })
}

fn protocols(protocol: Protocol) -> &'static [PortMappingProtocol] {
    match protocol {
        Protocol::Tcp => &[PortMappingProtocol::TCP],
        Protocol::Udp => &[PortMappingProtocol::UDP],
        Protocol::Both => &[PortMappingProtocol::TCP, PortMappingProtocol::UDP],
    }
}

/// The forwards made by this Raptr and not taken away yet, so quitting can take them
/// away (see [`unforward_all`]).
static ACTIVE: std::sync::Mutex<Vec<(u16, Protocol)>> = std::sync::Mutex::new(Vec::new());

/// What Raptr's own forwards are called on the router ("Raptr: My SMP").
const DESCRIPTION_PREFIX: &str = "Raptr:";

/// This computer's address on the router's network: the one the system would send to
/// the router from. Unlike [`lan_ip`] (the default route's), it's right when a VPN
/// takes the default route.
fn local_ip_towards(gateway: SocketAddr) -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(gateway).ok()?; // sends nothing
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// Forwards `port` on the router to this computer, for an hour (for good, on routers
/// that only take forwards for good).
pub async fn forward(port: u16, protocol: Protocol, description: &str) -> Result<()> {
    use igd_next::AddPortError;
    let gateway = search_gateway(options()).await.map_err(no_router)?;
    let local = local_ip_towards(gateway.addr).ok_or_else(|| {
        Error::Other(
            "Couldn't tell this computer's address on the router's network, so nothing was forwarded."
                .into(),
        )
    })?;
    for p in protocols(protocol) {
        let to = SocketAddr::new(local, port);
        let mut added = gateway
            .add_port(*p, port, to, LEASE_SECS, description)
            .await;
        // Error 725: this router only takes forwards with no time limit.
        if matches!(added, Err(AddPortError::OnlyPermanentLeasesSupported)) {
            added = gateway.add_port(*p, port, to, 0, description).await;
        }
        added
            .map_err(|e| Error::Other(format!("The router refused to forward port {port}: {e}")))?;
    }
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if !active.contains(&(port, protocol)) {
        active.push((port, protocol));
    }
    Ok(())
}

/// Whether a router forward is one Raptr made to this computer (`local`), so Raptr may
/// take it away. Another device's forward of the same port is never touched.
fn ours(m: &Mapping, local: IpAddr) -> bool {
    m.description.starts_with(DESCRIPTION_PREFIX)
        && m.internal_client.trim().parse::<IpAddr>().ok() == Some(local)
}

fn mapping_protocol(p: PortMappingProtocol) -> &'static str {
    match p {
        PortMappingProtocol::TCP => "tcp",
        PortMappingProtocol::UDP => "udp",
    }
}

/// Takes away Raptr's forward of `port` to this computer, if the router has one.
pub async fn unforward(port: u16, protocol: Protocol) {
    remove_mapping(port, protocol).await;
    // Only once it's gone: quitting meanwhile still takes it away.
    ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|f| *f != (port, protocol));
}

async fn remove_mapping(port: u16, protocol: Protocol) {
    let Ok(gateway) = search_gateway(options()).await else {
        return;
    };
    let Some(local) = local_ip_towards(gateway.addr) else {
        return;
    };
    let Ok(list) = list_mappings(&gateway).await else {
        return;
    };
    for p in protocols(protocol) {
        let name = mapping_protocol(*p);
        if list
            .iter()
            .any(|m| m.external_port == port && m.protocol == name && ours(m, local))
        {
            let _ = gateway.remove_port(*p, port).await;
        }
    }
}

/// Takes away every forward this Raptr made, waiting at most `limit`. For quitting.
pub async fn unforward_all(limit: Duration) {
    let active: Vec<(u16, Protocol)> = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if active.is_empty() {
        return;
    }
    let _ = tokio::time::timeout(limit, async {
        for (port, protocol) in active {
            unforward(port, protocol).await;
        }
    })
    .await;
}

/// Takes away Raptr's forwards to this computer left from before (Raptr was closed
/// without taking them away): those whose port nothing here is listening on. A port
/// that's in use (a server of another Raptr, a database's container) is left alone.
pub async fn clean_stale() {
    // Once per run: a throwaway Raptr (Save as blueprint's defaults) doesn't do it again.
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let Ok(gateway) = search_gateway(options()).await else {
        return;
    };
    let Some(local) = local_ip_towards(gateway.addr) else {
        return;
    };
    let Ok(list) = list_mappings(&gateway).await else {
        return;
    };
    for m in stale(&list, local, bindable) {
        let p = if m.protocol == "udp" {
            PortMappingProtocol::UDP
        } else {
            PortMappingProtocol::TCP
        };
        let _ = gateway.remove_port(p, m.external_port).await;
    }
}

/// The forwards in `list` that [`clean_stale`] takes away; `free` says whether TCP and
/// UDP are free on a port here.
fn stale(list: &[Mapping], local: IpAddr, free: impl Fn(u16) -> (bool, bool)) -> Vec<&Mapping> {
    list.iter()
        .filter(|m| ours(m, local))
        .filter(|m| {
            let (tcp, udp) = free(m.internal_port);
            if m.protocol == "udp" { udp } else { tcp }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internet_address_answers_are_read_and_must_agree() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        assert_eq!(
            read_answer(Answer::Plain, "203.0.114.7\n"),
            Some(ip("203.0.114.7"))
        );
        assert_eq!(
            read_answer(
                Answer::Trace,
                "fl=12f\nh=1.1.1.1\nip=198.51.101.9\nts=1.2\nloc=NL\n"
            ),
            Some(ip("198.51.101.9"))
        );
        // Not an address, IPv6, private or made up: no answer.
        for bad in [
            "<html>",
            "2001:db8::1",
            "192.168.1.2",
            "10.0.0.1",
            "127.0.0.1",
            "",
            "0.0.0.0",
        ] {
            assert_eq!(read_answer(Answer::Plain, bad), None, "{bad}");
        }
        assert_eq!(read_answer(Answer::Trace, "h=1.1.1.1\n"), None);
        let (a, b) = (ip("203.0.114.7"), ip("198.51.101.9"));
        // Two that agree settle it; one alone doesn't until every service was asked.
        assert_eq!(agreed(&[a]), None);
        assert_eq!(agreed(&[a, a]), Some(a));
        assert_eq!(agreed(&[a, b, b]), Some(b));
        assert_eq!(settled(&[a]), Some(a));
        assert_eq!(settled(&[a, b]), None);
        assert_eq!(settled(&[]), None);
        // Every service is asked over HTTPS, and none is told anything.
        assert!(
            ADDRESS_SERVICES
                .iter()
                .all(|(u, _)| u.starts_with("https://") && !u.contains('?'))
        );
    }

    #[test]
    fn bedrock_answers_carry_the_player_count() {
        let answer = "MCPE;Dedicated Server;766;1.21.50;3;10;123456789;Bedrock level;Survival;1;19132;19133;";
        assert_eq!(bedrock_players(answer), Some((3, 10)));
        assert_eq!(bedrock_players("MCPE;cut"), None);
    }

    #[test]
    fn shared_addresses_are_detected() {
        assert!(is_shared_or_private("100.72.1.2".parse().unwrap()));
        assert!(is_shared_or_private("192.168.1.1".parse().unwrap()));
        assert!(!is_shared_or_private("203.0.113.9".parse().unwrap()));
    }

    #[test]
    fn firewall_states_are_read() {
        assert_eq!(
            parse_firewall("Firewall is disabled. (State = 0)", ""),
            Some(Firewall::Off)
        );
        assert_eq!(
            parse_firewall(
                "Firewall is enabled. (State = 1)",
                "Firewall has block all state set to disabled."
            ),
            Some(Firewall::On)
        );
        assert_eq!(
            parse_firewall("Firewall is enabled. (State = 1)", "Block all ENABLED!"),
            Some(Firewall::BlockAll)
        );
        assert_eq!(parse_firewall("something else", ""), None);
    }

    #[test]
    fn only_raptrs_own_forwards_to_this_computer_are_taken_away() {
        let local: IpAddr = "192.168.1.20".parse().unwrap();
        let m = |port: u16, protocol: &'static str, client: &str, description: &str| Mapping {
            external_port: port,
            protocol,
            internal_client: client.into(),
            internal_port: port,
            description: description.into(),
            lease_secs: 0,
            enabled: true,
        };
        let list = vec![
            m(25565, "tcp", "192.168.1.20", "Raptr: My SMP"),
            m(25566, "tcp", "192.168.1.31", "Raptr: My SMP"), // another computer's
            m(25567, "tcp", "192.168.1.20", "Steam"),         // not Raptr's
            m(19132, "udp", "192.168.1.20", "Raptr: Bedrock"),
            m(25568, "tcp", "192.168.1.20", "Raptr: Running"), // still in use here
        ];
        assert!(ours(&list[0], local));
        assert!(!ours(&list[1], local));
        assert!(!ours(&list[2], local));
        let free = |port: u16| (port != 25568, true);
        let gone: Vec<u16> = stale(&list, local, free)
            .iter()
            .map(|m| m.external_port)
            .collect();
        assert_eq!(gone, vec![25565, 19132]);
    }

    #[test]
    fn the_address_towards_a_router_is_never_unspecified() {
        let ip = local_ip_towards("127.0.0.1:1900".parse().unwrap());
        // Loopback isn't an address on the router's network.
        assert_eq!(ip, None);
    }

    #[test]
    fn a_taken_port_is_not_bindable() {
        let held = std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(!bindable(port).0);
    }
}

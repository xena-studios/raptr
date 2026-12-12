//! A server on the network: why people can't join (step by step), whether a port is
//! free, the router's forwards, the DNS records a domain needs, how it looks in the
//! server list, the Bedrock port, and the activity summary.

use std::collections::HashSet;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::catalog::recipe::{Protocol, Recipe, VariableKind};
use crate::integrations::dns::{self, Found};
use crate::integrations::network::{self, Firewall, Mapping, RouterInfo};
use crate::integrations::playit::{SharePhase, ShareStatus};
use crate::minecraft::players::Edition;
use crate::protocol as p;
use crate::storage::activity::{self, Kind};
use crate::{Error, Result, ServerConfig, ServerState};

use super::tools::{MINECRAFT_BEDROCK, MINECRAFT_JAVA, is_minecraft, reachable_from_internet};
use super::{Core, Inner};

const JAVA_PORT: u16 = 25565;
const BEDROCK_PORT: u16 = 19132;

/// Waits at most `secs` for `future`.
async fn within<T>(secs: u64, future: impl Future<Output = T>) -> Option<T> {
    tokio::time::timeout(Duration::from_secs(secs), future)
        .await
        .ok()
}

// The steps ------------------------------------------------------------------------------

fn step(key: &str, label: &str, status: &str, detail: impl Into<String>) -> p::CheckStep {
    p::CheckStep {
        key: key.into(),
        label: label.into(),
        status: status.into(),
        detail: detail.into(),
        fix: None,
    }
}

fn with_fix(mut s: p::CheckStep, fix: &str) -> p::CheckStep {
    s.fix = Some(fix.into());
    s
}

/// The first of `needs` that failed or was skipped, so a step depending on it can't
/// say anything useful.
fn blocked_by<'a>(steps: &'a [p::CheckStep], needs: &[&str]) -> Option<&'a p::CheckStep> {
    steps.iter().find(|s| {
        needs.contains(&s.key.as_str()) && matches!(s.status.as_str(), "fail" | "skipped")
    })
}

fn skipped(key: &str, label: &str, because: &p::CheckStep) -> p::CheckStep {
    step(
        key,
        label,
        "skipped",
        format!("Skipped: \"{}\" didn't pass.", because.label),
    )
}

/// The router step from what UPnP said.
fn router_step(router: &Option<std::result::Result<RouterInfo, String>>) -> p::CheckStep {
    const LABEL: &str = "The router";
    match router {
        None | Some(Err(_)) => with_fix(
            step(
                "router",
                LABEL,
                "warn",
                "The router didn't answer through UPnP, so Raptr can't forward ports on it. \
                 Forward them by hand in the router's settings, or share through playit.gg.",
            ),
            "playit",
        ),
        Some(Ok(r)) if r.behind_cgnat => with_fix(
            step(
                "router",
                LABEL,
                "fail",
                format!(
                    "Your internet provider shares one address between customers (CGNAT: the \
                     router's address is {}). Port forwarding can't reach this computer; \
                     playit.gg can.",
                    r.external_ip
                ),
            ),
            "playit",
        ),
        Some(Ok(r)) => step(
            "router",
            LABEL,
            "ok",
            format!(
                "The router answers. Its internet address is {}.",
                r.external_ip
            ),
        ),
    }
}

/// The "port forwarded" step: is `port` forwarded to this computer (`lan_ip`)?
fn forwarded_step(
    mappings: &std::result::Result<Vec<Mapping>, String>,
    port: u16,
    protocol: Protocol,
    lan_ip: Option<IpAddr>,
    upnp_on: bool,
) -> p::CheckStep {
    const LABEL: &str = "The port is forwarded";
    let fix = if upnp_on { "forward_now" } else { "upnp_on" };
    let mappings = match mappings {
        Ok(m) => m,
        Err(e) => {
            return step(
                "forwarded",
                LABEL,
                "warn",
                format!("Raptr couldn't read the router's forwards: {e}"),
            );
        }
    };
    let wanted: &[&str] = match protocol {
        Protocol::Tcp => &["tcp"],
        Protocol::Udp => &["udp"],
        Protocol::Both => &["tcp", "udp"],
    };
    let ours = |m: &&Mapping| m.external_port == port && wanted.contains(&m.protocol) && m.enabled;
    let here = |m: &&Mapping| {
        lan_ip.is_some_and(|ip| m.internal_client.trim().parse::<IpAddr>().ok() == Some(ip))
            && m.internal_port == port
    };
    let to_us: Vec<&Mapping> = mappings.iter().filter(ours).filter(here).collect();
    if wanted
        .iter()
        .all(|w| to_us.iter().any(|m| m.protocol == *w))
    {
        return step(
            "forwarded",
            LABEL,
            "ok",
            format!("Port {port} is forwarded to this computer."),
        );
    }
    if let Some(other) = mappings.iter().filter(ours).find(|m| !here(m)) {
        return with_fix(
            step(
                "forwarded",
                LABEL,
                "fail",
                format!(
                    "Port {port} is forwarded to {}:{}, not to this computer.",
                    other.internal_client, other.internal_port
                ),
            ),
            fix,
        );
    }
    with_fix(
        step(
            "forwarded",
            LABEL,
            "fail",
            if upnp_on {
                format!("Port {port} isn't forwarded to this computer yet.")
            } else {
                format!(
                    "Port {port} isn't forwarded to this computer. Turn on port forwarding \
                     (UPnP), or forward it by hand in the router's settings."
                )
            },
        ),
        fix,
    )
}

fn firewall_step(state: Option<Firewall>) -> p::CheckStep {
    const LABEL: &str = "The firewall";
    if !cfg!(target_os = "macos") {
        return step(
            "firewall",
            LABEL,
            "skipped",
            "Raptr only checks the firewall on macOS.",
        );
    }
    match state {
        None => step(
            "firewall",
            LABEL,
            "skipped",
            "Raptr couldn't read the firewall's settings.",
        ),
        Some(Firewall::Off) => step("firewall", LABEL, "ok", "The firewall is off."),
        Some(Firewall::On) => with_fix(
            step(
                "firewall",
                LABEL,
                "warn",
                "The firewall is on. If macOS asked whether to allow Java or the server, \
                 allow it; otherwise allow it in the firewall's options.",
            ),
            "open_firewall",
        ),
        Some(Firewall::BlockAll) => with_fix(
            step(
                "firewall",
                LABEL,
                "fail",
                "The firewall blocks every incoming connection. Turn off \"Block all \
                 incoming connections\" in its options.",
            ),
            "open_firewall",
        ),
    }
}

fn playit_step(share: &ShareStatus) -> p::CheckStep {
    const LABEL: &str = "playit.gg";
    match share.phase {
        SharePhase::Off => step("playit", LABEL, "skipped", "Not shared through playit.gg."),
        SharePhase::Online => step(
            "playit",
            LABEL,
            "ok",
            match &share.address {
                Some(a) => format!("Shared online at {a}."),
                None => "Shared online.".to_string(),
            },
        ),
        SharePhase::Waiting | SharePhase::Connecting => step(
            "playit",
            LABEL,
            "warn",
            share
                .message
                .clone()
                .unwrap_or_else(|| "Connecting to playit.gg…".into()),
        ),
        SharePhase::Problem => step(
            "playit",
            LABEL,
            "fail",
            share
                .message
                .clone()
                .unwrap_or_else(|| "Something's wrong with sharing.".into()),
        ),
    }
}

/// How to tell whether the server answers at an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    /// Minecraft Java's status ping.
    JavaPing,
    /// Bedrock's RakNet ping.
    Bedrock,
    /// Steam's player query (A2S), on this port.
    SourceQuery(u16),
    Tcp,
    /// UDP with nothing to ask: Raptr can't tell.
    None,
}

fn probe_for(recipe: &Recipe, config: &ServerConfig) -> Probe {
    if recipe.game == MINECRAFT_JAVA {
        return Probe::JavaPing;
    }
    if recipe.game == MINECRAFT_BEDROCK {
        return Probe::Bedrock;
    }
    if let Some(port) = recipe.source_query_port(&config.values) {
        return Probe::SourceQuery(port);
    }
    match main_protocol(recipe) {
        Protocol::Tcp | Protocol::Both => Probe::Tcp,
        Protocol::Udp => Probe::None,
    }
}

fn main_protocol(recipe: &Recipe) -> Protocol {
    recipe
        .variables
        .iter()
        .find(|v| v.kind == VariableKind::Port)
        .map_or(Protocol::Tcp, |v| v.protocol)
}

/// Asks at `ip`; `Some(detail)` when it answers, `None` when it doesn't (`Err` when
/// Raptr can't tell).
async fn answers(probe: Probe, ip: IpAddr, port: u16) -> std::result::Result<Option<String>, ()> {
    let addr = SocketAddr::new(ip, port);
    let wait = Duration::from_secs(3);
    Ok(match probe {
        Probe::JavaPing => within(4, crate::minecraft::ping::ping(&ip.to_string(), port))
            .await
            .and_then(|r| r.ok())
            .map(|ping| {
                format!(
                    "It answers: {} of {} players on{}.",
                    ping.online,
                    ping.max,
                    if ping.version.is_empty() {
                        String::new()
                    } else {
                        format!(", {}", ping.version)
                    }
                )
            }),
        Probe::Bedrock => network::bedrock_answers(addr, wait)
            .await
            .map(|_| "It answers.".to_string()),
        Probe::SourceQuery(query) => within(
            4,
            crate::runtime::steam::query_players(&ip.to_string(), query),
        )
        .await
        .and_then(|r| r.ok())
        .map(|(online, max)| format!("It answers: {online} of {max} players on.")),
        Probe::Tcp => network::tcp_answers(addr, wait)
            .await
            .then(|| "It accepts connections.".to_string()),
        Probe::None => return Err(()),
    })
}

/// Everything the check needs to know about the server.
struct Subject {
    config: ServerConfig,
    recipe: Recipe,
    state: ServerState,
    port: u16,
    protocol: Protocol,
}

fn subject(inner: &Inner, id: &str) -> Result<Subject> {
    let config = inner.config(id)?;
    let recipe = inner
        .recipe(&config.recipe)
        .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
    let port = recipe
        .main_port(&config.values)
        .ok_or_else(|| Error::InvalidState("This server has no port players connect to.".into()))?;
    Ok(Subject {
        state: inner.state(id)?,
        protocol: main_protocol(&recipe),
        port,
        config,
        recipe,
    })
}

async fn network_check(inner: Arc<Inner>, s: Subject, share: ShareStatus) -> p::NetworkCheck {
    let mut steps: Vec<p::CheckStep> = Vec::new();
    let mut join_address = None;
    let minecraft = is_minecraft(&s.recipe);

    // Running.
    steps.push(match s.state {
        ServerState::Running => step("running", "The server runs", "ok", "It's running."),
        ServerState::Starting => step(
            "running",
            "The server runs",
            "warn",
            "It's still starting. Check again once it's running.",
        ),
        _ => with_fix(
            step(
                "running",
                "The server runs",
                "fail",
                "It isn't running. Start it, then check again.",
            ),
            "start",
        ),
    });

    // On this computer.
    let probe = probe_for(&s.recipe, &s.config);
    const LOCAL: &str = "Answers on this computer";
    steps.push(match blocked_by(&steps, &["running"]) {
        Some(b) => skipped("local", LOCAL, b),
        None => match answers(probe, IpAddr::V4(Ipv4Addr::LOCALHOST), s.port).await {
            Ok(Some(detail)) => step("local", LOCAL, "ok", detail),
            Ok(None) => step(
                "local",
                LOCAL,
                "fail",
                format!(
                    "Nothing answers on port {} on this computer. The console may say why.",
                    s.port
                ),
            ),
            Err(()) => step(
                "local",
                LOCAL,
                "skipped",
                "Raptr can't ask this game whether it answers (it only uses UDP).",
            ),
        },
    });

    // On the network.
    const LAN: &str = "Answers on your network";
    let lan_ip = network::lan_ip();
    steps.push(match (blocked_by(&steps, &["running", "local"]), lan_ip) {
        (Some(b), _) => skipped("lan", LAN, b),
        (None, None) => step(
            "lan",
            LAN,
            "warn",
            "This computer isn't on a network, so only it can join.",
        ),
        (None, Some(ip)) => match answers(probe, ip, s.port).await {
            Ok(Some(_)) => step(
                "lan",
                LAN,
                "ok",
                format!("Players on your network can join at {ip}:{}.", s.port),
            ),
            Ok(None) => with_fix(
                step(
                    "lan",
                    LAN,
                    "fail",
                    format!(
                        "It answers on this computer but not at {ip}:{}. Something on this \
                         computer is blocking it, often the firewall.",
                        s.port
                    ),
                ),
                "open_firewall",
            ),
            Err(()) => step(
                "lan",
                LAN,
                "skipped",
                "Raptr can't ask this game whether it answers.",
            ),
        },
    });

    // The firewall (read-only).
    steps.push(firewall_step(network::firewall().await));

    // The router.
    let router = within(8, network::router_info())
        .await
        .map(|r| r.map_err(|e| e.to_string()));
    steps.push(router_step(&router));

    // The forward.
    const FORWARDED: &str = "The port is forwarded";
    let router_ok = matches!(&router, Some(Ok(r)) if !r.behind_cgnat);
    steps.push(match blocked_by(&steps, &["router"]) {
        Some(b) => skipped("forwarded", FORWARDED, b),
        None if !router_ok => step(
            "forwarded",
            FORWARDED,
            "skipped",
            "Raptr can't see the router's forwards without UPnP. If you forwarded the port \
             by hand, the internet check below tells whether it works.",
        ),
        None => {
            let mappings = within(20, network::mappings())
                .await
                .unwrap_or_else(|| Err(Error::Other("the router took too long".into())))
                .map_err(|e| e.to_string());
            forwarded_step(&mappings, s.port, s.protocol, lan_ip, s.config.upnp)
        }
    });

    // From the internet.
    const INTERNET: &str = "Reachable from the internet";
    let internet = if !minecraft {
        step(
            "internet",
            INTERNET,
            "skipped",
            "Raptr can only test Minecraft servers from the internet.",
        )
    } else if let Some(b) = blocked_by(&steps, &["running", "local"]).or_else(|| {
        steps
            .iter()
            .find(|st| st.key == "router" && st.status == "fail")
    }) {
        skipped("internet", INTERNET, b)
    } else {
        let bedrock = s.recipe.game == MINECRAFT_BEDROCK;
        match within(60, reachable_from_internet(&inner.http, bedrock, s.port)).await {
            Some(Ok(r)) if r.reachable => {
                join_address = Some(r.address.clone());
                step("internet", INTERNET, "ok", r.detail)
            }
            Some(Ok(r)) => step("internet", INTERNET, "fail", r.detail),
            Some(Err(e)) => step(
                "internet",
                INTERNET,
                "warn",
                format!("Raptr couldn't run the test: {e}"),
            ),
            None => step(
                "internet",
                INTERNET,
                "warn",
                "The test took too long. Try again in a minute.",
            ),
        }
    };
    let reachable = internet.status == "ok";
    steps.push(internet);
    // Forwarded by hand, where UPnP can't see it: it works, so it's not a failure.
    if reachable
        && let Some(f) = steps
            .iter_mut()
            .find(|st| st.key == "forwarded" && st.status == "fail")
    {
        f.status = "warn".into();
        f.detail = format!(
            "{} It's reachable anyway, so it's probably forwarded by hand.",
            f.detail
        );
        f.fix = None;
    }

    // playit.gg.
    let playit = match blocked_by(&steps, &["running"]) {
        Some(b) if share.phase != SharePhase::Off => skipped("playit", "playit.gg", b),
        _ => playit_step(&share),
    };
    if playit.status == "ok" && share.address.is_some() {
        join_address = share.address.clone();
    }
    steps.push(playit);

    p::NetworkCheck {
        steps,
        join_address,
    }
}

// Ports ------------------------------------------------------------------------------------

/// A port a Raptr server is set to use.
#[derive(Debug, Clone)]
struct PortUse {
    server_id: String,
    server_name: String,
    key: String,
    label: String,
    port: u16,
    protocol: Protocol,
}

fn port_uses(core: &Core) -> Vec<PortUse> {
    let mut out = Vec::new();
    for s in core.servers() {
        let Some(recipe) = core.recipe(&s.config.recipe) else {
            continue;
        };
        for v in recipe
            .variables
            .iter()
            .filter(|v| v.kind == VariableKind::Port)
        {
            let value = s.config.values.get(&v.key).unwrap_or(&v.default);
            if let Ok(port) = value.trim().parse() {
                out.push(PortUse {
                    server_id: s.config.id.clone(),
                    server_name: s.config.name.clone(),
                    key: v.key.clone(),
                    label: v.label.clone(),
                    port,
                    protocol: v.protocol,
                });
            }
        }
    }
    out
}

fn overlaps(a: Protocol, b: Protocol) -> bool {
    a == Protocol::Both || b == Protocol::Both || a == b
}

/// Which Raptr server (other than `id`'s setting `key`) is set to use `port`.
fn raptr_user(
    uses: &[PortUse],
    id: &str,
    key: Option<&str>,
    port: u16,
    protocol: Protocol,
) -> Option<String> {
    uses.iter()
        .filter(|u| u.port == port && overlaps(u.protocol, protocol))
        .find(|u| !(u.server_id == id && key.is_none_or(|k| k == u.key)))
        .map(|u| {
            let label = u.label.to_lowercase();
            if u.server_id == id {
                format!("this server ({label})")
            } else {
                format!("{} ({label})", u.server_name)
            }
        })
}

/// The first port from `from` up that `free` says is free (`None` past 65535, or after
/// 1000 tries).
fn next_free(from: u16, free: impl Fn(u16) -> bool) -> Option<u16> {
    (from..=u16::MAX).take(1000).find(|p| free(*p))
}

fn bind_free(port: u16, protocol: Protocol) -> bool {
    let (tcp, udp) = network::bindable(port);
    match protocol {
        Protocol::Tcp => tcp,
        Protocol::Udp => udp,
        Protocol::Both => tcp && udp,
    }
}

// Domains ----------------------------------------------------------------------------------

/// Where a domain should lead.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DomainTarget {
    /// This network's public address, and the server's port.
    Public { ip: IpAddr, port: u16 },
    /// A playit.gg address: a host, and a port when it isn't the game's default.
    Playit { host: String, port: Option<u16> },
}

/// A record the domain needs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    pub kind: &'static str,
    pub name: String,
    pub value: String,
    pub optional: bool,
    /// For SRV: the port it must name.
    pub port: Option<u16>,
}

fn split_host_port(address: &str) -> (String, Option<u16>) {
    match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => match port.parse() {
            Ok(p) => (host.to_lowercase(), Some(p)),
            Err(_) => (address.to_lowercase(), None),
        },
        _ => (address.to_lowercase(), None),
    }
}

/// The records `domain` needs to lead to `target`; Bedrock has no SRV records.
/// What a domain leads to: Minecraft Java (which also takes an SRV record), Bedrock, or
/// any other game (just the address; players type the port when it's not the game's
/// usual one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DomainGame {
    Java,
    Bedrock,
    Other,
}

impl DomainGame {
    /// The port players don't have to type.
    fn default_port(self) -> Option<u16> {
        match self {
            DomainGame::Java => Some(JAVA_PORT),
            DomainGame::Bedrock => Some(BEDROCK_PORT),
            DomainGame::Other => None,
        }
    }
}

pub(crate) fn wanted_records(domain: &str, target: &DomainTarget, game: DomainGame) -> Vec<Wanted> {
    let default = game.default_port().unwrap_or(0);
    let srv_name = format!("_minecraft._tcp.{domain}");
    let mut out = Vec::new();
    let (port, srv_target) = match target {
        DomainTarget::Public { ip, port } => {
            out.push(Wanted {
                kind: if ip.is_ipv4() { "A" } else { "AAAA" },
                name: domain.to_string(),
                value: ip.to_string(),
                optional: false,
                port: None,
            });
            (*port, domain.to_string())
        }
        DomainTarget::Playit { host, port } => {
            out.push(Wanted {
                kind: "CNAME",
                name: domain.to_string(),
                value: host.clone(),
                optional: false,
                port: None,
            });
            (port.unwrap_or(default), host.clone())
        }
    };
    if game == DomainGame::Java {
        out.push(Wanted {
            kind: "SRV",
            name: srv_name,
            value: format!("0 5 {port} {srv_target}"),
            optional: port == default,
            port: Some(port),
        });
    }
    out
}

/// How each wanted record stands against what DNS has, whether the domain works, and
/// what to type in the game.
pub(crate) fn check_domain(
    domain: &str,
    target: &DomainTarget,
    game: DomainGame,
    found: &Found,
) -> p::DomainCheck {
    let wanted = wanted_records(domain, target, game);
    let addresses = || {
        found
            .a
            .iter()
            .map(ToString::to_string)
            .chain(found.aaaa.iter().map(ToString::to_string))
            .collect::<Vec<_>>()
    };
    let same_host = |a: &str, b: &str| {
        a.trim_end_matches('.')
            .eq_ignore_ascii_case(b.trim_end_matches('.'))
    };
    let mut srv_ok = false;
    let records: Vec<p::DnsRecord> = wanted
        .iter()
        .map(|w| {
            let (status, found_value) = match w.kind {
                "A" | "AAAA" => {
                    let all = addresses();
                    if all.contains(&w.value) {
                        ("ok", Some(all.join(", ")))
                    } else if let Some(c) = &found.cname {
                        ("wrong", Some(format!("CNAME {c}")))
                    } else if all.is_empty() {
                        ("missing", None)
                    } else {
                        ("wrong", Some(all.join(", ")))
                    }
                }
                "CNAME" => match &found.cname {
                    Some(c) if same_host(c, &w.value) => ("ok", Some(c.clone())),
                    Some(c) => ("wrong", Some(c.clone())),
                    None if addresses().is_empty() => ("missing", None),
                    None => ("wrong", Some(addresses().join(", "))),
                },
                _ => {
                    let good = found.srv.iter().find(|s| {
                        Some(s.port) == w.port
                            && (same_host(&s.target, domain)
                                || matches!(target, DomainTarget::Playit { host, .. } if same_host(&s.target, host)))
                    });
                    match (good, found.srv.first()) {
                        (Some(s), _) => {
                            srv_ok = true;
                            ("ok", Some(s.value()))
                        }
                        (None, Some(s)) => ("wrong", Some(s.value())),
                        (None, None) => ("missing", None),
                    }
                }
            };
            p::DnsRecord {
                kind: w.kind.into(),
                name: w.name.clone(),
                value: w.value.clone(),
                found: found_value,
                status: status.into(),
                optional: w.optional,
            }
        })
        .collect();
    // Every needed record is there, and nothing there leads elsewhere (a wrong SRV
    // record wins over the address, even an optional one).
    let works = records
        .iter()
        .all(|r| r.status == "ok" || (r.optional && r.status == "missing"));
    let default = game.default_port();
    let port = match target {
        DomainTarget::Public { port, .. } => Some(*port),
        DomainTarget::Playit { port, .. } => port.or(default),
    };
    let join_with = if port.is_none() || port == default || (game == DomainGame::Java && srv_ok) {
        domain.to_string()
    } else {
        format!("{domain}:{}", port.unwrap_or_default())
    };
    p::DomainCheck {
        domain: domain.to_string(),
        records,
        works,
        join_with,
    }
}

// Geyser -----------------------------------------------------------------------------------

/// The Bedrock port of a Java server with Geyser (plugin or mod): from its config, or
/// Geyser's default when it hasn't written one yet.
fn geyser_port(folder: &Path, java_port: Option<u16>) -> Option<u16> {
    let has_jar = |dir: &str| {
        std::fs::read_dir(folder.join(dir)).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                name.starts_with("geyser") && name.ends_with(".jar")
            })
        })
    };
    let configs = ["plugins", "config"].iter().find_map(|dir| {
        let entries = std::fs::read_dir(folder.join(dir)).ok()?;
        entries.flatten().find_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !name.starts_with("geyser") || !e.path().is_dir() {
                return None;
            }
            let path = e.path().join("config.yml");
            path.is_file().then_some(path)
        })
    });
    if let Some(path) = configs {
        let text = std::fs::read_to_string(&path).ok()?;
        return Some(geyser_config_port(&text, java_port).unwrap_or(BEDROCK_PORT));
    }
    (has_jar("plugins") || has_jar("mods")).then_some(BEDROCK_PORT)
}

/// `bedrock.port` in Geyser's config.yml (`clone-remote-port: true` uses the Java port).
fn geyser_config_port(text: &str, java_port: Option<u16>) -> Option<u16> {
    let value: serde_norway::Value = serde_norway::from_str(text).ok()?;
    let bedrock = value.get("bedrock")?;
    if bedrock
        .get("clone-remote-port")
        .and_then(serde_norway::Value::as_bool)
        == Some(true)
    {
        return java_port;
    }
    bedrock
        .get("port")
        .and_then(serde_norway::Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p > 0)
}

// Forwarding now ---------------------------------------------------------------------------

/// Runs forwarded by hand (`upnp_forward`) whose forwards are being kept, by data
/// folder, server and process generation.
static KEPT: Mutex<Option<HashSet<(std::path::PathBuf, String, u64)>>> = Mutex::new(None);

/// Keeps the forwards of a run forwarded by hand while it lasts, then takes them away
/// (with UPnP on, the supervisor does this itself).
fn keep_until_stopped(
    inner: &Arc<Inner>,
    id: &str,
    generation: u64,
    ports: Vec<(u16, Protocol)>,
    name: String,
) {
    let key = (inner.paths.root().to_path_buf(), id.to_string(), generation);
    if !KEPT
        .lock()
        .unwrap()
        .get_or_insert_with(HashSet::new)
        .insert(key.clone())
    {
        return;
    }
    let (inner, id) = (inner.clone(), id.to_string());
    inner.rt.clone().spawn(async move {
        let mut waited = Duration::ZERO;
        while inner.is_same_process(&id, generation) {
            tokio::time::sleep(Duration::from_secs(10)).await;
            waited += Duration::from_secs(10);
            if waited >= Duration::from_secs(30 * 60) {
                waited = Duration::ZERO;
                for (port, protocol) in &ports {
                    let _ = network::forward(*port, *protocol, &format!("Raptr: {name}")).await;
                }
            }
        }
        for (port, protocol) in ports {
            network::unforward(port, protocol).await;
        }
        if let Some(kept) = KEPT.lock().unwrap().as_mut() {
            kept.remove(&key);
        }
    });
}

fn ports_text(ports: &[(u16, Protocol)]) -> String {
    let list: Vec<String> = ports.iter().map(|(p, _)| p.to_string()).collect();
    match list.as_slice() {
        [one] => format!("port {one}"),
        many => format!("ports {}", many.join(", ")),
    }
}

fn ports_detail(ports: &[(u16, Protocol)]) -> String {
    ports
        .iter()
        .map(|(port, protocol)| {
            let protocol = match protocol {
                Protocol::Tcp => "TCP",
                Protocol::Udp => "UDP",
                Protocol::Both => "TCP and UDP",
            };
            format!("{port} ({protocol})")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Forwards `ports` now and writes the result to the activity log.
pub(crate) async fn forward_logged(
    inner: &Inner,
    id: &str,
    name: &str,
    ports: &[(u16, Protocol)],
) -> Result<()> {
    let mut failed = None;
    for (port, protocol) in ports {
        if let Err(e) = network::forward(*port, *protocol, &format!("Raptr: {name}")).await {
            failed = Some(e);
            break;
        }
    }
    let event = match &failed {
        None => activity::Event::new(
            Kind::Network,
            format!("Forwarded {} on the router", ports_text(ports)),
        )
        .event("forward")
        .detail(ports_detail(ports)),
        Some(e) => activity::Event::new(Kind::Network, "Port forwarding failed")
            .event("forward_failed")
            .detail(e.to_string()),
    };
    inner.log(id, event);
    failed.map_or(Ok(()), Err)
}

impl Core {
    /// Checks step by step why people might not be able to join (see
    /// [`p::NetworkCheck`]). Each step has its own time limit; it never fails as a whole
    /// for a server that exists.
    pub fn network_check(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<p::NetworkCheck>> + 'static {
        let inner = self.inner.clone();
        let subject = subject(&inner, id);
        let share = self.playit_status(id);
        self.spawn(async move { Ok(network_check(inner, subject?, share).await) })
    }

    /// Whether `port` is free for the server's setting `key` (see [`p::PortCheck`]).
    pub fn port_check(&self, id: &str, port: u16, key: Option<&str>) -> Result<p::PortCheck> {
        if port == 0 {
            return Err(Error::InvalidState("Pick a port from 1 to 65535.".into()));
        }
        let info = self
            .server(id)
            .ok_or_else(|| Error::UnknownServer(id.into()))?;
        let uses = port_uses(self);
        let protocol = key
            .and_then(|k| uses.iter().find(|u| u.server_id == id && u.key == k))
            .map_or(Protocol::Both, |u| u.protocol);
        // While it runs, the server itself holds its own ports.
        let own_now: Vec<u16> = if info.state.can_kill() {
            uses.iter()
                .filter(|u| u.server_id == id)
                .map(|u| u.port)
                .collect()
        } else {
            Vec::new()
        };
        let used_by = |port: u16| -> Option<String> {
            raptr_user(&uses, id, key, port, protocol).or_else(|| {
                (!own_now.contains(&port) && !bind_free(port, protocol))
                    .then(|| "another app".to_string())
            })
        };
        let used = used_by(port);
        let suggestion = used
            .is_some()
            .then(|| next_free(port.saturating_add(1), |p| used_by(p).is_none()))
            .flatten();
        Ok(p::PortCheck {
            port,
            free: used.is_none(),
            used_by: used,
            suggestion,
        })
    }

    /// The router's port forwards, marked when they go to this computer and named by
    /// the Raptr server they're for.
    pub fn upnp_mappings(&self) -> impl Future<Output = Result<Vec<p::UpnpMapping>>> + 'static {
        let uses = port_uses(self);
        self.spawn(async move {
            let mappings = within(30, network::mappings()).await.unwrap_or_else(|| {
                Err(Error::Other("The router took too long to answer.".into()))
            })?;
            Ok(mappings
                .into_iter()
                .map(|m| {
                    let this_computer = network::is_this_computer(&m.internal_client);
                    let protocol = if m.protocol == "udp" {
                        Protocol::Udp
                    } else {
                        Protocol::Tcp
                    };
                    let server = this_computer
                        .then(|| {
                            uses.iter().find(|u| {
                                u.port == m.internal_port && overlaps(u.protocol, protocol)
                            })
                        })
                        .flatten()
                        .map(|u| u.server_name.clone());
                    p::UpnpMapping {
                        external_port: m.external_port,
                        protocol: m.protocol.into(),
                        internal_client: m.internal_client,
                        internal_port: m.internal_port,
                        description: m.description,
                        lease_secs: m.lease_secs,
                        this_computer,
                        server,
                    }
                })
                .collect())
        })
    }

    /// Forwards a running server's ports on the router now. Without "port forwarding"
    /// turned on, they stay forwarded until it stops.
    pub fn upnp_forward(&self, id: &str) -> impl Future<Output = Result<String>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            let s = subject(&inner, &id)?;
            if !s.state.can_stop() {
                return Err(Error::InvalidState(
                    "Start the server first: ports are forwarded while it runs.".into(),
                ));
            }
            let ports = s.recipe.public_ports(&s.config.values);
            forward_logged(&inner, &id, &s.config.name, &ports).await?;
            if !s.config.upnp
                && let Some(process) = inner.process(&id)
            {
                keep_until_stopped(
                    &inner,
                    &id,
                    process.generation,
                    ports.clone(),
                    s.config.name.clone(),
                );
            }
            Ok(format!(
                "Forwarded {} on the router{}.",
                ports_text(&ports),
                if s.config.upnp {
                    ""
                } else {
                    " until the server stops"
                }
            ))
        })
    }

    /// Takes a server's port forwards off the router.
    pub fn upnp_unforward(&self, id: &str) -> impl Future<Output = Result<String>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            let s = subject(&inner, &id)?;
            // Every port, so admin ports an older Raptr forwarded come off too.
            let ports = s.recipe.ports(&s.config.values);
            for (port, protocol) in &ports {
                network::unforward(*port, *protocol).await;
            }
            inner.log(
                &id,
                activity::Event::new(
                    Kind::Network,
                    format!(
                        "Removed the forwards of {} from the router",
                        ports_text(&ports)
                    ),
                )
                .event("unforward")
                .detail(ports_detail(&ports)),
            );
            Ok(if s.config.upnp && s.state.can_stop() {
                "Removed the forwards. Port forwarding is on, so they come back within half \
                 an hour; turn it off to keep them away."
                    .to_string()
            } else {
                "Removed the forwards from the router.".to_string()
            })
        })
    }

    /// The DNS records `domain` needs to lead to the server, and whether each is there.
    pub fn domain_check(
        &self,
        id: &str,
        domain: &str,
    ) -> impl Future<Output = Result<p::DomainCheck>> + 'static {
        let inner = self.inner.clone();
        let subject = subject(&inner, id);
        let share = self.playit_status(id);
        let domain = super::config::clean_domain(domain);
        self.spawn(async move {
            let s = subject?;
            let domain =
                domain?.ok_or_else(|| Error::InvalidState("Type a domain first.".into()))?;
            let game = if s.recipe.game == MINECRAFT_BEDROCK {
                DomainGame::Bedrock
            } else if is_minecraft(&s.recipe) {
                DomainGame::Java
            } else {
                DomainGame::Other
            };
            let target = match share.address.filter(|_| share.phase != SharePhase::Off) {
                Some(address) => {
                    let (host, port) = split_host_port(&address);
                    DomainTarget::Playit { host, port }
                }
                None => {
                    let router = within(8, network::router_info()).await.and_then(|r| r.ok());
                    let ip = match router.filter(|r| !r.behind_cgnat) {
                        Some(r) => r.external_ip,
                        None => within(25, super::tools::public_ip(&inner.http))
                            .await
                            .unwrap_or_else(|| Err(Error::Other("no answer in time".into())))
                            .map_err(|e| {
                                Error::Other(format!(
                                    "Raptr couldn't find your internet address, so it can't \
                                     say what the record should hold: {e}"
                                ))
                            })?,
                    };
                    DomainTarget::Public { ip, port: s.port }
                }
            };
            let found = within(20, dns::lookup(&domain))
                .await
                .unwrap_or_else(|| Err(Error::Other("DNS didn't answer in time.".into())))?;
            Ok(check_domain(&domain, &target, game, &found))
        })
    }

    /// How a running Minecraft Java server looks in the multiplayer list.
    pub fn server_list_ping(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<p::ListPing>> + 'static {
        let inner = self.inner.clone();
        let subject = subject(&inner, id);
        self.spawn(async move {
            let s = subject?;
            if s.recipe.game != MINECRAFT_JAVA {
                return Err(Error::InvalidState(
                    "The server list preview is for Minecraft Java servers.".into(),
                ));
            }
            if s.state != ServerState::Running {
                return Err(Error::InvalidState(
                    "Start the server first; the preview asks it how it looks.".into(),
                ));
            }
            let ping = crate::minecraft::ping::ping("127.0.0.1", s.port)
                .await
                .map_err(|e| {
                    Error::Other(format!("The server didn't answer the list ping: {e}"))
                })?;
            Ok(p::ListPing {
                motd: ping.motd_codes,
                online: ping.online,
                max: ping.max,
                version: ping.version,
                favicon: ping.favicon,
                latency_ms: ping.latency_ms,
            })
        })
    }

    /// The port Bedrock players join on: a Bedrock server's own, or Geyser's on a Java
    /// server that has it.
    pub fn bedrock_port(&self, id: &str) -> Option<u16> {
        let config = self.inner.config(id).ok()?;
        let recipe = self.inner.recipe(&config.recipe)?;
        let port = recipe.main_port(&config.values);
        match Edition::of(&recipe) {
            Some(Edition::Bedrock) => port,
            _ if recipe.game == MINECRAFT_JAVA => geyser_port(&self.inner.paths.server(id), port),
            _ => None,
        }
    }

    /// The server's last `days` days (see [`p::ActivitySummary`]).
    pub fn activity_summary(&self, id: &str, days: u32) -> p::ActivitySummary {
        let running = self
            .inner
            .state(id)
            .is_ok_and(|s| matches!(s, ServerState::Running | ServerState::Stopping));
        let (days, counts) = activity::summary(&self.inner.paths, id, days.clamp(1, 90), running);
        p::ActivitySummary {
            days: days
                .into_iter()
                .map(|d| p::ActivityDay {
                    date: d.date.format("%Y-%m-%d").to_string(),
                    uptime_secs: d.uptime_secs,
                    starts: d.starts,
                    crashes: d.crashes,
                    backups: d.backups,
                    peak_players: d.peak_players,
                })
                .collect(),
            counts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(list: &[(&str, &str)]) -> Vec<p::CheckStep> {
        list.iter()
            .map(|(k, s)| step(k, &format!("Step {k}"), s, ""))
            .collect()
    }

    #[test]
    fn steps_after_a_failure_are_skipped() {
        let done = steps(&[("running", "ok"), ("local", "fail")]);
        assert_eq!(
            blocked_by(&done, &["running", "local"]).map(|s| s.key.as_str()),
            Some("local")
        );
        assert!(blocked_by(&done, &["running"]).is_none());
        let unknown = steps(&[("running", "ok"), ("local", "skipped")]);
        assert!(blocked_by(&unknown, &["local"]).is_some());
        let warned = steps(&[("router", "warn")]);
        assert!(blocked_by(&warned, &["router"]).is_none());
        let s = skipped("lan", "On the network", &done[1]);
        assert_eq!(s.status, "skipped");
        assert!(s.detail.contains("Step local"));
    }

    fn router(external: &str) -> RouterInfo {
        RouterInfo {
            external_ip: external.parse().unwrap(),
            behind_cgnat: external.starts_with("100.") || external.starts_with("10."),
            gateway: "192.168.1.1".parse().unwrap(),
        }
    }

    #[test]
    fn cgnat_fails_with_playit_as_the_fix() {
        let s = router_step(&Some(Ok(router("100.72.1.2"))));
        assert_eq!(
            (s.status.as_str(), s.fix.as_deref()),
            ("fail", Some("playit"))
        );
        let s = router_step(&Some(Ok(router("203.0.113.9"))));
        assert_eq!((s.status.as_str(), s.fix), ("ok", None));
        let s = router_step(&Some(Err("no router".into())));
        assert_eq!(s.status, "warn");
    }

    fn mapping(port: u16, protocol: &'static str, client: &str) -> Mapping {
        Mapping {
            external_port: port,
            protocol,
            internal_client: client.into(),
            internal_port: port,
            description: "Raptr: Survival".into(),
            lease_secs: 3600,
            enabled: true,
        }
    }

    #[test]
    fn forwards_must_go_to_this_computer() {
        let me: Option<IpAddr> = Some("192.168.1.20".parse().unwrap());
        let ok = Ok(vec![mapping(25565, "tcp", "192.168.1.20")]);
        assert_eq!(
            forwarded_step(&ok, 25565, Protocol::Tcp, me, true).status,
            "ok"
        );
        // Bedrock-style "both" needs TCP and UDP.
        assert_eq!(
            forwarded_step(&ok, 25565, Protocol::Both, me, true).status,
            "fail"
        );
        let elsewhere = Ok(vec![mapping(25565, "tcp", "192.168.1.99")]);
        let s = forwarded_step(&elsewhere, 25565, Protocol::Tcp, me, false);
        assert_eq!(
            (s.status.as_str(), s.fix.as_deref()),
            ("fail", Some("upnp_on"))
        );
        assert!(s.detail.contains("192.168.1.99"));
        let none = Ok(vec![]);
        let s = forwarded_step(&none, 25565, Protocol::Tcp, me, true);
        assert_eq!(s.fix.as_deref(), Some("forward_now"));
        let unreadable = Err("not allowed".to_string());
        assert_eq!(
            forwarded_step(&unreadable, 25565, Protocol::Tcp, me, true).status,
            "warn"
        );
    }

    fn uses() -> Vec<PortUse> {
        let u = |id: &str, name: &str, key: &str, label: &str, port, protocol| PortUse {
            server_id: id.into(),
            server_name: name.into(),
            key: key.into(),
            label: label.into(),
            port,
            protocol,
        };
        vec![
            u(
                "smp",
                "Survival",
                "SERVER_PORT",
                "Game port",
                25565,
                Protocol::Tcp,
            ),
            u(
                "smp",
                "Survival",
                "QUERY_PORT",
                "Query port",
                25575,
                Protocol::Udp,
            ),
            u(
                "cr",
                "Creative",
                "SERVER_PORT",
                "Game port",
                25566,
                Protocol::Tcp,
            ),
        ]
    }

    #[test]
    fn ports_of_other_servers_are_named() {
        let uses = uses();
        assert_eq!(
            raptr_user(&uses, "cr", Some("SERVER_PORT"), 25565, Protocol::Tcp).as_deref(),
            Some("Survival (game port)")
        );
        // Its own setting doesn't count; its other settings do.
        assert_eq!(
            raptr_user(&uses, "smp", Some("SERVER_PORT"), 25565, Protocol::Tcp),
            None
        );
        assert_eq!(
            raptr_user(&uses, "smp", Some("SERVER_PORT"), 25575, Protocol::Both).as_deref(),
            Some("this server (query port)")
        );
        // TCP and UDP don't clash.
        assert_eq!(
            raptr_user(&uses, "cr", Some("SERVER_PORT"), 25575, Protocol::Tcp),
            None
        );
    }

    #[test]
    fn the_nearest_free_port_is_suggested() {
        let taken = [25566u16, 25567, 25568];
        assert_eq!(next_free(25566, |p| !taken.contains(&p)), Some(25569));
        assert_eq!(next_free(u16::MAX, |_| false), None);
    }

    fn found() -> Found {
        Found::default()
    }

    #[test]
    fn any_game_gets_a_domain_with_its_port() {
        let target = DomainTarget::Public {
            ip: "203.0.113.9".parse().unwrap(),
            port: 2456,
        };
        // Just the address: no SRV record, which only Minecraft Java reads.
        let wanted = wanted_records("vikings.example.com", &target, DomainGame::Other);
        assert_eq!(wanted.len(), 1);
        assert_eq!(wanted[0].kind, "A");
        let mut there = found();
        there.a = vec!["203.0.113.9".parse().unwrap()];
        let c = check_domain("vikings.example.com", &target, DomainGame::Other, &there);
        assert!(c.works);
        assert_eq!(c.join_with, "vikings.example.com:2456");
        // Through playit: a CNAME, and playit's port.
        let playit = DomainTarget::Playit {
            host: "abc.gl.at.ply.gg".into(),
            port: Some(31234),
        };
        let c = check_domain("vikings.example.com", &playit, DomainGame::Other, &found());
        assert_eq!(c.records[0].kind, "CNAME");
        assert_eq!(c.join_with, "vikings.example.com:31234");
    }

    #[test]
    fn a_public_domain_needs_an_a_record_and_srv_for_other_ports() {
        let target = DomainTarget::Public {
            ip: "203.0.113.9".parse().unwrap(),
            port: 25566,
        };
        let wanted = wanted_records("play.example.com", &target, DomainGame::Java);
        assert_eq!(wanted.len(), 2);
        assert_eq!(
            (wanted[0].kind, wanted[0].value.as_str()),
            ("A", "203.0.113.9")
        );
        assert_eq!(wanted[1].name, "_minecraft._tcp.play.example.com");
        assert_eq!(wanted[1].value, "0 5 25566 play.example.com");
        assert!(!wanted[1].optional);

        let nothing = check_domain("play.example.com", &target, DomainGame::Java, &found());
        assert!(!nothing.works);
        assert_eq!(nothing.records[0].status, "missing");
        assert_eq!(nothing.join_with, "play.example.com:25566");

        let mut there = found();
        there.a = vec!["203.0.113.9".parse().unwrap()];
        there.srv = vec![dns::Srv {
            priority: 0,
            weight: 5,
            port: 25566,
            target: "play.example.com".into(),
        }];
        let done = check_domain("play.example.com", &target, DomainGame::Java, &there);
        assert!(done.works);
        assert_eq!(done.join_with, "play.example.com");

        let mut wrong = there.clone();
        wrong.a = vec!["198.51.100.1".parse().unwrap()];
        let c = check_domain("play.example.com", &target, DomainGame::Java, &wrong);
        assert_eq!(c.records[0].status, "wrong");
        assert_eq!(c.records[0].found.as_deref(), Some("198.51.100.1"));
        assert!(!c.works);
    }

    #[test]
    fn the_default_port_makes_srv_optional_unless_it_is_wrong() {
        let target = DomainTarget::Public {
            ip: "203.0.113.9".parse().unwrap(),
            port: 25565,
        };
        let mut there = found();
        there.a = vec!["203.0.113.9".parse().unwrap()];
        let c = check_domain("mc.example.org", &target, DomainGame::Java, &there);
        assert!(c.records[1].optional);
        assert!(c.works);
        assert_eq!(c.join_with, "mc.example.org");
        there.srv = vec![dns::Srv {
            priority: 0,
            weight: 5,
            port: 25570,
            target: "mc.example.org".into(),
        }];
        assert!(!check_domain("mc.example.org", &target, DomainGame::Java, &there).works);
    }

    #[test]
    fn playit_needs_a_cname_and_bedrock_has_no_srv() {
        let (host, port) = split_host_port("cool-name.gl.at.ply.gg:12345");
        assert_eq!(
            (host.as_str(), port),
            ("cool-name.gl.at.ply.gg", Some(12345))
        );
        let target = DomainTarget::Playit { host, port };
        let java = wanted_records("play.example.com", &target, DomainGame::Java);
        assert_eq!(
            (java[0].kind, java[0].value.as_str()),
            ("CNAME", "cool-name.gl.at.ply.gg")
        );
        assert_eq!(java[1].value, "0 5 12345 cool-name.gl.at.ply.gg");

        let bedrock = check_domain("play.example.com", &target, DomainGame::Bedrock, &found());
        assert_eq!(bedrock.records.len(), 1);
        assert_eq!(bedrock.join_with, "play.example.com:12345");

        let short = DomainTarget::Playit {
            host: "x.joinmc.link".into(),
            port: None,
        };
        let mut there = found();
        there.cname = Some("x.joinmc.link".into());
        let c = check_domain("play.example.com", &short, DomainGame::Java, &there);
        assert!(c.works);
        assert_eq!(c.join_with, "play.example.com");
    }

    #[test]
    fn geyser_config_ports_are_read() {
        let config = "bedrock:\n  address: 0.0.0.0\n  port: 19133\n";
        assert_eq!(geyser_config_port(config, Some(25565)), Some(19133));
        let clone = "bedrock:\n  port: 19132\n  clone-remote-port: true\n";
        assert_eq!(geyser_config_port(clone, Some(25570)), Some(25570));

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(geyser_port(dir.path(), Some(25565)), None);
        std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
        std::fs::write(dir.path().join("plugins/Geyser-Spigot.jar"), b"").unwrap();
        assert_eq!(geyser_port(dir.path(), Some(25565)), Some(19132));
        std::fs::create_dir_all(dir.path().join("plugins/Geyser-Spigot")).unwrap();
        std::fs::write(dir.path().join("plugins/Geyser-Spigot/config.yml"), config).unwrap();
        assert_eq!(geyser_port(dir.path(), Some(25565)), Some(19133));
    }
}

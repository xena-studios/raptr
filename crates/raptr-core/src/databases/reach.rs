//! Opening a host to other computers (decision 0010, principle 3): off by default; on
//! the local network or the internet only when asked, for the addresses on its list,
//! and with TLS.
//!
//! The host's container stays published on 127.0.0.1 only. Through a published port the
//! engine sees connections come from the container engine's gateway, never the client's
//! own address, so it can't check them itself. Instead Raptr listens for the host on
//! its own port (every address, IPv4 and IPv6) and, for each connection:
//! - refuses it unless its address is on the list (and, on the local network, local),
//!   and when one address tries too often;
//! - when TLS is required, refuses it unless it starts TLS (PostgreSQL's `SSLRequest`
//!   or direct TLS; MariaDB's TLS request packet after the server's greeting; Valkey's
//!   own TLS-only port), so a password never crosses the network in plain;
//! - passes the bytes both ways to `127.0.0.1:<host port>` and nothing more. TLS is the
//!   database's own, end to end, with the host's certificate (see `tls`).
//!
//! Servers on this computer and in containers connect as they always did, without TLS:
//! the engine offers TLS but never requires it. Refused connections are counted and
//! written to the host's activity, at most once per address every 10 minutes.
//!
//! Raptr listens only while the host runs and it's opened; it stops with the host and
//! with Raptr, and comes back when the host starts again.

use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::allow::{self, Allowlist, Net};
use super::{DbEngine, DbHost, HostState, engines, host, tls};
use crate::server::Inner;
use crate::storage::activity::{self, Kind};
use crate::{Core, Error, Event, Result};

/// Who can reach a host besides this computer and its linked servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReachMode {
    #[default]
    Off,
    /// Computers on the local network, on the list.
    Lan,
    /// Computers anywhere, on the list. TLS is always required.
    Internet,
}

impl ReachMode {
    fn rank(self) -> u8 {
        match self {
            ReachMode::Off => 0,
            ReachMode::Lan => 1,
            ReachMode::Internet => 2,
        }
    }
}

/// An address or network allowed in, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowEntry {
    /// `192.168.1.20`, `192.168.1.0/24`, `2001:db8::/32`.
    pub address: String,
    /// What it is: "Alex's laptop".
    #[serde(default)]
    pub note: String,
}

/// A host's setting for other computers. Kept when turned off, so turning it on again
/// brings back its list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    #[serde(default)]
    pub mode: ReachMode,
    /// Where other computers connect. Raptr's own range (33306+ for MariaDB, 35432+ for
    /// PostgreSQL, 36379+ for Valkey); 0 until it's first opened.
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub allow: Vec<AllowEntry>,
    /// Refuse connections that don't use TLS. Always on for the internet.
    #[serde(default = "yes")]
    pub require_tls: bool,
    /// Forward the port on the router (UPnP), for the internet.
    #[serde(default)]
    pub upnp: bool,
    /// More names clients use for this computer (a DNS name pointing at it), put in its
    /// certificate.
    #[serde(default)]
    pub names: Vec<String>,
}

fn yes() -> bool {
    true
}

impl Default for Reach {
    fn default() -> Self {
        Self {
            mode: ReachMode::Off,
            port: 0,
            allow: Vec::new(),
            require_tls: true,
            upnp: false,
            names: Vec::new(),
        }
    }
}

impl Reach {
    pub fn is_default(&self) -> bool {
        self == &Reach::default()
    }

    /// Whether other computers may connect at all.
    pub fn is_open(&self) -> bool {
        self.mode != ReachMode::Off && self.port != 0
    }

    pub(crate) fn allowlist(&self) -> Allowlist {
        // Entries are checked when saved; one that no longer reads lets nobody in.
        Allowlist::parse(self.allow.iter().map(|e| e.address.as_str())).unwrap_or_default()
    }
}

/// A change to [`Reach`]: what isn't given stays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReachChange {
    pub mode: ReachMode,
    pub allow: Option<Vec<AllowEntry>>,
    pub port: Option<u16>,
    pub require_tls: Option<bool>,
    pub upnp: Option<bool>,
    pub names: Option<Vec<String>>,
    /// The person confirmed letting every address on the internet try (`0.0.0.0/0`).
    pub everyone: bool,
}

/// The most entries on a list, and names in a certificate.
const MAX_ENTRIES: usize = 64;
const MAX_NAMES: usize = 10;
const MAX_NOTE: usize = 100;

fn invalid(text: impl Into<String>) -> Error {
    Error::InvalidState(text.into())
}

/// The first port of Raptr's range for other computers, per engine.
pub fn first_port(engine: DbEngine) -> u16 {
    engines::spec(engine).first_port + 20_000
}

/// The range for Valkey's TLS port on 127.0.0.1.
fn first_tls_port() -> u16 {
    engines::spec(DbEngine::Valkey).first_port + 1000
}

/// The first port from `first` (within 100) that isn't `taken` and is `free`.
fn pick(first: u16, taken: &[u16], free: impl Fn(u16) -> bool) -> Option<u16> {
    (first..first.saturating_add(100)).find(|p| !taken.contains(p) && free(*p))
}

/// `old` with `change`, checked: refuses an empty list when opened, a non-local entry
/// on the local network, every address on the internet unless confirmed, TLS off on
/// the internet, and a port that's taken (`taken`: other hosts' ports; `free`: nothing
/// else on this computer has it).
pub fn checked(
    old: &Reach,
    change: ReachChange,
    engine: DbEngine,
    taken: &[u16],
    free: impl Fn(u16) -> bool,
) -> Result<Reach> {
    let mode = change.mode;
    let allow = match change.allow {
        None => old.allow.clone(),
        Some(entries) => {
            let mut out: Vec<AllowEntry> = Vec::new();
            for e in entries {
                let net = Net::parse(&e.address).map_err(invalid)?;
                let address = net.to_string();
                let note: String = e.note.trim().chars().take(MAX_NOTE).collect();
                match out.iter_mut().find(|o| o.address == address) {
                    Some(o) if o.note.is_empty() => o.note = note,
                    Some(_) => {}
                    None => out.push(AllowEntry { address, note }),
                }
            }
            if out.len() > MAX_ENTRIES {
                return Err(invalid(format!(
                    "That's more than {MAX_ENTRIES} entries. Use networks (192.168.1.0/24) to \
                     cover several computers."
                )));
            }
            out
        }
    };
    let require_tls = match (mode, change.require_tls) {
        (ReachMode::Internet, Some(false)) => {
            return Err(invalid(
                "Over the internet, connections must use TLS. Turn TLS off only for the local \
                 network.",
            ));
        }
        (ReachMode::Internet, _) => true,
        (_, wanted) => wanted.unwrap_or(old.require_tls),
    };
    let names = match change.names {
        None => old.names.clone(),
        Some(names) => {
            let mut out: Vec<String> = Vec::new();
            for n in names {
                let n = n.trim().trim_end_matches('.').to_lowercase();
                if n.is_empty() || out.contains(&n) {
                    continue;
                }
                if !tls::valid_name(&n) {
                    return Err(invalid(format!(
                        "\"{n}\" isn't a name or address a certificate can have."
                    )));
                }
                out.push(n);
            }
            if out.len() > MAX_NAMES {
                return Err(invalid(format!("Give at most {MAX_NAMES} names.")));
            }
            out
        }
    };
    let port = match change.port {
        Some(p) if p < 1024 => {
            return Err(invalid("Pick a port from 1024 to 65535."));
        }
        Some(p) if taken.contains(&p) => {
            return Err(invalid(format!(
                "Port {p} is another database host's. Pick another."
            )));
        }
        Some(p) if p != old.port && !free(p) => {
            return Err(invalid(format!(
                "Port {p} is in use by another program. Pick another."
            )));
        }
        Some(p) => p,
        None if mode == ReachMode::Off => old.port,
        None if old.port != 0 && !taken.contains(&old.port) => old.port,
        None => pick(first_port(engine), taken, free).ok_or_else(|| {
            invalid("Every port Raptr could use for other computers is taken. Pick one.")
        })?,
    };
    let reach = Reach {
        mode,
        port,
        allow,
        require_tls,
        upnp: change.upnp.unwrap_or(old.upnp),
        names,
    };
    if mode == ReachMode::Off {
        return Ok(reach);
    }
    let list = reach.allowlist();
    if list.is_empty() {
        return Err(invalid(
            "Add who may connect first: an address like 192.168.1.20 or a network like \
             192.168.1.0/24.",
        ));
    }
    if mode == ReachMode::Lan
        && let Some(n) = list.nets().iter().find(|n| !n.is_local())
    {
        return Err(invalid(format!(
            "{n} isn't on a local network, so it can't connect over the local network. \
             Choose the internet for it, or allow local addresses only."
        )));
    }
    if mode == ReachMode::Internet && list.has_everyone() && !change.everyone {
        return Err(invalid(
            "Allowing every address (0.0.0.0/0 or ::/0) lets anyone on the internet try to \
             sign in to these databases, with only the password in the way. Allow just the \
             addresses that need it, or confirm opening to everyone.",
        ));
    }
    Ok(reach)
}

/// Whether `new` lets in anything `old` didn't: a wider mode, an address not on the old
/// list, TLS no longer required, or the router forwarding. Narrowing never needs asking.
pub fn widens(old: &Reach, new: &Reach) -> bool {
    if new.mode == ReachMode::Off {
        return false;
    }
    if new.mode.rank() > old.mode.rank() || !old.is_open() {
        return true;
    }
    let before = old.allowlist();
    let added = new
        .allowlist()
        .nets()
        .iter()
        .any(|n| !before.nets().iter().any(|b| b.covers(n)));
    added
        || (old.require_tls && !new.require_tls)
        || (new.mode == ReachMode::Internet && new.upnp && !old.upnp)
}

// The forwarder --------------------------------------------------------------------

/// How long a client has to start TLS, and the most connections at once per host.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: usize = 200;
/// The most new connections one address may open in a minute (so passwords can't be
/// guessed quickly).
const PER_MINUTE: u32 = 30;
/// How often one address's refusals are written to the activity, and how many lines
/// refusals may write in an hour in all.
const LOG_EVERY: Duration = Duration::from_secs(10 * 60);
const LOG_PER_HOUR: u32 = 20;

/// What the forwarder checks, replaced as the host's setting or port changes.
#[derive(Debug, Clone)]
pub(crate) struct Rules {
    pub allow: Allowlist,
    pub lan_only: bool,
    pub require_tls: bool,
    pub engine: DbEngine,
    /// Where the database is, on 127.0.0.1.
    pub target: u16,
}

/// Why a connection was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    NotAllowed,
    NotLocal,
    TooOften,
    TooMany,
    NoTls,
}

impl Refusal {
    fn why(self) -> &'static str {
        match self {
            Refusal::NotAllowed => "not on the list",
            Refusal::NotLocal => "not on the local network",
            Refusal::TooOften => "too many connections in a minute",
            Refusal::TooMany => "too many connections at once",
            Refusal::NoTls => "didn't use TLS",
        }
    }
}

impl Rules {
    fn admit(&self, ip: IpAddr) -> std::result::Result<(), Refusal> {
        let ip = ip.to_canonical();
        if self.lan_only && !allow::is_local(ip) {
            return Err(Refusal::NotLocal);
        }
        if !self.allow.allows(ip) {
            return Err(Refusal::NotAllowed);
        }
        Ok(())
    }
}

/// Connections per address this minute, and what refusals were written down.
#[derive(Debug, Default)]
struct Gate {
    minute: HashMap<IpAddr, (Instant, u32)>,
    /// Per address: when it was last written down, and refusals since.
    logged: HashMap<IpAddr, (Instant, u64)>,
    hour: Option<(Instant, u32)>,
}

impl Gate {
    fn too_often(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.minute.len() > 4096 {
            self.minute
                .retain(|_, (start, _)| now.duration_since(*start) < Duration::from_secs(60));
        }
        let (start, count) = self.minute.entry(ip).or_insert((now, 0));
        if now.duration_since(*start) >= Duration::from_secs(60) {
            *start = now;
            *count = 0;
        }
        *count += 1;
        *count > PER_MINUTE
    }

    /// A refusal from `ip`: how many to write down now (this one and those not written
    /// since), or `None` to stay quiet.
    fn refused(&mut self, ip: IpAddr, now: Instant) -> Option<u64> {
        if self.logged.len() > 4096 {
            self.logged
                .retain(|_, (at, _)| now.duration_since(*at) < LOG_EVERY);
        }
        let due = match self.logged.get_mut(&ip) {
            Some((at, since)) => {
                *since += 1;
                (now.duration_since(*at) >= LOG_EVERY).then_some(*since)
            }
            None => Some(1),
        }?;
        let hour = self.hour.get_or_insert((now, 0));
        if now.duration_since(hour.0) >= Duration::from_secs(3600) {
            *hour = (now, 0);
        }
        if hour.1 >= LOG_PER_HOUR {
            return None;
        }
        hour.1 += 1;
        self.logged.insert(ip, (now, 0));
        Some(due)
    }
}

/// What a running forwarder shares with its connections.
pub(crate) struct Shared {
    rules: RwLock<Arc<Rules>>,
    gate: Mutex<Gate>,
    slots: Arc<tokio::sync::Semaphore>,
    refused: AtomicU64,
    passed: AtomicU64,
    /// The router's answer, for the internet with UPnP.
    router: Mutex<Option<String>>,
    /// Writes a line to the host's activity: (text, detail).
    log: Box<dyn Fn(String, String) + Send + Sync>,
}

impl Shared {
    pub(crate) fn new(rules: Rules, log: Box<dyn Fn(String, String) + Send + Sync>) -> Self {
        Self {
            rules: RwLock::new(Arc::new(rules)),
            gate: Mutex::new(Gate::default()),
            slots: Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS)),
            refused: AtomicU64::new(0),
            passed: AtomicU64::new(0),
            router: Mutex::new(None),
            log,
        }
    }

    fn rules(&self) -> Arc<Rules> {
        self.rules.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_rules(&self, rules: Rules) {
        *self.rules.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(rules);
    }

    pub(crate) fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }

    pub(crate) fn passed(&self) -> u64 {
        self.passed.load(Ordering::Relaxed)
    }

    fn refuse(&self, ip: IpAddr, why: Refusal) {
        self.refused.fetch_add(1, Ordering::Relaxed);
        let ip = ip.to_canonical();
        let due = self
            .gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .refused(ip, Instant::now());
        if let Some(count) = due {
            let detail = if count > 1 {
                format!("{count} tries in the last 10 minutes")
            } else {
                String::new()
            };
            (self.log)(
                format!("Refused a connection from {ip}: {}", why.why()),
                detail,
            );
        }
    }
}

/// Listens on `port` on every address, IPv4 and IPv6 (IPv4 alone where there's no
/// IPv6). The error says what to do.
pub(crate) fn bind(port: u16) -> Result<std::net::TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};
    let open = |domain: Domain, addr: SocketAddr| -> std::io::Result<std::net::TcpListener> {
        let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
        if domain == Domain::IPV6 {
            socket.set_only_v6(false)?;
        }
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.bind(&addr.into())?;
        socket.listen(128)?;
        socket.set_nonblocking(true)?;
        Ok(socket.into())
    };
    let v6 = SocketAddr::from((Ipv6Addr::UNSPECIFIED, port));
    let v4 = SocketAddr::from(([0, 0, 0, 0], port));
    open(Domain::IPV6, v6)
        .or_else(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied => Err(e),
            _ => open(Domain::IPV4, v4),
        })
        .map_err(|e| {
            Error::Other(match e.kind() {
                std::io::ErrorKind::AddrInUse => format!(
                    "Port {port} is in use by another program, so other computers can't \
                     connect. Pick another port."
                ),
                _ => format!("Raptr couldn't listen on port {port}: {e}"),
            })
        })
}

/// Whether nothing on this computer listens on `port` on any address.
pub(crate) fn port_free(port: u16) -> bool {
    bind(port).is_ok() && crate::runtime::docker::db::port_free(port)
}

/// Accepts connections until it's dropped (aborted), each checked and passed on.
pub(crate) async fn serve(listener: std::net::TcpListener, shared: Arc<Shared>) {
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else {
                    // Out of file handles and the like: a moment, then on.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let ip = peer.ip().to_canonical();
                let rules = shared.rules();
                if let Err(why) = rules.admit(ip) {
                    shared.refuse(ip, why);
                    continue;
                }
                let too_often = shared
                    .gate
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .too_often(ip, Instant::now());
                if too_often {
                    shared.refuse(ip, Refusal::TooOften);
                    continue;
                }
                let Ok(slot) = shared.slots.clone().try_acquire_owned() else {
                    shared.refuse(ip, Refusal::TooMany);
                    continue;
                };
                shared.passed.fetch_add(1, Ordering::Relaxed);
                let shared = shared.clone();
                connections.spawn(async move {
                    let _slot = slot;
                    match pass(stream, &rules).await {
                        Ok(true) => {}
                        Ok(false) => shared.refuse(ip, Refusal::NoTls),
                        Err(e) => tracing::debug!("a connection from {ip} ended: {e}"),
                    }
                });
            }
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

/// PostgreSQL's `SSLRequest` and `GSSENCRequest`.
const PG_SSL_REQUEST: [u8; 8] = [0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x2f];
const PG_GSS_REQUEST: [u8; 8] = [0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x30];
/// The first byte of a TLS handshake.
const TLS_HANDSHAKE: u8 = 0x16;
/// MariaDB's "client wants TLS" capability, and its TLS request's size.
const MYSQL_CLIENT_SSL: u32 = 0x0800;
const MYSQL_SSL_REQUEST_LEN: usize = 32;

const NO_TLS: &str = "Raptr: connections from other computers must use TLS. Connect with \
                      TLS and the host's CA certificate (see the host's page in Raptr).";

/// Passes one connection to the database. False when it was refused for not starting
/// TLS (it's been told why, where the protocol allows).
async fn pass(mut client: TcpStream, rules: &Rules) -> std::io::Result<bool> {
    let _ = client.set_nodelay(true);
    let connect = || async {
        let upstream = tokio::time::timeout(
            HANDSHAKE_LIMIT,
            TcpStream::connect(("127.0.0.1", rules.target)),
        )
        .await
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))??;
        let _ = upstream.set_nodelay(true);
        Ok::<_, std::io::Error>(upstream)
    };
    // Valkey's target is its TLS-only port when TLS is required: it refuses plain itself.
    let check = rules.require_tls && rules.engine != DbEngine::Valkey;
    let mut upstream = if check {
        match tokio::time::timeout(
            HANDSHAKE_LIMIT,
            starts_tls(&mut client, rules.engine, connect),
        )
        .await
        {
            Ok(Ok(Some(upstream))) => upstream,
            Ok(Ok(None)) => return Ok(false),
            Ok(Err(e)) => return Err(e),
            Err(_) => return Ok(false),
        }
    } else {
        connect().await?
    };
    tokio::io::copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(true)
}

/// Waits for the client to start TLS, telling the database it wants it; the connection
/// to the database then, or `None` (the client was told why).
async fn starts_tls<F, Fut>(
    client: &mut TcpStream,
    engine: DbEngine,
    connect: F,
) -> std::io::Result<Option<TcpStream>>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = std::io::Result<TcpStream>>,
{
    match engine {
        DbEngine::Postgres => {
            // At most one GSSAPI request first (answered "no" here), then TLS.
            for _ in 0..2 {
                let mut first = [0u8; 8];
                client.read_exact(&mut first[..1]).await?;
                if first[0] == TLS_HANDSHAKE {
                    let mut upstream = connect().await?;
                    upstream.write_all(&first[..1]).await?;
                    return Ok(Some(upstream));
                }
                client.read_exact(&mut first[1..]).await?;
                if first == PG_SSL_REQUEST {
                    let mut upstream = connect().await?;
                    upstream.write_all(&first).await?;
                    return Ok(Some(upstream));
                }
                if first != PG_GSS_REQUEST {
                    break;
                }
                client.write_all(b"N").await?;
            }
            let _ = client.write_all(&pg_error(NO_TLS)).await;
            Ok(None)
        }
        DbEngine::Mariadb => {
            let mut upstream = connect().await?;
            // The server's greeting goes first.
            let mut header = [0u8; 4];
            upstream.read_exact(&mut header).await?;
            let len = u32::from_le_bytes([header[0], header[1], header[2], 0]) as usize;
            if len > 64 * 1024 {
                return Err(std::io::Error::other("the greeting is too long"));
            }
            let mut greeting = vec![0u8; len];
            upstream.read_exact(&mut greeting).await?;
            client.write_all(&header).await?;
            client.write_all(&greeting).await?;
            // The client's answer: a TLS request (its capabilities, nothing about who it
            // is), or straight to signing in.
            let mut answer = [0u8; 8];
            client.read_exact(&mut answer).await?;
            let len = u32::from_le_bytes([answer[0], answer[1], answer[2], 0]) as usize;
            let caps = u32::from_le_bytes([answer[4], answer[5], answer[6], answer[7]]);
            if len == MYSQL_SSL_REQUEST_LEN && caps & MYSQL_CLIENT_SSL != 0 {
                upstream.write_all(&answer).await?;
                return Ok(Some(upstream));
            }
            let _ = client
                .write_all(&mysql_error(answer[3].wrapping_add(1), NO_TLS))
                .await;
            Ok(None)
        }
        DbEngine::Valkey => connect().await.map(Some),
    }
}

/// PostgreSQL's `ErrorResponse`: FATAL, "invalid authorization specification".
fn pg_error(message: &str) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, value) in [
        (b'S', "FATAL"),
        (b'V', "FATAL"),
        (b'C', "28000"),
        (b'M', message),
    ] {
        body.push(field);
        body.extend_from_slice(value.as_bytes());
        body.push(0);
    }
    body.push(0);
    let mut out = vec![b'E'];
    out.extend_from_slice(&(u32::try_from(body.len() + 4).unwrap_or(u32::MAX)).to_be_bytes());
    out.extend(body);
    out
}

/// MariaDB's error packet: 1045, "access denied".
fn mysql_error(sequence: u8, message: &str) -> Vec<u8> {
    let mut payload = vec![0xff];
    payload.extend_from_slice(&1045u16.to_le_bytes());
    payload.extend_from_slice(b"#28000");
    payload.extend_from_slice(message.as_bytes());
    let len = u32::try_from(payload.len()).unwrap_or(0).to_le_bytes();
    let mut out = vec![len[0], len[1], len[2], sequence];
    out.extend(payload);
    out
}

// Running forwarders, per host --------------------------------------------------------

/// The forwarder of each open host, or why it isn't listening.
#[derive(Default)]
pub(crate) struct Forwarders(Mutex<HashMap<String, Slot>>);

impl std::fmt::Debug for Forwarders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Forwarders").finish_non_exhaustive()
    }
}

struct Slot {
    port: u16,
    upnp: bool,
    running: Option<Running>,
    error: Option<String>,
}

struct Running {
    shared: Arc<Shared>,
    task: tokio::task::AbortHandle,
    router: Option<tokio::task::AbortHandle>,
    rt: tokio::runtime::Handle,
    port: u16,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
        if let Some(router) = self.router.take() {
            router.abort();
            let port = self.port;
            self.rt.spawn(async move {
                crate::integrations::network::unforward(
                    port,
                    crate::catalog::recipe::Protocol::Tcp,
                )
                .await;
            });
        }
    }
}

/// The activity log's id for a host's own entries (the same as its backups').
pub fn activity_id(host: &str) -> String {
    super::dumps::backup_id(host)
}

fn record(inner: &Inner, host: &str, text: String, detail: String, event: &str) {
    activity::Event::new(Kind::Network, text)
        .event(event)
        .detail(detail)
        .record(&inner.paths, &activity_id(host));
    inner.emit(Event::DatabasesChanged);
}

/// What the forwarder of `h` checks now; an error when it can't run yet.
fn rules_of(h: &DbHost) -> std::result::Result<Rules, String> {
    let target = if h.engine == DbEngine::Valkey && h.reach.require_tls {
        h.tls_port.ok_or_else(|| {
            format!(
                "{} hasn't got TLS on yet. Restart it to turn TLS on.",
                h.name
            )
        })?
    } else {
        h.port
    };
    Ok(Rules {
        allow: h.reach.allowlist(),
        lan_only: h.reach.mode == ReachMode::Lan,
        require_tls: h.reach.require_tls,
        engine: h.engine,
        target,
    })
}

/// Listens for `host` when it runs and is open, and stops when it isn't: called when
/// its state or setting changes. A port that can't be had is kept as its problem (and
/// tried again at the next change).
pub(crate) fn sync(inner: &Inner, id: &str) {
    let state = inner.dbs.snapshot();
    let wanted = state
        .host(id)
        .filter(|h| h.reach.is_open() && inner.dbs.live(id).state == HostState::Running);
    let mut slots = inner.dbs.reach.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(h) = wanted else {
        slots.remove(id);
        return;
    };
    let upnp = h.reach.mode == ReachMode::Internet && h.reach.upnp;
    let rules = match rules_of(h) {
        Ok(r) => r,
        Err(e) => {
            slots.insert(
                id.to_string(),
                Slot {
                    port: h.reach.port,
                    upnp,
                    running: None,
                    error: Some(e),
                },
            );
            return;
        }
    };
    if let Some(slot) = slots.get(id)
        && let Some(running) = &slot.running
        && slot.port == h.reach.port
        && slot.upnp == upnp
    {
        running.shared.set_rules(rules);
        return;
    }
    // A new port, or nothing listening: start afresh (the old one stops first).
    slots.remove(id);
    let slot = match bind(h.reach.port) {
        Ok(listener) => {
            let weak = inner.weak();
            let host_id = id.to_string();
            let log = Box::new(move |text: String, detail: String| {
                if let Some(inner) = weak.upgrade() {
                    record(&inner, &host_id, text, detail, "db_reach_refused");
                }
            });
            let shared = Arc::new(Shared::new(rules, log));
            let task = inner
                .rt
                .spawn(serve(listener, shared.clone()))
                .abort_handle();
            let router = upnp.then(|| {
                inner
                    .rt
                    .spawn(keep_forwarded(
                        inner.weak(),
                        id.to_string(),
                        h.name.clone(),
                        h.reach.port,
                        shared.clone(),
                    ))
                    .abort_handle()
            });
            tracing::info!(
                "{} is open to other computers on port {}",
                h.name,
                h.reach.port
            );
            Slot {
                port: h.reach.port,
                upnp,
                running: Some(Running {
                    shared,
                    task,
                    router,
                    rt: inner.rt.clone(),
                    port: h.reach.port,
                }),
                error: None,
            }
        }
        Err(e) => {
            record(
                inner,
                id,
                format!("Other computers can't connect to {}", h.name),
                e.to_string(),
                "db_reach_failed",
            );
            Slot {
                port: h.reach.port,
                upnp,
                running: None,
                error: Some(e.to_string()),
            }
        }
    };
    slots.insert(id.to_string(), slot);
}

/// Forwards the port on the router while the forwarder runs, renewing before the
/// router's lease ends; the activity hears only about changes.
async fn keep_forwarded(
    inner: std::sync::Weak<Inner>,
    host: String,
    name: String,
    port: u16,
    shared: Arc<Shared>,
) {
    let mut last_ok: Option<bool> = None;
    loop {
        let result = crate::integrations::network::forward(
            port,
            crate::catalog::recipe::Protocol::Tcp,
            &format!("Raptr: {name} database"),
        )
        .await;
        let ok = result.is_ok();
        let said = match &result {
            Ok(()) => format!("Port {port} is forwarded on your router."),
            Err(e) => format!("Port forwarding failed: {e}"),
        };
        *shared.router.lock().unwrap_or_else(|e| e.into_inner()) = Some(said.clone());
        if last_ok != Some(ok) {
            last_ok = Some(ok);
            if let Some(inner) = inner.upgrade() {
                let event = if ok { "forward" } else { "forward_failed" };
                record(&inner, &host, said, String::new(), event);
            }
        }
        tokio::time::sleep(Duration::from_secs(if ok { 50 * 60 } else { 5 * 60 })).await;
    }
}

/// Whether `host` is opened to other computers on purpose (its setting is on), and the
/// port Raptr listens on for it then. Anything else listening beyond 127.0.0.1 for a
/// database host isn't Raptr's doing.
pub(crate) fn opened_on_purpose(inner: &Inner, host: &str) -> Option<u16> {
    let state = inner.dbs.snapshot();
    let h = state.host(host)?;
    h.reach.is_open().then_some(h.reach.port)
}

/// Whether Raptr's forwarder listens for `host` now (`Ok(false)`: it isn't meant to,
/// the host being stopped or closed), or why it can't.
pub(crate) fn forwarder(inner: &Inner, host: &str) -> std::result::Result<bool, String> {
    let slots = inner.dbs.reach.0.lock().unwrap_or_else(|e| e.into_inner());
    match slots.get(host) {
        Some(slot) if slot.running.is_some() => Ok(true),
        Some(slot) => Err(slot
            .error
            .clone()
            .unwrap_or_else(|| "it isn't listening".into())),
        None => Ok(false),
    }
}

/// The host is gone: stop listening and forget its CA.
pub(crate) fn forget(inner: &Inner, host: &str) {
    inner
        .dbs
        .reach
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(host);
    tls::remove(&inner.paths, host);
}

// TLS in the container ------------------------------------------------------------------

/// The names the host's certificate is for, now.
fn cert_names(h: &DbHost) -> Vec<String> {
    let computer = sysinfo::System::host_name();
    let public = if h.reach.mode == ReachMode::Internet {
        cached_public_ip()
    } else {
        None
    };
    tls::server_names(
        &h.id,
        computer.as_deref(),
        crate::integrations::network::lan_ip(),
        public,
        &h.reach.names,
    )
}

/// What a start puts in the container for TLS, when the host has its CA.
pub(crate) struct StartTls {
    pub cert: tls::ServerCert,
}

/// The label a container started with TLS has.
pub(crate) const TLS_LABEL: &str = "raptr.tls";

impl StartTls {
    pub(crate) fn for_start(inner: &Inner, h: &DbHost) -> Result<Option<StartTls>> {
        if !tls::has_ca(&inner.paths, &h.id) {
            return Ok(None);
        }
        Ok(Some(StartTls {
            cert: tls::issue(&inner.paths, &h.id, &cert_names(h))?,
        }))
    }

    pub(crate) fn files(&self) -> [(&'static str, &[u8], u32); 3] {
        [
            (engines::TLS_CERT_FILE, self.cert.cert.as_bytes(), 0o644),
            (engines::TLS_KEY_FILE, self.cert.key.as_bytes(), 0o600),
            (engines::TLS_CA_FILE, self.cert.ca.as_bytes(), 0o644),
        ]
    }
}

/// A port for Valkey's TLS on 127.0.0.1: the one it had if still free, else the next.
pub(crate) fn tls_port(inner: &Inner, h: &DbHost, avoid: &[u16]) -> Result<u16> {
    let state = inner.dbs.snapshot();
    let mut taken: Vec<u16> = state
        .hosts
        .iter()
        .filter(|o| o.id != h.id)
        .flat_map(|o| [Some(o.port), o.tls_port])
        .flatten()
        .collect();
    taken.extend_from_slice(avoid);
    let current = state.host(&h.id).and_then(|o| o.tls_port);
    let port = match current {
        Some(p) if !taken.contains(&p) && crate::runtime::docker::db::port_free(p) => p,
        _ => pick(
            first_tls_port(),
            &taken,
            crate::runtime::docker::db::port_free,
        )
        .ok_or_else(|| Error::Other("Every port Raptr could give Valkey's TLS is taken.".into()))?,
    };
    if current != Some(port) {
        inner.dbs.modify(&inner.paths, |s| {
            if let Some(o) = s.hosts.iter_mut().find(|o| o.id == h.id) {
                o.tls_port = Some(port);
            }
            Ok(())
        })?;
    }
    Ok(port)
}

/// Puts TLS in the running host: a fresh certificate, read without a restart where the
/// engine can; a host started before it had TLS is restarted. The caller holds its
/// lock. What happened, for the person.
async fn load_tls(inner: &Arc<Inner>, h: &DbHost) -> Result<Option<String>> {
    tls::ensure_ca(&inner.paths, &h.id)?;
    let docker = crate::runtime::docker::connect().await?;
    let name = host::docker_name(&inner.paths, &h.id);
    let has_tls = crate::runtime::docker::db::label_of(&docker, &name, TLS_LABEL)
        .await
        .is_some();
    if !has_tls {
        host::stop_locked(inner, &h.id).await?;
        host::start_locked(inner, &h.id, &|_| {}).await?;
        return Ok(Some(format!("{} restarted to turn TLS on.", h.name)));
    }
    let Some(sql) = engines::tls_reload_sql(h.engine) else {
        // Valkey reads its certificate as it starts: new names wait for its next start.
        return Ok(None);
    };
    let start = StartTls::for_start(inner, h)?.expect("it has its CA");
    crate::runtime::docker::db::put_owned_files(
        &docker,
        &name,
        engines::TLS_DIR,
        engines::ENGINE_UID,
        &start.files(),
    )
    .await?;
    host::admin_sql(inner, h, sql, &[]).await?;
    Ok(None)
}

// The internet address ------------------------------------------------------------------

static PUBLIC_IP: Mutex<Option<(Instant, IpAddr)>> = Mutex::new(None);

fn cached_public_ip() -> Option<IpAddr> {
    PUBLIC_IP
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map(|(_, ip)| ip)
}

/// This network's internet address, asked at most every 10 minutes.
async fn public_ip(inner: &Inner) -> Option<IpAddr> {
    let fresh = PUBLIC_IP
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .filter(|(at, _)| at.elapsed() < Duration::from_secs(600));
    if let Some((_, ip)) = fresh {
        return Some(ip);
    }
    let ip = tokio::time::timeout(
        Duration::from_secs(8),
        crate::server::tools::public_ip(&inner.http),
    )
    .await
    .ok()?
    .ok()?;
    *PUBLIC_IP.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), ip));
    Some(ip)
}

// What the app shows ------------------------------------------------------------------

/// How another computer connects to one database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConnection {
    pub database: String,
    pub user: String,
    /// A URL for apps and plugins, without the password.
    pub url: String,
    /// The engine's own client, asking for the password.
    pub command: String,
}

/// A host's setting for other computers, and how it's going.
#[derive(Debug, Clone)]
pub struct ReachView {
    pub reach: Reach,
    /// Raptr is listening for it now.
    pub listening: bool,
    /// Why it isn't listening though it's open (its port is taken), or a warning.
    pub problem: Option<String>,
    /// The router's answer, with UPnP.
    pub router: Option<String>,
    /// Connections refused and passed on since it started listening.
    pub refused: u64,
    pub passed: u64,
    /// Where other computers connect: `192.168.1.20:33306`.
    pub addresses: Vec<String>,
    /// This computer's local network, to allow with one click: `192.168.1.0/24`.
    pub suggested: Option<String>,
    pub has_ca: bool,
    /// The CA certificate's file name when downloaded.
    pub ca_file: String,
    pub connections: Vec<RemoteConnection>,
    /// The host's recent refusals and changes, newest first.
    pub recent: Vec<activity::Entry>,
}

fn bracketed(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// How another computer reaches `database` (with `user`) at `address`:`port`.
pub fn remote_connection(
    engine: DbEngine,
    address: &str,
    port: u16,
    database: &str,
    user: &str,
    tls: bool,
    ca_file: &str,
) -> RemoteConnection {
    let at = bracketed(address);
    let (url, command) = match (engine, tls) {
        (DbEngine::Mariadb, true) => (
            format!(
                "jdbc:mariadb://{at}:{port}/{database}?sslMode=verify-full&serverSslCert={ca_file}"
            ),
            format!(
                "mariadb --host={address} --port={port} --user={user} --password \
                 --ssl-ca={ca_file} --ssl-verify-server-cert {database}"
            ),
        ),
        (DbEngine::Mariadb, false) => (
            format!("mysql://{user}@{at}:{port}/{database}"),
            format!("mariadb --host={address} --port={port} --user={user} --password {database}"),
        ),
        (DbEngine::Postgres, true) => (
            format!(
                "postgres://{user}@{at}:{port}/{database}?sslmode=verify-full&sslrootcert={ca_file}"
            ),
            format!(
                "psql \"host={address} port={port} user={user} dbname={database} \
                 sslmode=verify-full sslrootcert={ca_file}\""
            ),
        ),
        (DbEngine::Postgres, false) => (
            format!("postgres://{user}@{at}:{port}/{database}"),
            format!("psql \"host={address} port={port} user={user} dbname={database}\""),
        ),
        (DbEngine::Valkey, true) => (
            format!("rediss://{user}@{at}:{port}"),
            format!(
                "valkey-cli --tls --cacert {ca_file} -h {address} -p {port} --user {user} --askpass"
            ),
        ),
        (DbEngine::Valkey, false) => (
            format!("redis://{user}@{at}:{port}"),
            format!("valkey-cli -h {address} -p {port} --user {user} --askpass"),
        ),
    };
    RemoteConnection {
        database: database.to_string(),
        user: user.to_string(),
        url,
        command,
    }
}

async fn view(inner: &Inner, id: &str) -> Result<ReachView> {
    let h = host::host(inner, id)?;
    let (listening, mut problem, router, refused, passed) = {
        let slots = inner.dbs.reach.0.lock().unwrap_or_else(|e| e.into_inner());
        match slots.get(id) {
            Some(slot) => match &slot.running {
                Some(r) => (
                    true,
                    None,
                    r.shared
                        .router
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone(),
                    r.shared.refused(),
                    r.shared.passed(),
                ),
                None => (false, slot.error.clone(), None, 0, 0),
            },
            None => (false, None, None, 0, 0),
        }
    };
    if problem.is_none() && h.reach.is_open() && inner.dbs.live(id).state != HostState::Running {
        problem = Some(format!(
            "{} isn't running, so other computers can't connect until it starts.",
            h.name
        ));
    }
    if problem.is_none()
        && h.reach.is_open()
        && crate::integrations::network::firewall().await
            == Some(crate::integrations::network::Firewall::BlockAll)
    {
        problem = Some(
            "The Mac's firewall blocks every incoming connection, so other computers can't \
             connect. Change it in System Settings › Network › Firewall."
                .into(),
        );
    }
    let lan = crate::integrations::network::lan_ip();
    let public = if h.reach.mode == ReachMode::Internet {
        public_ip(inner).await
    } else {
        None
    };
    let port = if h.reach.port == 0 {
        first_port(h.engine)
    } else {
        h.reach.port
    };
    let mut addresses: Vec<String> = Vec::new();
    for a in h.reach.names.iter().cloned().chain(
        [public, lan]
            .into_iter()
            .flatten()
            .map(|ip| ip.to_canonical().to_string()),
    ) {
        let a = format!("{}:{port}", bracketed(&a));
        if !addresses.contains(&a) {
            addresses.push(a);
        }
    }
    let address = h
        .reach
        .names
        .first()
        .cloned()
        .or_else(|| public.or(lan).map(|ip| ip.to_canonical().to_string()))
        .unwrap_or_else(|| "this-computer".into());
    let ca_file = tls::ca_download_name(id);
    // Each database's own user, and its read-only user (if it has one): both connect
    // like any client, through the forwarder, with TLS when it's required.
    let state = inner.dbs.snapshot();
    let connections = state
        .databases
        .iter()
        .filter(|d| d.host == id)
        .flat_map(|d| {
            let reader = state.reader(&d.id).filter(|r| !r.removed);
            std::iter::once(&d.user)
                .chain(reader.map(|r| &r.user))
                .map(|user| {
                    remote_connection(
                        h.engine,
                        &address,
                        port,
                        &d.name,
                        user,
                        h.reach.require_tls,
                        &ca_file,
                    )
                })
        })
        .collect();
    Ok(ReachView {
        suggested: lan.and_then(allow::network_of).map(|n| n.to_string()),
        has_ca: tls::has_ca(&inner.paths, id),
        ca_file,
        connections,
        recent: activity::list(&inner.paths, &activity_id(id), 20),
        reach: h.reach,
        listening,
        problem,
        router,
        refused,
        passed,
        addresses,
    })
}

/// What a reach change said, for the activity: "Open to the local network on port
/// 33306 for 192.168.1.0/24".
fn describe(name: &str, r: &Reach) -> String {
    let who: Vec<&str> = r.allow.iter().map(|e| e.address.as_str()).collect();
    match r.mode {
        ReachMode::Off => format!("{name} closed to other computers"),
        ReachMode::Lan => format!(
            "{name} open to the local network on port {} for {}{}",
            r.port,
            who.join(", "),
            if r.require_tls { "" } else { ", without TLS" }
        ),
        ReachMode::Internet => format!(
            "{name} open to the internet on port {} for {}",
            r.port,
            who.join(", ")
        ),
    }
}

async fn set(inner: &Arc<Inner>, id: &str, change: ReachChange) -> Result<(ReachView, String)> {
    let lock = inner.dbs.host_lock(id);
    let _one = lock.lock().await;
    let h = host::host(inner, id)?;
    let taken: Vec<u16> = inner
        .dbs
        .snapshot()
        .hosts
        .iter()
        .filter(|o| o.id != id)
        .flat_map(|o| [Some(o.port), Some(o.reach.port), o.tls_port])
        .flatten()
        .filter(|p| *p != 0)
        .chain([h.port])
        .chain(h.tls_port)
        .collect();
    let reach = checked(&h.reach, change, h.engine, &taken, port_free)?;
    if reach.is_open() && reach.require_tls {
        tls::ensure_ca(&inner.paths, id)?;
    }
    inner.dbs.modify(&inner.paths, |s| {
        if let Some(o) = s.hosts.iter_mut().find(|o| o.id == id) {
            o.reach = reach.clone();
        }
        Ok(())
    })?;
    let mut said = match reach.mode {
        ReachMode::Off => "Closed to other computers.".to_string(),
        _ => "Saved.".to_string(),
    };
    if reach != h.reach {
        record(
            inner,
            id,
            describe(&h.name, &reach),
            String::new(),
            "db_reach",
        );
    }
    if reach.mode == ReachMode::Internet {
        // For its certificate: clients may connect by this network's internet address.
        public_ip(inner).await;
    }
    let running = inner.dbs.live(id).state == HostState::Running;
    if running && reach.is_open() && reach.require_tls {
        let refreshed = host::host(inner, id)?;
        match load_tls(inner, &refreshed).await {
            Ok(Some(message)) => said = format!("{said} {message}"),
            Ok(None) => {}
            Err(e) => said = format!("{said} TLS couldn't be turned on yet: {e}"),
        }
    } else if reach.is_open() && !running {
        said = format!(
            "{said} Other computers can connect once {} is running.",
            h.name
        );
    }
    sync(inner, id);
    inner.emit(Event::DatabasesChanged);
    let view = view(inner, id).await?;
    if let Some(problem) = &view.problem {
        said = format!("{said} {problem}");
    }
    Ok((view, said))
}

impl Core {
    /// Who besides this computer and its linked servers can reach the host, and how
    /// it's going (see [`ReachView`]).
    pub fn db_host_reach(&self, id: &str) -> impl Future<Output = Result<ReachView>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { view(&inner, &id).await })
    }

    /// Opens the host to other computers, changes who may connect, or closes it. The
    /// view after, and what happened in words.
    pub fn set_db_host_reach(
        &self,
        id: &str,
        change: ReachChange,
    ) -> impl Future<Output = Result<(ReachView, String)>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { set(&inner, &id, change).await })
    }

    /// Whether `change` would let in anything that can't connect now (an AI tool must
    /// ask first). Checked as it would be saved: an invalid change is the error.
    pub fn db_host_reach_widens(&self, id: &str, change: &ReachChange) -> Result<bool> {
        let h = host::host(&self.inner, id)?;
        let new = checked(&h.reach, change.clone(), h.engine, &[], |_| true)?;
        Ok(widens(&h.reach, &new))
    }

    /// The host's CA certificate (PEM), made the first time: what clients on other
    /// computers check its certificate against.
    pub fn db_host_ca(&self, id: &str) -> Result<String> {
        host::host(&self.inner, id)?;
        tls::ensure_ca(&self.inner.paths, id)
    }

    /// Whether the host is opened to other computers on purpose, and the port Raptr
    /// listens on for it (see [`opened_on_purpose`]).
    pub fn db_host_opened_on_purpose(&self, id: &str) -> Option<u16> {
        opened_on_purpose(&self.inner, id)
    }
}

#[cfg(test)]
mod tests;

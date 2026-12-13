use std::sync::atomic::AtomicUsize;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

fn entry(address: &str) -> AllowEntry {
    AllowEntry {
        address: address.into(),
        note: String::new(),
    }
}

fn change(mode: ReachMode, allow: &[&str]) -> ReachChange {
    ReachChange {
        mode,
        allow: Some(allow.iter().map(|a| entry(a)).collect()),
        ..ReachChange::default()
    }
}

fn open(mode: ReachMode, allow: &[&str]) -> Result<Reach> {
    checked(
        &Reach::default(),
        change(mode, allow),
        DbEngine::Mariadb,
        &[],
        |_| true,
    )
}

#[test]
fn off_by_default_and_saved_only_when_changed() {
    let r = Reach::default();
    assert_eq!(r.mode, ReachMode::Off);
    assert!(r.require_tls && !r.is_open() && r.is_default());
    // Hosts saved before this setting existed read as off.
    let h: Reach = serde_json::from_str("{}").unwrap();
    assert_eq!(h, Reach::default());
}

#[test]
fn opening_needs_a_list() {
    let e = open(ReachMode::Lan, &[]).unwrap_err().to_string();
    assert!(e.contains("Add who may connect first"), "{e}");
    let e = open(ReachMode::Internet, &[]).unwrap_err().to_string();
    assert!(e.contains("Add who may connect first"), "{e}");
    // Closing never does.
    assert!(open(ReachMode::Off, &[]).is_ok());
}

#[test]
fn the_local_network_takes_local_addresses_only() {
    let r = open(ReachMode::Lan, &["192.168.1.0/24", "fd00::/8"]).unwrap();
    assert_eq!(r.port, first_port(DbEngine::Mariadb));
    assert_eq!(r.port, 33306);
    assert!(r.require_tls);
    let e = open(ReachMode::Lan, &["203.0.113.7"])
        .unwrap_err()
        .to_string();
    assert!(e.contains("203.0.113.7 isn't on a local network"), "{e}");
    // Every local address is fine on the local network.
    assert!(open(ReachMode::Lan, &["0.0.0.0/0"]).is_err());
    assert!(open(ReachMode::Lan, &["192.168.0.0/16", "10.0.0.0/8"]).is_ok());
}

#[test]
fn everyone_on_the_internet_must_be_confirmed() {
    for all in [
        &["0.0.0.0/0"][..],
        &["::/0"],
        // As good as everyone: two halves, or a public /8.
        &["0.0.0.0/1", "128.0.0.0/1"],
        &["44.0.0.0/8"],
        &["2000::/3"],
    ] {
        let e = open(ReachMode::Internet, all).unwrap_err().to_string();
        assert!(e.contains("a large part of the internet"), "{e}");
        let mut c = change(ReachMode::Internet, all);
        c.everyone = true;
        assert!(checked(&Reach::default(), c, DbEngine::Postgres, &[], |_| true).is_ok());
    }
    assert!(open(ReachMode::Internet, &["203.0.113.7", "198.51.100.0/24"]).is_ok());
}

#[test]
fn tls_is_always_on_over_the_internet() {
    let mut c = change(ReachMode::Internet, &["203.0.113.7"]);
    c.require_tls = Some(false);
    let e = checked(&Reach::default(), c, DbEngine::Mariadb, &[], |_| true)
        .unwrap_err()
        .to_string();
    assert!(e.contains("must use TLS"), "{e}");
    // On the local network it may go, on purpose.
    let mut c = change(ReachMode::Lan, &["192.168.1.0/24"]);
    c.require_tls = Some(false);
    let lan = checked(&Reach::default(), c, DbEngine::Mariadb, &[], |_| true).unwrap();
    assert!(!lan.require_tls);
    // …and comes back for the internet.
    let net = checked(
        &lan,
        change(ReachMode::Internet, &["203.0.113.7"]),
        DbEngine::Mariadb,
        &[],
        |_| true,
    )
    .unwrap();
    assert!(net.require_tls);
}

#[test]
fn entries_are_normalized_and_mistakes_refused() {
    let r = checked(
        &Reach::default(),
        ReachChange {
            mode: ReachMode::Lan,
            allow: Some(vec![
                AllowEntry {
                    address: " 192.168.1.0/24 ".into(),
                    note: "  Home  ".into(),
                },
                entry("192.168.1.0/24"),
                entry("::ffff:10.0.0.9"),
            ]),
            ..ReachChange::default()
        },
        DbEngine::Mariadb,
        &[],
        |_| true,
    )
    .unwrap();
    assert_eq!(
        r.allow,
        vec![
            AllowEntry {
                address: "192.168.1.0/24".into(),
                note: "Home".into()
            },
            entry("10.0.0.9"),
        ]
    );
    let e = open(ReachMode::Lan, &["192.168.1.7/24"])
        .unwrap_err()
        .to_string();
    assert!(e.contains("Did you mean 192.168.1.0/24?"), "{e}");
    let many: Vec<String> = (0..65).map(|n| format!("10.0.0.{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(open(ReachMode::Lan, &many).is_err());
}

#[test]
fn ports_are_raptrs_own_and_free() {
    // The next free one in the range.
    let r = checked(
        &Reach::default(),
        change(ReachMode::Lan, &["10.0.0.1"]),
        DbEngine::Postgres,
        &[35432],
        |p| p != 35433,
    )
    .unwrap();
    assert_eq!(r.port, 35434);
    // Kept once chosen, even while Raptr holds it.
    let again = checked(
        &r,
        change(ReachMode::Lan, &["10.0.0.1"]),
        DbEngine::Postgres,
        &[],
        |_| false,
    )
    .unwrap();
    assert_eq!(again.port, 35434);
    let pick = |p: u16, free: bool| {
        let mut c = change(ReachMode::Lan, &["10.0.0.1"]);
        c.port = Some(p);
        checked(&r, c, DbEngine::Postgres, &[15432], move |_| free)
    };
    assert_eq!(pick(40000, true).unwrap().port, 40000);
    assert!(pick(80, true).is_err());
    assert!(
        pick(15432, true)
            .unwrap_err()
            .to_string()
            .contains("another database host's")
    );
    assert!(
        pick(40000, false)
            .unwrap_err()
            .to_string()
            .contains("in use")
    );
    assert_eq!(first_port(DbEngine::Valkey), 36379);
}

#[test]
fn names_go_in_the_certificate() {
    let mut c = change(ReachMode::Lan, &["10.0.0.1"]);
    c.names = Some(vec![
        "DB.Example.com.".into(),
        "db.example.com".into(),
        " ".into(),
    ]);
    let r = checked(&Reach::default(), c, DbEngine::Mariadb, &[], |_| true).unwrap();
    assert_eq!(r.names, ["db.example.com"]);
    let mut c = change(ReachMode::Lan, &["10.0.0.1"]);
    c.names = Some(vec!["not a name".into()]);
    assert!(checked(&Reach::default(), c, DbEngine::Mariadb, &[], |_| true).is_err());
}

#[test]
fn widening_is_told_apart_from_narrowing() {
    let lan = open(ReachMode::Lan, &["192.168.1.0/24"]).unwrap();
    let off = Reach::default();
    assert!(widens(&off, &lan));
    assert!(!widens(&lan, &off));
    assert!(!widens(
        &lan,
        &Reach {
            mode: ReachMode::Off,
            ..lan.clone()
        }
    ));
    // Inside what was allowed already: not wider.
    let one = open(ReachMode::Lan, &["192.168.1.20"]).unwrap();
    assert!(!widens(&lan, &one));
    assert!(widens(&one, &lan));
    let other = open(ReachMode::Lan, &["192.168.1.0/24", "10.0.0.0/8"]).unwrap();
    assert!(widens(&lan, &other));
    let no_tls = Reach {
        require_tls: false,
        ..lan.clone()
    };
    assert!(widens(&lan, &no_tls));
    assert!(!widens(&no_tls, &lan));
    let net = Reach {
        mode: ReachMode::Internet,
        ..lan.clone()
    };
    assert!(widens(&lan, &net));
    assert!(!widens(&net, &lan));
    let upnp = Reach {
        upnp: true,
        ..net.clone()
    };
    assert!(widens(&net, &upnp));
    // A turned-off host's list doesn't count as open.
    let was = Reach {
        mode: ReachMode::Off,
        ..lan.clone()
    };
    assert!(widens(&was, &lan));
}

#[test]
fn rules_admit_listed_and_local_addresses() {
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    let rules = Rules {
        allow: Allowlist::parse(["192.168.1.0/24", "2001:db8::/32"]).unwrap(),
        lan_only: true,
        require_tls: true,
        engine: DbEngine::Mariadb,
        target: 1,
        handshake: HANDSHAKE_LIMIT,
    };
    assert_eq!(rules.admit(ip("192.168.1.9")), Ok(()));
    assert_eq!(rules.admit(ip("::ffff:192.168.1.9")), Ok(()));
    assert_eq!(rules.admit(ip("192.168.2.9")), Err(Refusal::NotAllowed));
    // On the list but not local: the local network only takes local addresses.
    assert_eq!(rules.admit(ip("2001:db8::1")), Err(Refusal::NotLocal));
    let internet = Rules {
        lan_only: false,
        ..rules.clone()
    };
    assert_eq!(internet.admit(ip("2001:db8::1")), Ok(()));
    assert_eq!(internet.admit(ip("8.8.8.8")), Err(Refusal::NotAllowed));
}

#[test]
fn one_address_cant_connect_too_often() {
    let mut gate = Gate::default();
    let a: IpAddr = "10.0.0.1".parse().unwrap();
    let b: IpAddr = "10.0.0.2".parse().unwrap();
    let now = Instant::now();
    for _ in 0..PER_MINUTE {
        assert!(!gate.too_often(a, now));
    }
    assert!(gate.too_often(a, now));
    assert!(!gate.too_often(b, now));
    // A minute later it may again.
    assert!(!gate.too_often(a, now + Duration::from_secs(61)));
    // IPv6 counts per /64: picking another address in it doesn't help.
    let mut gate = Gate::default();
    for n in 0..PER_MINUTE {
        let ip: IpAddr = format!("2001:db8:1:2::{:x}", n + 1).parse().unwrap();
        assert!(!gate.too_often(ip, now));
    }
    assert!(gate.too_often("2001:db8:1:2:ffff::9".parse().unwrap(), now));
    assert!(!gate.too_often("2001:db8:1:3::1".parse().unwrap(), now));
}

#[test]
fn one_address_cant_hold_every_connection() {
    let mut gate = Gate::default();
    let a: IpAddr = "203.0.113.1".parse().unwrap();
    for _ in 0..MAX_PER_SOURCE {
        assert!(gate.opened(a));
    }
    assert!(!gate.opened(a));
    assert!(gate.opened("203.0.113.2".parse().unwrap()));
    gate.closed(a);
    assert!(gate.opened(a));
    // IPv6: per /64.
    for n in 0..MAX_PER_SOURCE {
        let ip: IpAddr = format!("2001:db8::{:x}", n + 1).parse().unwrap();
        assert!(gate.opened(ip));
    }
    assert!(!gate.opened("2001:db8::ffff:1".parse().unwrap()));
    assert_eq!(
        source_of("2001:db8::ffff:1".parse().unwrap()),
        "2001:db8::".parse::<IpAddr>().unwrap()
    );
    assert_eq!(
        source_of("::ffff:203.0.113.9".parse().unwrap()),
        "203.0.113.9".parse::<IpAddr>().unwrap()
    );
}

#[test]
fn refusals_are_written_down_without_spamming() {
    let mut gate = Gate::default();
    let a: IpAddr = "203.0.113.1".parse().unwrap();
    let now = Instant::now();
    assert_eq!(gate.refused(a, now), Some(1));
    for _ in 0..50 {
        assert_eq!(gate.refused(a, now + Duration::from_secs(1)), None);
    }
    // Ten minutes on: one line, with how many tries there were.
    assert_eq!(gate.refused(a, now + LOG_EVERY), Some(51));
    assert_eq!(gate.refused(a, now + LOG_EVERY), None);
    // At most so many lines an hour, however many addresses (two so far).
    let mut lines = 2;
    for n in 0..100u8 {
        if gate
            .refused(IpAddr::from([198, 51, 100, n]), now + LOG_EVERY)
            .is_some()
        {
            lines += 1;
        }
    }
    assert_eq!(lines, LOG_PER_HOUR);
}

#[test]
fn errors_speak_the_protocols() {
    let e = pg_error("no");
    assert_eq!(e[0], b'E');
    let len = u32::from_be_bytes([e[1], e[2], e[3], e[4]]) as usize;
    assert_eq!(len + 1, e.len());
    assert!(e.windows(6).any(|w| w == b"C28000"));
    assert_eq!(*e.last().unwrap(), 0);
    let m = mysql_error(2, "no");
    let len = u32::from_le_bytes([m[0], m[1], m[2], 0]) as usize;
    assert_eq!(len + 4, m.len());
    assert_eq!((m[3], m[4]), (2, 0xff));
    assert_eq!(u16::from_le_bytes([m[5], m[6]]), 1045);
}

#[test]
fn remote_connections_verify_the_certificate() {
    let c = remote_connection(
        DbEngine::Postgres,
        "192.168.1.20",
        35432,
        "smp_lp",
        "smp_lp",
        true,
        "raptr-postgres-ca.pem",
    );
    assert_eq!(
        c.url,
        "postgres://smp_lp@192.168.1.20:35432/smp_lp?sslmode=verify-full&sslrootcert=raptr-postgres-ca.pem"
    );
    assert!(c.command.contains("sslmode=verify-full"));
    let c = remote_connection(
        DbEngine::Mariadb,
        "fd00::2",
        33306,
        "a",
        "a",
        true,
        "ca.pem",
    );
    assert!(
        c.url
            .starts_with("jdbc:mariadb://[fd00::2]:33306/a?sslMode=verify-full")
    );
    assert!(
        c.command
            .contains("--ssl-ca=ca.pem --ssl-verify-server-cert")
    );
    let c = remote_connection(DbEngine::Valkey, "h", 36379, "c", "c", true, "ca.pem");
    assert!(c.url.starts_with("rediss://"));
    assert!(c.command.contains("--tls --cacert ca.pem"));
    let c = remote_connection(DbEngine::Mariadb, "h", 1, "a", "a", false, "ca.pem");
    assert!(!c.command.contains("ssl"));
    // Never a password.
    for engine in [DbEngine::Mariadb, DbEngine::Postgres, DbEngine::Valkey] {
        let c = remote_connection(engine, "h", 1, "d", "u", true, "ca.pem");
        assert!(!c.url.contains("u:") && !c.command.contains("password="));
    }
}

// The forwarder, against a stand-in database on 127.0.0.1 ----------------------------

/// A stand-in database: sends `greeting` first (MariaDB's server speaks first), then
/// echoes everything back. Its port.
async fn echo(greeting: &'static [u8]) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                if s.write_all(greeting).await.is_err() {
                    return;
                }
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

/// A stand-in PostgreSQL: answers an SSLRequest with `answer`, then echoes.
async fn pg_stub(answer: u8) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut request = [0u8; 8];
                if s.read_exact(&mut request).await.is_err() || request != PG_SSL_REQUEST {
                    return;
                }
                if s.write_all(&[answer]).await.is_err() {
                    return;
                }
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

struct Forwarder {
    port: u16,
    shared: Arc<Shared>,
    logged: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Forwarder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn forwarder(allow: &[&str], engine: DbEngine, require_tls: bool, target: u16) -> Forwarder {
    forwarder_with(allow, engine, require_tls, target, HANDSHAKE_LIMIT).await
}

async fn forwarder_with(
    allow: &[&str],
    engine: DbEngine,
    require_tls: bool,
    target: u16,
    handshake: Duration,
) -> Forwarder {
    let listener = bind(0).unwrap();
    let port = listener.local_addr().unwrap().port();
    let logged = Arc::new(AtomicUsize::new(0));
    let counter = logged.clone();
    let shared = Arc::new(Shared::new(
        Rules {
            allow: Allowlist::parse(allow.iter().copied()).unwrap(),
            lan_only: true,
            require_tls,
            engine,
            target,
            handshake,
        },
        Box::new(move |text, _| {
            assert!(text.starts_with("Refused a connection from "), "{text}");
            counter.fetch_add(1, Ordering::Relaxed);
        }),
    ));
    let task = tokio::spawn(serve(listener, shared.clone()));
    Forwarder {
        port,
        shared,
        logged,
        task,
    }
}

/// Reads until `n` bytes or the end; what came.
async fn read_some(s: &mut TcpStream, n: usize) -> Vec<u8> {
    let mut out = vec![0u8; n];
    let mut got = 0;
    while got < n {
        match tokio::time::timeout(Duration::from_secs(5), s.read(&mut out[got..])).await {
            Ok(Ok(0)) | Ok(Err(_)) => break,
            Ok(Ok(k)) => got += k,
            Err(_) => panic!("nothing came"),
        }
    }
    out.truncate(got);
    out
}

async fn connect(port: u16) -> TcpStream {
    TcpStream::connect(("127.0.0.1", port)).await.unwrap()
}

#[tokio::test]
async fn listed_addresses_pass_and_others_are_refused() {
    let target = echo(b"").await;
    let open = forwarder(&["127.0.0.1"], DbEngine::Valkey, false, target).await;
    let mut c = connect(open.port).await;
    c.write_all(b"PING\r\n").await.unwrap();
    assert_eq!(read_some(&mut c, 6).await, b"PING\r\n");
    assert_eq!(open.shared.passed(), 1);
    assert_eq!(open.shared.refused(), 0);

    // Simulates another computer: this one's address isn't on the list.
    let closed = forwarder(
        &["192.0.2.1", "10.0.0.0/8"],
        DbEngine::Valkey,
        false,
        target,
    )
    .await;
    for _ in 0..3 {
        let mut c = connect(closed.port).await;
        let _ = c.write_all(b"PING\r\n").await;
        assert!(read_some(&mut c, 6).await.is_empty());
    }
    assert_eq!(closed.shared.refused(), 3);
    assert_eq!(closed.shared.passed(), 0);
    // Written down once, not three times.
    assert_eq!(closed.logged.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn ipv6_clients_are_checked_too() {
    let target = echo(b"").await;
    let f = forwarder(&["::1"], DbEngine::Valkey, false, target).await;
    let Ok(mut c) = TcpStream::connect(("::1", f.port)).await else {
        // No IPv6 here.
        return;
    };
    c.write_all(b"x").await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"x");
    // 127.0.0.1 isn't ::1.
    let mut c = connect(f.port).await;
    let _ = c.write_all(b"x").await;
    assert!(read_some(&mut c, 1).await.is_empty());
    assert_eq!(f.shared.refused(), 1);
}

#[tokio::test]
async fn postgres_clients_must_start_tls() {
    let target = pg_stub(b'S').await;
    let f = forwarder(&["127.0.0.1"], DbEngine::Postgres, true, target).await;

    // A plain StartupMessage (sslmode=disable): told why, and closed.
    let mut c = connect(f.port).await;
    let mut startup = vec![0, 0, 0, 23, 0, 3, 0, 0];
    startup.extend_from_slice(b"user\0alex\0\0\0\0");
    c.write_all(&startup).await.unwrap();
    let said = read_some(&mut c, 400).await;
    assert_eq!(said.first(), Some(&b'E'));
    assert!(String::from_utf8_lossy(&said).contains("must use TLS"));
    assert_eq!(f.shared.refused(), 1);

    // SSLRequest: passed to the database, and its "yes" (S) back; then both ways.
    let mut c = connect(f.port).await;
    c.write_all(&PG_SSL_REQUEST).await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"S");
    c.write_all(b"hello").await.unwrap();
    assert_eq!(read_some(&mut c, 5).await, b"hello");

    // GSSAPI first: answered "no" here, then TLS.
    let mut c = connect(f.port).await;
    c.write_all(&PG_GSS_REQUEST).await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"N");
    c.write_all(&PG_SSL_REQUEST).await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"S");

    assert_eq!(f.shared.refused(), 1);

    // Direct TLS (PostgreSQL 17's sslnegotiation=direct): the database's handshake.
    let direct = forwarder(&["127.0.0.1"], DbEngine::Postgres, true, echo(b"").await).await;
    let mut c = connect(direct.port).await;
    c.write_all(&[0x16, 3, 1, 0, 5]).await.unwrap();
    assert_eq!(read_some(&mut c, 5).await, [0x16, 3, 1, 0, 5]);

    // A database without TLS answers "no" (N): the client isn't told to go on in plain
    // (sslmode=prefer would), it's refused.
    let plain_db = pg_stub(b'N').await;
    let f = forwarder(&["127.0.0.1"], DbEngine::Postgres, true, plain_db).await;
    let mut c = connect(f.port).await;
    c.write_all(&PG_SSL_REQUEST).await.unwrap();
    let said = read_some(&mut c, 400).await;
    assert_eq!(said.first(), Some(&b'E'), "{said:?}");
    assert!(String::from_utf8_lossy(&said).contains("hasn't got TLS on"));
    assert_eq!(f.shared.refused(), 1);

    // Without TLS required, anything passes.
    let target = echo(b"").await;
    let plain = forwarder(&["127.0.0.1"], DbEngine::Postgres, false, target).await;
    let mut c = connect(plain.port).await;
    c.write_all(&startup).await.unwrap();
    assert_eq!(read_some(&mut c, startup.len()).await, startup);
}

/// A MariaDB greeting packet (sequence 0), shortened.
const GREETING: &[u8] = &[5, 0, 0, 0, 10, b'1', b'1', b'.', 0];

fn mysql_answer(len: usize, caps: u32) -> Vec<u8> {
    let l = u32::try_from(len).unwrap().to_le_bytes();
    let mut p = vec![l[0], l[1], l[2], 1];
    p.extend_from_slice(&caps.to_le_bytes());
    p.resize(4 + len, 0);
    p
}

#[tokio::test]
async fn mariadb_clients_must_start_tls() {
    let target = echo(GREETING).await;
    let f = forwarder(&["127.0.0.1"], DbEngine::Mariadb, true, target).await;

    // The client's TLS request goes through, after the server's greeting.
    let mut c = connect(f.port).await;
    assert_eq!(read_some(&mut c, GREETING.len()).await, GREETING);
    let request = mysql_answer(32, 0x0008_aa05 | MYSQL_CLIENT_SSL);
    c.write_all(&request).await.unwrap();
    assert_eq!(read_some(&mut c, request.len()).await, request);

    // Signing in without it (--skip-ssl): an error packet, and closed.
    let mut c = connect(f.port).await;
    assert_eq!(read_some(&mut c, GREETING.len()).await, GREETING);
    c.write_all(&mysql_answer(80, 0x0008_aa05)).await.unwrap();
    let said = read_some(&mut c, 400).await;
    assert_eq!((said[3], said[4]), (2, 0xff));
    assert!(String::from_utf8_lossy(&said).contains("must use TLS"));
    // A TLS flag on a full sign-in packet (the password would be in plain) is refused.
    let mut c = connect(f.port).await;
    read_some(&mut c, GREETING.len()).await;
    c.write_all(&mysql_answer(80, MYSQL_CLIENT_SSL))
        .await
        .unwrap();
    assert_eq!(read_some(&mut c, 5).await[4], 0xff);
    assert_eq!(f.shared.refused(), 2);
}

#[tokio::test]
async fn a_client_that_never_speaks_is_let_go() {
    // Not for 10 seconds in a test: the limit itself is what's checked.
    assert_eq!(HANDSHAKE_LIMIT, Duration::from_secs(10));
    let target = echo(b"").await;
    let f = forwarder(&["127.0.0.1"], DbEngine::Postgres, true, target).await;
    let c = connect(f.port).await;
    drop(c);
    tokio::time::sleep(Duration::from_millis(100)).await;
    // It hung up before saying anything: not a refusal worth writing down.
    assert_eq!(f.shared.refused(), 0);
}

#[tokio::test]
async fn silent_clients_are_let_go_on_every_path() {
    let limit = Duration::from_millis(300);
    for (engine, tls, greeting) in [
        (DbEngine::Postgres, false, &b""[..]),
        (DbEngine::Valkey, false, b""),
        (DbEngine::Valkey, true, b""),
        (DbEngine::Mariadb, false, GREETING),
        (DbEngine::Mariadb, true, GREETING),
        (DbEngine::Postgres, true, b""),
    ] {
        let target = echo(greeting).await;
        let f = forwarder_with(&["127.0.0.1"], engine, tls, target, limit).await;
        let mut c = connect(f.port).await;
        // MariaDB's greeting comes; then nothing from the client, and it's closed.
        let got = tokio::time::timeout(Duration::from_secs(3), async {
            let mut all = Vec::new();
            let mut buf = [0u8; 64];
            loop {
                match c.read(&mut buf).await {
                    Ok(0) | Err(_) => return all,
                    Ok(n) => all.extend_from_slice(&buf[..n]),
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{engine:?} (TLS {tls}) kept a silent client"));
        assert_eq!(got, greeting, "{engine:?}");
    }
}

#[tokio::test]
async fn one_address_can_hold_only_so_many_connections() {
    let target = echo(b"").await;
    let f = forwarder(&["127.0.0.1"], DbEngine::Valkey, false, target).await;
    let mut held = Vec::new();
    for _ in 0..MAX_PER_SOURCE {
        let mut c = connect(f.port).await;
        c.write_all(b"x").await.unwrap();
        assert_eq!(read_some(&mut c, 1).await, b"x");
        held.push(c);
    }
    let mut c = connect(f.port).await;
    let _ = c.write_all(b"x").await;
    assert!(read_some(&mut c, 1).await.is_empty());
    assert_eq!(f.shared.refused(), 1);
    // One closed: room for another.
    drop(held.pop());
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut c = connect(f.port).await;
    c.write_all(b"y").await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"y");
}

#[tokio::test]
async fn taking_an_address_off_the_list_closes_its_connections() {
    let target = echo(b"").await;
    let f = forwarder(
        &["127.0.0.1", "192.168.1.0/24"],
        DbEngine::Valkey,
        false,
        target,
    )
    .await;
    let mut c = connect(f.port).await;
    c.write_all(b"x").await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"x");
    // Another change that still lets it in leaves it open.
    let rules = |allow: &[&str]| Rules {
        allow: Allowlist::parse(allow.iter().copied()).unwrap(),
        lan_only: true,
        require_tls: false,
        engine: DbEngine::Valkey,
        target,
        handshake: HANDSHAKE_LIMIT,
    };
    f.shared.set_rules(rules(&["127.0.0.1"]));
    tokio::time::sleep(Duration::from_millis(100)).await;
    c.write_all(b"y").await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"y");
    // Off the list: closed.
    f.shared.set_rules(rules(&["192.168.1.0/24"]));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = c.write_all(b"z").await;
    assert!(read_some(&mut c, 1).await.is_empty());
}

#[tokio::test]
async fn closing_stops_listening_and_cuts_connections() {
    let target = echo(b"").await;
    let f = forwarder(&["127.0.0.1"], DbEngine::Valkey, false, target).await;
    let port = f.port;
    let mut c = connect(port).await;
    c.write_all(b"x").await.unwrap();
    assert_eq!(read_some(&mut c, 1).await, b"x");
    drop(f);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(read_some(&mut c, 1).await.is_empty());
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    // The port is free again.
    assert!(bind(port).is_ok());
}

#[test]
fn a_taken_port_is_reported_clearly() {
    let held = bind(0).unwrap();
    let port = held.local_addr().unwrap().port();
    let e = bind(port).unwrap_err().to_string();
    assert!(
        e.contains(&format!("Port {port} is in use by another program")),
        "{e}"
    );
    assert!(!port_free(port));
}

#[test]
fn no_forwarder_requires_tls_the_database_hasnt_got() {
    let mut h = DbHost {
        engine: DbEngine::Postgres,
        port: 15432,
        ..DbHost::test()
    };
    h.reach = open(ReachMode::Lan, &["192.168.1.0/24"]).unwrap();
    let e = rules_of(&h, false).unwrap_err();
    assert!(e.contains("hasn't got TLS on yet"), "{e}");
    assert_eq!(rules_of(&h, true).unwrap().target, 15432);
    // Without TLS required, it needn't have it.
    h.reach.require_tls = false;
    assert!(rules_of(&h, false).is_ok());
    // Valkey's goes to its TLS port.
    h.engine = DbEngine::Valkey;
    h.reach.require_tls = true;
    h.tls_port = Some(7380);
    assert!(rules_of(&h, false).is_err());
    assert_eq!(rules_of(&h, true).unwrap().target, 7380);
}

#[test]
fn mongodb_lets_in_only_a_tls_client_hello() {
    // A ClientHello as clients send it: record 0x16 0x03 0x01, its length, handshake
    // type 1, its length, version 0x03 0x03, then its random.
    let hello = [
        0x16, 0x03, 0x01, 0x02, 0x00, 0x01, 0x00, 0x01, 0xfc, 0x03, 0x03, 0x5a,
    ];
    assert!(mongo_tls_hello(&hello));
    // A plaintext message 278 bytes long (0x116): its length starts with 0x16.
    let mut plain = [0u8; 12];
    plain[..4].copy_from_slice(&278i32.to_le_bytes());
    plain[4..8].copy_from_slice(&7i32.to_le_bytes());
    assert_eq!(plain[0], 0x16);
    assert!(!mongo_tls_hello(&plain));
    // Even one shaped like a record header: mongod's responseTo of 0 or -1 is plaintext.
    for response_to in [0i32, -1] {
        let mut sly = hello;
        sly[8..12].copy_from_slice(&response_to.to_le_bytes());
        assert!(!mongo_tls_hello(&sly), "{response_to}");
    }
    let mut not_hello = hello;
    not_hello[5] = 0x02;
    assert!(!mongo_tls_hello(&not_hello));
    let mut not_tls = hello;
    not_tls[1] = 0x01;
    assert!(!mongo_tls_hello(&not_tls));
}

#[test]
fn no_two_engines_share_ports() {
    // Each range as Raptr searches it: on this computer up to 1000 ports (stopping
    // before the next engine's), Valkey's TLS ports and other computers' 100.
    let local = host::port_range;
    let remote = |first: u16| first..first + 100;
    let mongo = engines::spec(DbEngine::Mongodb).first_port;
    let mut others = vec![remote(first_tls_port())];
    for e in [
        DbEngine::Mariadb,
        DbEngine::Mysql,
        DbEngine::Postgres,
        DbEngine::Valkey,
    ] {
        others.push(local(engines::spec(e).first_port));
        others.push(remote(first_port(e)));
    }
    let overlaps =
        |a: &std::ops::Range<u16>, b: &std::ops::Range<u16>| a.start < b.end && b.start < a.end;
    others.push(local(mongo));
    others.push(remote(first_port(DbEngine::Mongodb)));
    for (i, a) in others.iter().enumerate() {
        for b in &others[i + 1..] {
            assert!(!overlaps(a, b), "{a:?} overlaps {b:?}");
        }
    }
    assert_eq!((mongo, first_port(DbEngine::Mongodb)), (19017, 39017));
}

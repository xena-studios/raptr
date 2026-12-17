//! Database hosts opened to other computers, in a real container engine (decision 0010,
//! stage 3). Runs only with `RAPTR_DOCKER_TESTS=1`. Everything it makes is labelled
//! with its own data folder's scope and removed at the end, even on failure.
//!
//! The "other computer" is a client in the host's own container connecting to
//! `host.docker.internal`, which reaches Raptr's forwarder on this computer. Never the
//! internet, and nothing on the router.

mod common;

use std::io::Write as _;
use std::net::TcpStream;
use std::process::{Command, Output, Stdio};

use raptr_core::Core;
use raptr_core::databases::reach::{AllowEntry, ReachChange, ReachMode};
use raptr_core::databases::{DbEngine, HostState, api::HostAction, host};
use raptr_core::storage::paths::Paths;

/// Removes this data folder's containers, volumes and networks when dropped.
struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let label = format!("label=raptr.data={}", self.0);
        let ids = |args: &[&str]| -> Vec<String> {
            let out = docker(args);
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_string)
                .filter(|l| !l.is_empty())
                .collect()
        };
        for c in ids(&["ps", "-aq", "--filter", &label]) {
            docker(&["rm", "-f", &c]);
        }
        for v in ids(&["volume", "ls", "-q", "--filter", &label]) {
            docker(&["volume", "rm", "-f", &v]);
        }
        for n in ids(&["network", "ls", "-q", "--filter", &label]) {
            docker(&["network", "rm", &n]);
        }
    }
}

fn docker(args: &[&str]) -> Output {
    Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn wanted() -> bool {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() == Ok("1") {
        return true;
    }
    panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
}

/// What a client on "another computer" connects to.
const OTHER: &str = "host.docker.internal";
const CA: &str = "/tmp/raptr-ca.pem";

/// Every local address a container engine may show a container's connection to this
/// computer as (OrbStack: 127.0.0.1; Docker Desktop: its private network).
const LOCAL: [&str; 6] = [
    "127.0.0.1",
    "::1",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "fd00::/8",
];

fn allow(list: &[&str]) -> Option<Vec<AllowEntry>> {
    Some(
        list.iter()
            .map(|a| AllowEntry {
                address: a.to_string(),
                note: "test".into(),
            })
            .collect(),
    )
}

/// Opens `host` to the local network for `list`, with `host.docker.internal` in its
/// certificate. What happened.
fn open(core: &Core, host: &str, list: &[&str]) -> String {
    let change = ReachChange {
        mode: ReachMode::Lan,
        allow: allow(list),
        names: Some(vec![OTHER.into()]),
        ..ReachChange::default()
    };
    core.block_on(core.set_db_host_reach(host, change))
        .unwrap()
        .1
}

/// Puts the host's CA certificate in its container, for the client there, and lets
/// that client find this computer by name.
fn put_ca(core: &Core, host: &str, container: &str) {
    common::name_this_computer(container);
    let pem = core.db_host_ca(host).unwrap();
    let mut child = Command::new("docker")
        .args(["exec", "-i", container, "sh", "-c", &format!("cat > {CA}")])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(pem.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

/// The container is published on 127.0.0.1 only, whatever its reach: Raptr's forwarder
/// is what listens for other computers.
fn only_on_loopback(container: &str) {
    let published = text(&docker(&["port", container]));
    assert!(!published.contains("0.0.0.0"), "{published}");
    assert!(!published.contains("[::]"), "{published}");
    assert!(published.contains("127.0.0.1"), "{published}");
}

fn reach_port(core: &Core, host: &str) -> u16 {
    let view = core.block_on(core.db_host_reach(host)).unwrap();
    assert!(view.listening, "{:?}", view.problem);
    view.reach.port
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mariadb_from_other_computers() {
    if wanted() {
        mysql_like_from_other_computers(DbEngine::Mariadb);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mysql_from_other_computers() {
    if wanted() {
        mysql_like_from_other_computers(DbEngine::Mysql);
    }
}

/// A MariaDB or MySQL host opened to other computers: TLS required and checked against
/// its CA, the allowlist, restarts, stopping and closing.
#[allow(clippy::too_many_lines)]
fn mysql_like_from_other_computers(engine: DbEngine) {
    let id = engine.id();
    let program = raptr_core::databases::engines::client(engine);
    // Each client's own words for TLS checked against the CA, and for no TLS.
    let ca = format!("--ssl-ca={CA}");
    let (with_tls, without_tls): (Vec<&str>, &str) = match engine {
        DbEngine::Mysql => (
            vec![&ca, "--ssl-mode=VERIFY_IDENTITY"],
            "--ssl-mode=DISABLED",
        ),
        _ => (vec![&ca, "--ssl-verify-server-cert"], "--skip-ssl"),
    };
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(engine), None, "lp", Some(server.clone())))
        .unwrap();
    let c = core.database_connection(&db.id, Some(&server)).unwrap();
    let name = host::docker_name(&paths, id);
    // Off by default: nothing listens, nothing opened on purpose.
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert_eq!(view.reach.mode, ReachMode::Off);
    assert!(!view.listening);
    assert_eq!(core.db_host_opened_on_purpose(id), None);

    // Opening a host that started without TLS restarts it with TLS.
    let said = open(&core, id, &LOCAL);
    assert!(said.contains("restarted to turn TLS on"), "{said}");
    let port = reach_port(&core, id);
    assert!(port >= raptr_core::databases::reach::first_port(engine));
    assert_eq!(core.db_host_opened_on_purpose(id), Some(port));
    only_on_loopback(&name);
    put_ca(&core, id, &name);

    let client = |extra: &[&str]| {
        let mut args = vec![
            "exec".to_string(),
            "-e".into(),
            format!("MYSQL_PWD={}", c.password),
            name.clone(),
            program.into(),
            format!("--host={OTHER}"),
            format!("--port={port}"),
            format!("--user={}", c.user),
            "-N".into(),
        ];
        args.extend(extra.iter().map(|a| a.to_string()));
        args.extend([
            "-e".into(),
            "SHOW STATUS LIKE 'Ssl_cipher'".into(),
            c.database.clone(),
        ]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        docker(&args)
    };
    // With TLS, its certificate checked against the host's CA: in.
    let out = client(&with_tls);
    assert!(out.status.success(), "{}", text(&out));
    let cipher = text(&out);
    assert!(cipher.contains("TLS") || cipher.contains("AES"), "{cipher}");
    // Without TLS: refused, and told why.
    let out = client(&[without_tls]);
    assert!(!out.status.success());
    assert!(text(&out).contains("must use TLS"), "{}", text(&out));

    // Linked servers keep connecting without TLS: in the container's network…
    let out = docker(&[
        "exec",
        "-e",
        &format!("MYSQL_PWD={}", c.password),
        &name,
        program,
        "-h127.0.0.1",
        "-P3306",
        without_tls,
        &format!("-u{}", c.user),
        "-N",
        &c.database,
        "-e",
        "SELECT 1",
    ]);
    assert!(out.status.success(), "{}", text(&out));
    // …and on this computer, through its port on 127.0.0.1.
    assert!(TcpStream::connect(("127.0.0.1", c.port)).is_ok());

    // Not on the list (another computer's address only): refused, and written down.
    open(&core, id, &["10.255.255.254"]);
    assert_eq!(reach_port(&core, id), port);
    let out = client(&with_tls);
    assert!(!out.status.success(), "{}", text(&out));
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert!(view.refused >= 1);
    assert!(
        view.recent
            .iter()
            .any(|e| e.text.starts_with("Refused a connection from")),
        "{:?}",
        view.recent
    );

    // A restart: the forwarder comes back with it, TLS still on.
    let said = open(&core, id, &LOCAL);
    assert!(!said.contains("restarted"), "{said}");
    core.block_on(core.db_host_power(id, HostAction::Restart))
        .unwrap();
    assert_eq!(reach_port(&core, id), port);
    put_ca(&core, id, &name);
    let out = client(&with_tls);
    assert!(out.status.success(), "{}", text(&out));

    // Stopped: nothing listens. Closed: nothing listens when it runs again.
    core.block_on(core.db_host_power(id, HostAction::Stop))
        .unwrap();
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert!(!view.listening);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    let closed = ReachChange {
        mode: ReachMode::Off,
        ..ReachChange::default()
    };
    core.block_on(core.set_db_host_reach(id, closed)).unwrap();
    core.block_on(core.db_host_power(id, HostAction::Start))
        .unwrap();
    assert_eq!(core.db_hosts()[0].state, HostState::Running);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    assert_eq!(core.db_host_opened_on_purpose(id), None);
    // Its list is kept for next time.
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert_eq!(view.reach.allow.len(), LOCAL.len());

    // Deleting the host forgets its CA.
    core.block_on(core.delete_db_host(id)).unwrap();
    assert!(!raptr_core::databases::tls::has_ca(&paths, id));
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn postgres_from_other_computers() {
    if !wanted() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Postgres),
            None,
            "plan",
            Some(server.clone()),
        ))
        .unwrap();
    let c = core.database_connection(&db.id, Some(&server)).unwrap();
    let name = host::docker_name(&paths, "postgres");

    // Its server running on it: TLS needs a restart, which never happens under it. The
    // setting is kept, and nothing listens until it has TLS.
    let mut console = Vec::new();
    core.start(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Running, &mut console);
    let said = open(&core, "postgres", &LOCAL);
    assert!(said.contains("needs a restart to turn TLS on"), "{said}");
    assert!(!said.contains("restarted"), "{said}");
    let view = core.block_on(core.db_host_reach("postgres")).unwrap();
    assert!(!view.listening);
    assert!(
        view.problem
            .as_deref()
            .is_some_and(|p| p.contains("hasn't got TLS on yet")),
        "{:?}",
        view.problem
    );
    assert_eq!(view.reach.mode, ReachMode::Lan);
    core.stop(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Offline, &mut console);

    let said = open(&core, "postgres", &LOCAL);
    assert!(said.contains("restarted to turn TLS on"), "{said}");
    let port = reach_port(&core, "postgres");
    assert!(port >= 35432);
    only_on_loopback(&name);
    put_ca(&core, "postgres", &name);
    // Its key is the engine's user's only: the browser's clients (nobody) can't read it.
    for (tool, path) in [
        ("ls", "/etc/raptr-tls"),
        ("cat", "/etc/raptr-tls/server.key"),
        ("ls", "/etc/raptr"),
        ("cat", "/etc/raptr/pgpass"),
    ] {
        let out = docker(&["exec", "-u", "65534:65534", &name, tool, path]);
        assert!(!out.status.success(), "{path}: {}", text(&out));
        assert!(!text(&out).contains("PRIVATE KEY"));
    }

    let psql = |host: &str, port: u16, mode: &str| {
        docker(&[
            "exec",
            "-e",
            &format!("PGPASSWORD={}", c.password),
            &name,
            "psql",
            &format!(
                "host={host} port={port} user={} dbname={} sslmode={mode} sslrootcert={CA}",
                c.user, c.database
            ),
            "-X",
            "-A",
            "-t",
            "-c",
            "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
        ])
    };
    // With TLS, its certificate checked against the host's CA and its name.
    let out = psql(OTHER, port, "verify-full");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "t");
    // Without TLS: refused, and told why.
    let out = psql(OTHER, port, "disable");
    assert!(!out.status.success());
    assert!(text(&out).contains("must use TLS"), "{}", text(&out));
    // Linked servers keep connecting without TLS.
    let out = psql("127.0.0.1", 5432, "disable");
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "f");
    assert!(TcpStream::connect(("127.0.0.1", c.port)).is_ok());

    // Not on the list: refused.
    open(&core, "postgres", &["10.255.255.254"]);
    let out = psql(OTHER, port, "verify-full");
    assert!(!out.status.success(), "{}", text(&out));
    let view = core.block_on(core.db_host_reach("postgres")).unwrap();
    assert!(view.refused >= 1);
    // The connection string another computer uses verifies the certificate.
    assert!(
        view.connections[0]
            .url
            .contains("sslmode=verify-full&sslrootcert=raptr-postgres-ca.pem"),
        "{:?}",
        view.connections
    );

    // A new certificate is read without a restart once TLS is on.
    let said = open(&core, "postgres", &LOCAL);
    assert!(!said.contains("restarted"), "{said}");
    let out = psql(OTHER, port, "verify-full");
    assert!(out.status.success(), "{}", text(&out));
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn valkey_from_other_computers() {
    if !wanted() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Valkey),
            None,
            "cache",
            Some(server.clone()),
        ))
        .unwrap();
    let id = "valkey-fake-cache";
    let c = core.database_connection(&db.id, Some(&server)).unwrap();
    let name = host::docker_name(&paths, id);
    let said = open(&core, id, &LOCAL);
    assert!(said.contains("restarted to turn TLS on"), "{said}");
    let port = reach_port(&core, id);
    assert!(port >= 36379);
    // Its TLS port is on 127.0.0.1 too.
    only_on_loopback(&name);
    let tls_port = core.db_hosts()[0].host.tls_port.unwrap();
    assert!(text(&docker(&["port", &name])).contains(&format!("127.0.0.1:{tls_port}")));
    put_ca(&core, id, &name);

    let cli = |host: &str, port: u16, tls: bool| {
        let port = port.to_string();
        let mut args = vec![
            "exec",
            "-e",
            "REDISCLI_AUTH",
            &name,
            "valkey-cli",
            "--no-auth-warning",
            "-h",
            host,
            "-p",
            &port,
            "--user",
            &c.user,
        ];
        if tls {
            args.extend(["--tls", "--cacert", CA]);
        }
        args.push("PING");
        Command::new("docker")
            .env("REDISCLI_AUTH", &c.password)
            .args(&args)
            .output()
            .expect("docker runs")
    };
    let out = cli(OTHER, port, true);
    assert_eq!(text(&out).trim(), "PONG", "{}", text(&out));
    // Without TLS the TLS-only port answers nothing useful.
    let out = cli(OTHER, port, false);
    assert!(!text(&out).contains("PONG"), "{}", text(&out));
    // The linked server's way in is unchanged.
    let out = cli("127.0.0.1", 6379, false);
    assert_eq!(text(&out).trim(), "PONG", "{}", text(&out));

    // Not on the list: refused.
    open(&core, id, &["10.255.255.254"]);
    let out = cli(OTHER, port, true);
    assert!(!text(&out).contains("PONG"), "{}", text(&out));
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert!(view.refused >= 1);
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mongodb_from_other_computers() {
    if !wanted() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(DbEngine::Mongodb), None, "docs", None))
        .unwrap();
    let id = "mongodb";
    let c = core.database_connection(&db.id, None).unwrap();
    let name = host::docker_name(&paths, id);
    let said = open(&core, id, &LOCAL);
    assert!(said.contains("restarted to turn TLS on"), "{said}");
    let port = reach_port(&core, id);
    assert!(port >= 39017);
    only_on_loopback(&name);
    put_ca(&core, id, &name);

    // The URI (with the password) goes in on stdin, never as an argument.
    let ping = |host: &str, port: u16, tls: bool| {
        let mut uri = format!(
            "mongodb://{}:{}@{host}:{port}/docs?authSource=docs&serverSelectionTimeoutMS=5000",
            c.user, c.password
        );
        if tls {
            uri.push_str(&format!("&tls=true&tlsCAFile={CA}"));
        }
        let script = format!(
            "try {{ print(connect({}).runCommand({{ ping: 1 }}).ok); }} catch (e) {{ print(\"refused: \" + e.message); }}\n",
            serde_json::to_string(&uri).unwrap()
        );
        let mut child = Command::new("docker")
            .args([
                "exec",
                "-i",
                "-e",
                "HOME=/tmp",
                &name,
                "mongosh",
                "--quiet",
                "--norc",
                "--nodb",
                "/dev/stdin",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(script.as_bytes())
            .unwrap();
        text(&child.wait_with_output().unwrap())
    };
    let out = ping(OTHER, port, true);
    assert_eq!(out.trim(), "1", "{out}");
    // Without TLS from the first byte the forwarder lets nothing through.
    let out = ping(OTHER, port, false);
    assert!(out.contains("refused"), "{out}");
    // A plaintext message whose length ends in 0x16 (278 bytes), the TLS record type,
    // is still plaintext: refused, with no answer from the database.
    let refused_before = core.block_on(core.db_host_reach(id)).unwrap().refused;
    let mut hello = Vec::new();
    for (key, value) in [("$db", "admin"), ("pad", &"x".repeat(216)[..])] {
        hello.push(0x02);
        hello.extend_from_slice(key.as_bytes());
        hello.push(0);
        hello.extend_from_slice(&(i32::try_from(value.len()).unwrap() + 1).to_le_bytes());
        hello.extend_from_slice(value.as_bytes());
        hello.push(0);
    }
    let mut doc = vec![0x10];
    doc.extend_from_slice(b"hello\0");
    doc.extend_from_slice(&1i32.to_le_bytes());
    doc.extend(hello);
    doc.push(0);
    let mut bson = (i32::try_from(doc.len()).unwrap() + 4)
        .to_le_bytes()
        .to_vec();
    bson.extend(doc);
    let mut message = Vec::new();
    let total = 16 + 4 + 1 + bson.len();
    assert_eq!(total, 278);
    message.extend_from_slice(&i32::try_from(total).unwrap().to_le_bytes());
    message.extend_from_slice(&1i32.to_le_bytes()); // requestID
    message.extend_from_slice(&0i32.to_le_bytes()); // responseTo
    message.extend_from_slice(&2013i32.to_le_bytes()); // OP_MSG
    message.extend_from_slice(&0u32.to_le_bytes()); // flagBits
    message.push(0); // a body section
    message.extend(bson);
    assert_eq!(message[0], 0x16);
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    stream.write_all(&message).unwrap();
    let mut answer = [0u8; 64];
    let read = std::io::Read::read(&mut stream, &mut answer);
    assert!(
        matches!(read, Ok(0))
            || read
                .as_ref()
                .is_err_and(|e| e.kind() != std::io::ErrorKind::WouldBlock
                    && e.kind() != std::io::ErrorKind::TimedOut),
        "the database answered plaintext: {read:?}"
    );
    std::thread::sleep(std::time::Duration::from_millis(500));
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert!(
        view.refused > refused_before,
        "{} {refused_before}",
        view.refused
    );

    // The linked servers' way in is unchanged: plain, on its own port.
    let out = ping("127.0.0.1", 27017, false);
    assert_eq!(out.trim(), "1", "{out}");
    let view = core.block_on(core.db_host_reach(id)).unwrap();
    assert!(view.refused >= 1);
    assert!(
        view.connections[0].url.contains("tls=true&tlsCAFile="),
        "{:?}",
        view.connections
    );

    // Not on the list: refused.
    open(&core, id, &["10.255.255.254"]);
    let out = ping(OTHER, port, true);
    assert!(out.contains("refused"), "{out}");
}

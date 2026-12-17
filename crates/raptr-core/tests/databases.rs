//! Database hosts in a real container engine (decision 0010, stage 1). Runs only with
//! `RAPTR_DOCKER_TESTS=1`: it pulls MariaDB and starts containers. Everything it makes
//! is labelled with its own data folder's scope and removed at the end, even on failure.

mod common;

use std::io::Read as _;
use std::net::TcpStream;
use std::process::{Command, Output};
use std::time::Duration;

use raptr_core::databases::{DbEngine, HostState, api::HostAction, engines, host};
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

/// Runs SQL as a database user over TCP from `container`, with the password in the
/// client's environment.
fn sql_as(
    client: &str,
    container: &str,
    user: &str,
    password: &str,
    database: &str,
    sql: &str,
) -> Output {
    docker(&[
        "exec",
        "-e",
        &format!("MYSQL_PWD={password}"),
        container,
        client,
        "-h127.0.0.1",
        "-P3306",
        &format!("-u{user}"),
        "-N",
        database,
        "-e",
        sql,
    ])
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// Whether something answers on 127.0.0.1:`port` with a greeting holding `what`
/// (MariaDB's name, MySQL's version).
fn greets(port: u16, what: &str) -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = [0u8; 128];
    let n = stream.read(&mut buf).unwrap_or(0);
    String::from_utf8_lossy(&buf[..n]).contains(what)
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mariadb_hosts_databases_passwords_and_dumps() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    mysql_like_hosts(DbEngine::Mariadb);
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mysql_hosts_databases_passwords_and_dumps() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    mysql_like_hosts(DbEngine::Mysql);
}

/// A MariaDB or MySQL host: made for a server's database, published on 127.0.0.1 only,
/// its admin refused from the network, passwords, dumps, lost volumes, a taken port and
/// deleting.
#[allow(clippy::too_many_lines)]
fn mysql_like_hosts(engine: DbEngine) {
    let id = engine.id();
    let client = engines::client(engine);
    // What its greeting says it is.
    let greeting = match engine {
        DbEngine::Mysql => "8.4.",
        _ => "MariaDB",
    };
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));

    // A database for a server makes the host the first time.
    let db = core
        .block_on(core.create_database_with(Some(engine), None, "LuckPerms", Some(server.clone())))
        .unwrap();
    assert_eq!(db.name, "fake_luckperms");
    assert_eq!(db.id, format!("{id}/fake_luckperms"));
    let hosts = core.db_hosts();
    assert_eq!(hosts.len(), 1);
    let h = &hosts[0];
    assert_eq!(h.host.id, id);
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert!(h.host.port >= engines::spec(engine).first_port);
    assert!(h.host.volume_mark.is_some());
    let name = host::docker_name(&paths, id);
    let links = &core.databases(Some(&server))[0].links;
    assert_eq!(links[0].label, "luckperms");
    // The first, empty dump.
    assert_eq!(core.db_host_backups(id).unwrap().len(), 1);

    // Published on 127.0.0.1 only.
    let published = text(&docker(&["port", &name]));
    assert!(
        published.contains(&format!("127.0.0.1:{}", h.host.port)),
        "{published}"
    );
    assert!(!published.contains("0.0.0.0"), "{published}");
    assert!(greets(h.host.port, greeting));

    // A native server reaches it on this computer.
    let c = core.database_connection(&db.id, Some(&server)).unwrap();
    assert_eq!((c.host.as_str(), c.port), ("127.0.0.1", h.host.port));
    assert_eq!(c.password.len(), 32);

    // The user signs in over TCP and has its database.
    let out = sql_as(
        client,
        &name,
        &c.user,
        &c.password,
        &c.database,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one');",
    );
    assert!(out.status.success(), "{}", text(&out));
    // …and nothing else.
    let out = sql_as(
        client,
        &name,
        &c.user,
        &c.password,
        &c.database,
        "SHOW DATABASES;",
    );
    let shown = text(&out);
    assert!(
        !shown.contains("mysql") && shown.contains("fake_luckperms"),
        "{shown}"
    );

    // The admin can't sign in from the network, even with its password; the user can,
    // by the host's name on its network.
    let options = text(&docker(&[
        "exec",
        &name,
        "cat",
        &format!("{}/{}", engines::SECRETS_DIR, engines::ROOT_OPTIONS_FILE),
    ]));
    let root_pw = options
        .lines()
        .find_map(|l| l.strip_prefix("password="))
        .expect("the option file has the password")
        .to_string();
    let image = engines::spec(engine).image;
    let image = format!(
        "{}@{}",
        image.split(':').next().unwrap(),
        image.split('@').nth(1).unwrap()
    );
    let from_network = |user: &str, password: &str| {
        docker(&[
            "run",
            "--rm",
            "--network",
            &name,
            "-e",
            &format!("MYSQL_PWD={password}"),
            "--entrypoint",
            client,
            &image,
            &format!("-hdb-{id}"),
            &format!("-u{user}"),
            "-e",
            "SELECT 1",
        ])
    };
    let root = from_network("root", &root_pw);
    assert!(!root.status.success(), "root signed in from the network");
    assert!(text(&root).contains("Access denied"), "{}", text(&root));
    let user = from_network(&c.user, &c.password);
    assert!(user.status.success(), "{}", text(&user));
    // Not over TCP inside the container either.
    let out = sql_as(client, &name, "root", &root_pw, "mysql", "SELECT 1");
    assert!(!out.status.success());
    // MySQL's user signs in with mysql_native_password, which plugins' old drivers know.
    if engine == DbEngine::Mysql {
        let out = docker(&[
            "exec",
            &name,
            "mysql",
            &format!(
                "--defaults-extra-file={}/{}",
                engines::SECRETS_DIR,
                engines::ROOT_OPTIONS_FILE
            ),
            "-N",
            "-e",
            &format!("SELECT plugin FROM mysql.user WHERE user = '{}'", c.user),
        ]);
        assert_eq!(text(&out).trim(), "mysql_native_password", "{}", text(&out));
    }
    // And never in the container's settings.
    let inspect = text(&docker(&["inspect", &name]));
    assert!(!inspect.contains(&root_pw) && !inspect.contains(&c.password));

    // A new password: the old one stops working.
    core.block_on(core.rotate_database_password(&db.id))
        .unwrap();
    let rotated = core.database_connection(&db.id, None).unwrap();
    assert_ne!(rotated.password, c.password);
    assert!(
        !sql_as(client, &name, &c.user, &c.password, &c.database, "SELECT 1")
            .status
            .success()
    );
    let c = rotated;
    let count = |c: &raptr_core::databases::Connection| {
        let out = sql_as(
            client,
            &name,
            &c.user,
            &c.password,
            &c.database,
            "SELECT COUNT(*) FROM t;",
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    assert_eq!(count(&c), "1");

    // Dump, lose the table, restore: the row is back.
    let made = core.block_on(core.backup_db_host(id)).unwrap();
    let out = sql_as(
        client,
        &name,
        &c.user,
        &c.password,
        &c.database,
        "DROP TABLE t;",
    );
    assert!(out.status.success(), "{}", text(&out));
    std::thread::sleep(Duration::from_millis(1100)); // backups are named by the second
    core.block_on(core.restore_db_host(id, &made.name)).unwrap();
    assert_eq!(count(&c), "1");
    let backups = core.db_host_backups(id).unwrap();
    assert!(
        backups
            .iter()
            .any(|b| b.label.as_deref() == Some("Before restore"))
    );

    // Its volume is replaced by one with another mark (as after switching container
    // engines and back): noticed, and nothing deleted.
    core.block_on(core.db_host_power(id, HostAction::Stop))
        .unwrap();
    assert_eq!(core.db_hosts()[0].state, HostState::Stopped);
    let in_volume = |script: &str| {
        let out = docker(&[
            "run",
            "--rm",
            "-v",
            &format!("{name}:/d"),
            "--entrypoint",
            "sh",
            &image,
            "-c",
            script,
        ]);
        assert!(out.status.success(), "{}", text(&out));
    };
    in_volume("echo someone-else > /d/.raptr-mark");
    let err = core
        .block_on(core.db_host_power(id, HostAction::Start))
        .unwrap_err();
    assert!(err.to_string().contains("is gone"), "{err}");
    assert_eq!(core.db_hosts()[0].state, HostState::DataGone);
    // A restore won't set up over it either.
    let err = core
        .block_on(core.restore_db_host(id, &made.name))
        .unwrap_err();
    assert!(err.to_string().contains("docker volume rm"), "{err}");
    assert!(docker(&["volume", "inspect", &name]).status.success());
    // Keeping it: the data is all there.
    core.block_on(core.keep_db_host_data(id)).unwrap();
    assert_eq!(core.db_hosts()[0].state, HostState::Running);
    assert_eq!(count(&c), "1");

    // The volume goes behind Raptr's back: noticed, not set up again empty.
    core.block_on(core.db_host_power(id, HostAction::Stop))
        .unwrap();
    docker(&["rm", "-f", &name]);
    assert!(docker(&["volume", "rm", &name]).status.success());
    let err = core
        .block_on(core.db_host_power(id, HostAction::Start))
        .unwrap_err();
    assert!(err.to_string().contains("is gone"), "{err}");
    assert_eq!(core.db_hosts()[0].state, HostState::DataGone);
    assert!(!docker(&["volume", "inspect", &name]).status.success());
    // Still known after a relaunch, and restoring brings it back, users and all.
    drop(core);
    let core = raptr_core::Core::new(paths.clone()).unwrap();
    assert_eq!(core.db_hosts()[0].state, HostState::DataGone);
    core.block_on(core.restore_db_host(id, &made.name)).unwrap();
    assert_eq!(core.db_hosts()[0].state, HostState::Running);
    assert_eq!(count(&c), "1");

    // Its port taken by another program while stopped: it moves.
    core.block_on(core.db_host_power(id, HostAction::Stop))
        .unwrap();
    let old = core.db_hosts()[0].host.port;
    let blocker = std::net::TcpListener::bind(("127.0.0.1", old)).unwrap();
    core.block_on(core.db_host_power(id, HostAction::Start))
        .unwrap();
    let moved = core.db_hosts()[0].host.port;
    assert_ne!(moved, old);
    assert!(greets(moved, greeting));
    drop(blocker);
    assert_eq!(
        core.database_connection(&db.id, Some(&server))
            .unwrap()
            .port,
        moved
    );

    // Deleting the database keeps a dump of it; deleting the host keeps a final one.
    core.block_on(core.delete_database(&db.id)).unwrap();
    assert!(core.databases(None).is_empty());
    assert!(core.databases(Some(&server)).is_empty());
    core.block_on(core.delete_db_host(id)).unwrap();
    assert!(core.db_hosts().is_empty());
    let kept = raptr_core::storage::backup::list(&paths, &format!("_db-{id}"));
    assert!(
        kept.iter()
            .any(|b| b.label.as_deref() == Some("Final backup"))
    );
    assert!(!docker(&["inspect", &name]).status.success());
    assert!(!docker(&["volume", "inspect", &name]).status.success());
}

/// Everything together: a database for a server, the server starting with its details
/// filled in, LuckPerms switched to it, and a new password reaching LuckPerms' settings.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_server_uses_its_database_end_to_end() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    let (dir, core, server) = common::setup_with_egg(|egg| {
        egg.replace(
            "server-port: '{{PORT}}'",
            "server-port: '{{PORT}}'\n      db-address: '{{db.luckperms.host}}:{{db.luckperms.port}}'",
        )
    });
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let folder = paths.server(&server);

    let db = core
        .block_on(core.create_database(None, "luckperms", Some(server.clone())))
        .unwrap();
    let port = core.db_hosts()[0].host.port;

    // The server starts with the database's address in its config.
    let mut console = Vec::new();
    core.start(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Running, &mut console);
    let props = std::fs::read_to_string(folder.join("server.properties")).unwrap();
    assert!(
        props.contains(&format!("db-address=127.0.0.1:{port}")),
        "{props}"
    );
    // Nothing that would pull the database from under it while it runs.
    let backup = core.block_on(core.backup_db_host("mariadb")).unwrap();
    for err in [
        core.block_on(core.rotate_database_password(&db.id)),
        core.block_on(core.restore_db_host("mariadb", &backup.name)),
        core.block_on(core.delete_database(&db.id)),
        core.block_on(core.delete_db_host("mariadb")),
    ] {
        let err = err.unwrap_err().to_string();
        assert!(err.starts_with("Stop "), "{err}");
    }
    core.stop(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Offline, &mut console);

    // LuckPerms (no data of its own yet) is switched to it.
    std::fs::create_dir_all(folder.join("plugins/LuckPerms")).unwrap();
    std::fs::write(folder.join("plugins/LuckPerms-Bukkit-5.4.141.jar"), "").unwrap();
    std::fs::write(
        folder.join("plugins/LuckPerms/config.yml"),
        "# LuckPerms\nstorage-method: h2\ndata:\n  address: localhost\n  database: minecraft\n  username: root\n  password: ''\n",
    )
    .unwrap();
    let plugins = raptr_core::databases::plugins::on_server(&core, &server).unwrap();
    let lp = plugins.iter().find(|p| p.id == "luckperms").unwrap();
    assert!(lp.installed && !lp.has_local_data, "{plugins:?}");
    core.block_on(core.use_database_for_plugin(&server, &db.id, "luckperms", false))
        .unwrap();
    let config = || std::fs::read_to_string(folder.join("plugins/LuckPerms/config.yml")).unwrap();
    let password = core.database_connection(&db.id, None).unwrap().password;
    let written = config();
    assert!(
        written.contains("storage-method: 'MariaDB'")
            || written.contains("storage-method: MariaDB"),
        "{written}"
    );
    assert!(written.contains(&format!("127.0.0.1:{port}")), "{written}");
    assert!(written.contains(&password), "{written}");
    assert!(
        written.starts_with("# LuckPerms"),
        "comments kept: {written}"
    );

    // A new password is written into LuckPerms' settings too.
    core.block_on(core.rotate_database_password(&db.id))
        .unwrap();
    let new = core.database_connection(&db.id, None).unwrap().password;
    assert_ne!(new, password);
    let rewritten = config();
    assert!(
        rewritten.contains(&new) && !rewritten.contains(&password),
        "{rewritten}"
    );
    assert_eq!(
        core.databases(Some(&server))[0].links[0].plugins,
        ["luckperms"]
    );
}

/// A server in a container reaches its database by name on a network it shares with the
/// host alone, with the details in its environment; another server linked to the same
/// host can't reach it through that.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_container_server_reaches_its_database_by_name() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    use raptr_core::model::BackendKind;
    use raptr_core::storage::store;
    use raptr_core::{Core, Installed, ServerConfig, ServerState};

    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    struct RemoveBoxes;
    impl Drop for RemoveBoxes {
        fn drop(&mut self) {
            docker(&["rm", "-f", "raptr-box", "raptr-box2"]);
        }
    }
    let _boxes = RemoveBoxes;
    std::fs::create_dir_all(paths.eggs().join("box")).unwrap();
    std::fs::write(
        paths.eggs().join("box/egg.yaml"),
        "meta:\n  version: RPTR_v2\nname: Box\ndocker_images:\n  Debian: ghcr.io/pterodactyl/yolks:debian\nstartup: bash /home/container/check.sh\nconfig:\n  startup:\n    done: Done (\n",
    )
    .unwrap();
    let config = |id: &str| ServerConfig {
        extra: Default::default(),
        id: id.into(),
        name: id.into(),
        recipe: "box".into(),
        version: String::new(),
        values: [("PORT".to_string(), common::free_port().to_string())].into(),
        eula_accepted: false,
        installed: Some(Installed::default()),
        auto_restart: false,
        upnp: false,
        backend: BackendKind::Docker,
        autostart: false,
        restart_at: None,
        group: None,
        schedules: Vec::new(),
        modpack: None,
        loader_version: None,
        stop_when_empty_minutes: None,
        domain: None,
        backups: Default::default(),
        install_pending: None,
        blueprint: None,
        java: None,
        ask_before_start: false,
        protected: false,
    };
    // `box` says what it got, whether the database answers, and listens on 7777 (its
    // RCON, say). `box2` tries to reach `box` by name.
    let reach = "if (exec 3<>/dev/tcp/$DB_HOST/$DB_PORT) 2>/dev/null; then echo reached; else echo unreachable; fi\n";
    let wait = "echo \"Done (0.1s)!\"\nwhile read line; do [ \"$line\" = stop ] && exit 0; done\n";
    let scripts = [
        (
            "box",
            format!(
                "echo \"host=$DB_HOST port=$DB_PORT\"\n{reach}python3 -m http.server 7777 >/dev/null 2>&1 &\nsleep 1\n{wait}"
            ),
        ),
        (
            "box2",
            format!(
                "{reach}if (exec 3<>/dev/tcp/raptr-box/7777) 2>/dev/null; then echo peer-by-name; else echo peer-not-by-name; fi\n{wait}"
            ),
        ),
    ];
    for (id, script) in &scripts {
        store::save(&paths, &config(id)).unwrap();
        std::fs::create_dir_all(paths.server(id)).unwrap();
        std::fs::write(paths.server(id).join("check.sh"), script).unwrap();
    }
    let core = Core::new(paths.clone()).unwrap();
    let db = core
        .block_on(core.create_database(None, "data", Some("box".into())))
        .unwrap();
    core.link_database(&db.id, "box2", Some("data")).unwrap();

    let mut console = Vec::new();
    core.start("box").unwrap();
    common::wait_for(&core, ServerState::Running, &mut console);
    let all = format!("{console:#?}");
    assert!(all.contains("host=db-mariadb port=3306"), "{all}");
    assert!(all.contains("reached"), "{all}");
    assert!(!all.contains("unreachable"), "{all}");

    let network = format!("{}-box", host::docker_name(&paths, "mariadb"));
    let mut console = Vec::new();
    core.start("box2").unwrap();
    common::wait_for(&core, ServerState::Running, &mut console);
    let all = format!("{console:#?}");
    assert!(
        all.contains("reached") && !all.contains("\"unreachable"),
        "{all}"
    );
    // Not by name: they share no network of Raptr's. (By address it depends on the
    // engine: Docker Engine keeps networks apart; OrbStack routes between them.)
    assert!(all.contains("peer-not-by-name"), "{all}");
    let networks = |c: &str| {
        let out = docker(&[
            "inspect",
            "-f",
            "{{range $k, $v := .NetworkSettings.Networks}}{{$k}} {{end}}",
            c,
        ]);
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let (one, two) = (networks("raptr-box"), networks("raptr-box2"));
    assert!(one.contains(&network), "{one:?}");
    let shared: Vec<&String> = one.iter().filter(|n| two.contains(n)).collect();
    assert_eq!(shared, [&"bridge".to_string()], "{one:?} {two:?}");
    let pair2 = format!("{}-box2", host::docker_name(&paths, "mariadb"));
    let host_on = networks(&host::docker_name(&paths, "mariadb"));
    assert!(
        host_on.contains(&network) && host_on.contains(&pair2),
        "{host_on:?}"
    );

    for id in ["box", "box2"] {
        core.stop(id).unwrap();
        common::wait_for(&core, ServerState::Offline, &mut console);
    }
    // Unlinking takes their shared network away.
    core.unlink_database(&db.id, "box2").unwrap();
    let gone = format!("{}-box2", host::docker_name(&paths, "mariadb"));
    let mut tries = 0;
    while docker(&["network", "inspect", &gone]).status.success() {
        tries += 1;
        assert!(tries < 50, "{gone} is still there");
        std::thread::sleep(Duration::from_millis(100));
    }
    docker(&["rm", "-f", "raptr-box", "raptr-box2"]);
}

/// The image as `docker run` takes it: `name@sha256:…`.
fn image_of(engine: DbEngine) -> String {
    let image = engines::spec(engine).image;
    format!(
        "{}@{}",
        image
            .rsplit_once(':')
            .map_or(image, |(n, _)| n)
            .split('@')
            .next()
            .unwrap(),
        image.split('@').nth(1).unwrap()
    )
}

/// Runs SQL as a PostgreSQL user over TCP from `container`, with the password in the
/// client's environment.
fn psql_as(container: &str, user: &str, password: &str, database: &str, sql: &str) -> Output {
    docker(&[
        "exec",
        "-e",
        &format!("PGPASSWORD={password}"),
        container,
        "psql",
        "-h",
        "127.0.0.1",
        "-U",
        user,
        "-d",
        database,
        "-X",
        "-A",
        "-t",
        "-v",
        "ON_ERROR_STOP=1",
        "-c",
        sql,
    ])
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn postgres_hosts_databases_passwords_and_dumps() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));

    // A PostgreSQL database for a server makes its host the first time.
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Postgres),
            None,
            "Plan",
            Some(server.clone()),
        ))
        .unwrap();
    assert_eq!(db.id, "postgres/fake_plan");
    assert_eq!(db.user, "fake_plan");
    let h = core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == "postgres")
        .unwrap();
    assert_eq!(h.host.engine, DbEngine::Postgres);
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert!(h.host.port >= 15432);
    assert_eq!(h.host.memory_mb, 512);
    assert_eq!(core.db_host_backups("postgres").unwrap().len(), 1);
    let name = host::docker_name(&paths, "postgres");
    let published = text(&docker(&["port", &name]));
    assert!(
        published.contains(&format!("127.0.0.1:{}", h.host.port)),
        "{published}"
    );
    assert!(!published.contains("0.0.0.0"), "{published}");
    assert!(TcpStream::connect(("127.0.0.1", h.host.port)).is_ok());

    // The user signs in over TCP and owns its database.
    let c = core.database_connection(&db.id, Some(&server)).unwrap();
    assert_eq!((c.host.as_str(), c.port), ("127.0.0.1", h.host.port));
    let out = psql_as(
        &name,
        &c.user,
        &c.password,
        &c.database,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one');",
    );
    assert!(out.status.success(), "{}", text(&out));
    let count = |c: &raptr_core::databases::Connection| {
        let out = psql_as(
            &name,
            &c.user,
            &c.password,
            &c.database,
            "SELECT COUNT(*) FROM t;",
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    assert_eq!(count(&c), "1");

    // …and nothing else: not another database, nor the engine's own.
    let other = core
        .block_on(core.create_database(Some("postgres".into()), "other", None))
        .unwrap();
    let o = core.database_connection(&other.id, None).unwrap();
    for database in [o.database.as_str(), "postgres", "template1"] {
        let out = psql_as(&name, &c.user, &c.password, database, "SELECT 1;");
        assert!(!out.status.success(), "{database}: {}", text(&out));
        assert!(text(&out).contains("permission denied"), "{}", text(&out));
    }
    let out = psql_as(&name, &o.user, &o.password, &c.database, "SELECT 1;");
    assert!(!out.status.success(), "{}", text(&out));

    // The admin can't sign in from the network, even with its password; the user can,
    // by the host's name on its network.
    let pgpass = text(&docker(&[
        "exec",
        &name,
        "cat",
        &format!("{}/{}", engines::SECRETS_DIR, engines::PG_PASSWORD_FILE),
    ]));
    let admin_pw = pgpass
        .trim()
        .strip_prefix("*:*:*:postgres:")
        .expect("the password file has the password")
        .to_string();
    let image = image_of(DbEngine::Postgres);
    let from_network = |user: &str, password: &str, database: &str| {
        docker(&[
            "run",
            "--rm",
            "--network",
            &name,
            "-e",
            &format!("PGPASSWORD={password}"),
            "--entrypoint",
            "psql",
            &image,
            "-h",
            "db-postgres",
            "-U",
            user,
            "-d",
            database,
            "-c",
            "SELECT 1",
        ])
    };
    let admin = from_network("postgres", &admin_pw, "postgres");
    assert!(
        !admin.status.success(),
        "postgres signed in from the network"
    );
    assert!(
        text(&admin).contains("rejects connection"),
        "{}",
        text(&admin)
    );
    let user = from_network(&c.user, &c.password, &c.database);
    assert!(user.status.success(), "{}", text(&user));
    let out = psql_as(&name, "postgres", &admin_pw, "postgres", "SELECT 1");
    assert!(!out.status.success());
    let inspect = text(&docker(&["inspect", &name]));
    assert!(!inspect.contains(&admin_pw) && !inspect.contains(&c.password));

    // A new password: the old one stops working.
    core.block_on(core.rotate_database_password(&db.id))
        .unwrap();
    let rotated = core.database_connection(&db.id, None).unwrap();
    assert_ne!(rotated.password, c.password);
    assert!(
        !psql_as(&name, &c.user, &c.password, &c.database, "SELECT 1")
            .status
            .success()
    );
    let c = rotated;
    assert_eq!(count(&c), "1");

    // Dump, lose the table, restore: the row is back, and still the user's.
    let made = core.block_on(core.backup_db_host("postgres")).unwrap();
    let out = psql_as(&name, &c.user, &c.password, &c.database, "DROP TABLE t;");
    assert!(out.status.success(), "{}", text(&out));
    std::thread::sleep(Duration::from_millis(1100));
    core.block_on(core.restore_db_host("postgres", &made.name))
        .unwrap();
    assert_eq!(count(&c), "1");
    let out = psql_as(
        &name,
        &c.user,
        &c.password,
        &c.database,
        "INSERT INTO t VALUES (2, 'two');",
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        core.db_host_backups("postgres")
            .unwrap()
            .iter()
            .any(|b| b.label.as_deref() == Some("Before restore"))
    );

    // The volume goes behind Raptr's back: noticed, and a restore brings it back, users
    // and all.
    core.block_on(core.db_host_power("postgres", HostAction::Stop))
        .unwrap();
    docker(&["rm", "-f", &name]);
    assert!(docker(&["volume", "rm", &name]).status.success());
    let err = core
        .block_on(core.db_host_power("postgres", HostAction::Start))
        .unwrap_err();
    assert!(err.to_string().contains("is gone"), "{err}");
    let state = |core: &raptr_core::Core| {
        core.db_hosts()
            .into_iter()
            .find(|h| h.host.id == "postgres")
            .unwrap()
            .state
    };
    assert_eq!(state(&core), HostState::DataGone);
    core.block_on(core.restore_db_host("postgres", &made.name))
        .unwrap();
    assert_eq!(state(&core), HostState::Running);
    assert_eq!(count(&c), "1");
    assert!(
        psql_as(&name, &o.user, &o.password, &o.database, "SELECT 1")
            .status
            .success()
    );

    // Deleting the database keeps a dump; deleting the host keeps a final one.
    core.block_on(core.delete_database(&db.id)).unwrap();
    assert!(
        !psql_as(&name, &c.user, &c.password, &c.database, "SELECT 1")
            .status
            .success()
    );
    core.block_on(core.delete_db_host("postgres")).unwrap();
    assert!(core.db_hosts().is_empty());
    let kept = raptr_core::storage::backup::list(&paths, "_db-postgres");
    assert!(
        kept.iter()
            .any(|b| b.label.as_deref() == Some("Final backup"))
    );
    assert!(!docker(&["volume", "inspect", &name]).status.success());
}

/// Runs a command as a Valkey user from `container`, with the password in the client's
/// environment.
fn valkey_as(container: &str, user: &str, password: &str, args: &[&str]) -> Output {
    let mut all = vec![
        "exec",
        "-e",
        "REDISCLI_AUTH",
        container,
        "valkey-cli",
        "--no-auth-warning",
        "--user",
        user,
    ];
    all.extend_from_slice(args);
    Command::new("docker")
        .env("REDISCLI_AUTH", password)
        .args(&all)
        .output()
        .expect("docker runs")
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn valkey_hosts_databases_passwords_and_dumps() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));

    // A Valkey database gets a small host of its own.
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Valkey),
            None,
            "cache",
            Some(server.clone()),
        ))
        .unwrap();
    assert_eq!(db.id, "valkey-fake-cache/fake_cache");
    let id = "valkey-fake-cache";
    let h = core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == id)
        .unwrap();
    assert_eq!(h.host.engine, DbEngine::Valkey);
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert!(h.host.port >= 16379);
    assert_eq!(h.host.memory_mb, 128);
    let name = host::docker_name(&paths, id);
    let published = text(&docker(&["port", &name]));
    assert!(
        published.contains(&format!("127.0.0.1:{}", h.host.port)),
        "{published}"
    );
    assert!(!published.contains("0.0.0.0"), "{published}");
    // A host with a database can't take another.
    let err = core
        .block_on(core.create_database(Some(id.into()), "more", None))
        .unwrap_err();
    assert!(err.to_string().contains("holds one"), "{err}");

    // The user reads and writes.
    let c = core.database_connection(&db.id, Some(&server)).unwrap();
    assert_eq!((c.host.as_str(), c.port), ("127.0.0.1", h.host.port));
    let out = valkey_as(&name, &c.user, &c.password, &["SET", "k", "v"]);
    assert_eq!(text(&out).trim(), "OK");
    let get = |c: &raptr_core::databases::Connection| {
        text(&valkey_as(&name, &c.user, &c.password, &["GET", "k"]))
            .trim()
            .to_string()
    };
    assert_eq!(get(&c), "v");
    // But can't run the server: settings, users, shutting it down.
    for cmd in [
        &["CONFIG", "GET", "maxmemory"][..],
        &["ACL", "SETUSER", "x", "on"],
        &["SHUTDOWN"],
    ] {
        let out = text(&valkey_as(&name, &c.user, &c.password, cmd));
        assert!(out.contains("NOPERM"), "{cmd:?}: {out}");
    }

    // `default` is off: nobody gets in without the user, from the network or inside.
    let image = image_of(DbEngine::Valkey);
    let alias = format!("db-{id}");
    let from_network = |args: &[&str]| {
        let mut all = vec![
            "run",
            "--rm",
            "--network",
            &name,
            "--entrypoint",
            "valkey-cli",
            &image,
            "-h",
            &alias,
        ];
        all.extend_from_slice(args);
        text(&docker(&all))
    };
    assert!(from_network(&["PING"]).contains("NOAUTH"));
    assert!(from_network(&["--user", "default", "--pass", "x", "PING"]).contains("WRONGPASS"));
    assert!(text(&docker(&["exec", &name, "valkey-cli", "GET", "k"])).contains("NOAUTH"));
    let user = from_network(&[
        "--no-auth-warning",
        "--user",
        &c.user,
        "--pass",
        &c.password,
        "GET",
        "k",
    ]);
    assert_eq!(user.trim(), "v");
    // Its password is nowhere in plain: not the users' file, nor the container's settings.
    let acl = text(&docker(&["exec", &name, "cat", "/etc/raptr-users.acl"]));
    assert!(acl.starts_with("user default reset off"), "{acl}");
    assert!(!acl.contains(&c.password));
    assert!(!text(&docker(&["inspect", &name])).contains(&c.password));

    // Another Valkey database is another host, which this user can't sign in to.
    let other = core
        .block_on(core.create_database_with(Some(DbEngine::Valkey), None, "sessions", None))
        .unwrap();
    assert_eq!(other.host, "valkey-sessions");
    let other_name = host::docker_name(&paths, "valkey-sessions");
    let out = text(&valkey_as(&other_name, &c.user, &c.password, &["GET", "k"]));
    assert!(out.contains("WRONGPASS"), "{out}");

    // A new password: the old one stops working, the data stays.
    core.block_on(core.rotate_database_password(&db.id))
        .unwrap();
    let rotated = core.database_connection(&db.id, None).unwrap();
    assert_ne!(rotated.password, c.password);
    assert!(text(&valkey_as(&name, &c.user, &c.password, &["GET", "k"])).contains("WRONGPASS"));
    let c = rotated;
    assert_eq!(get(&c), "v");

    // Dump, lose the key, restore: it's back.
    let made = core.block_on(core.backup_db_host(id)).unwrap();
    assert_eq!(
        text(&valkey_as(&name, &c.user, &c.password, &["DEL", "k"])).trim(),
        "1"
    );
    std::thread::sleep(Duration::from_millis(1100));
    core.block_on(core.restore_db_host(id, &made.name)).unwrap();
    assert_eq!(get(&c), "v");
    let state = |core: &raptr_core::Core| {
        core.db_hosts()
            .into_iter()
            .find(|h| h.host.id == id)
            .unwrap()
            .state
    };
    assert_eq!(state(&core), HostState::Running);

    // The volume goes behind Raptr's back: noticed, and a restore brings it back.
    core.block_on(core.db_host_power(id, HostAction::Stop))
        .unwrap();
    docker(&["rm", "-f", &name]);
    assert!(docker(&["volume", "rm", &name]).status.success());
    let err = core
        .block_on(core.db_host_power(id, HostAction::Start))
        .unwrap_err();
    assert!(err.to_string().contains("is gone"), "{err}");
    assert_eq!(state(&core), HostState::DataGone);
    core.block_on(core.restore_db_host(id, &made.name)).unwrap();
    assert_eq!(state(&core), HostState::Running);
    assert_eq!(get(&c), "v");

    // Deleting a Valkey database deletes its host, keeping a final backup.
    core.block_on(core.delete_database(&db.id)).unwrap();
    assert!(core.db_hosts().iter().all(|h| h.host.id != id));
    let kept = raptr_core::storage::backup::list(&paths, &format!("_db-{id}"));
    assert!(
        kept.iter()
            .any(|b| b.label.as_deref() == Some("Final backup"))
    );
    assert!(!docker(&["volume", "inspect", &name]).status.success());
    core.block_on(core.delete_database(&other.id)).unwrap();
    assert!(core.db_hosts().is_empty());
}

/// A plugin's move replaces what's in the database: refused into one with tables
/// already, and its host is backed up first ("Before moving LuckPerms' data").
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_plugins_data_moves_only_into_an_empty_database_backed_up_first() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    // A server that can't start: the move stops right after the backup.
    let (dir, core, server) = common::setup_with_egg(|egg| {
        egg.lines()
            .map(|l| {
                if l.trim_start().starts_with("command:") {
                    "    command: 'false'"
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let folder = paths.server(&server);
    let db = core
        .block_on(core.create_database(None, "luckperms", Some(server.clone())))
        .unwrap();
    let c = core.database_connection(&db.id, None).unwrap();
    let name = host::docker_name(&paths, "mariadb");
    let lp = folder.join("plugins/LuckPerms");
    std::fs::create_dir_all(&lp).unwrap();
    std::fs::write(folder.join("plugins/LuckPerms-Bukkit-5.4.141.jar"), "").unwrap();
    let config = "storage-method: h2\ndata:\n  address: localhost\n";
    std::fs::write(lp.join("config.yml"), config).unwrap();
    std::fs::write(lp.join("luckperms-h2-v2.mv.db"), "data").unwrap();
    let before_moving = || {
        core.db_host_backups("mariadb")
            .unwrap()
            .iter()
            .filter(|b| b.label.as_deref() == Some("Before moving LuckPerms' data"))
            .count()
    };

    let out = sql_as(
        "mariadb",
        &name,
        &c.user,
        &c.password,
        &c.database,
        "CREATE TABLE x (id INT);",
    );
    assert!(out.status.success(), "{}", text(&out));
    let e = core
        .block_on(core.use_database_for_plugin(&server, &db.id, "luckperms", false))
        .unwrap_err()
        .to_string();
    assert!(e.contains("has tables in it already"), "{e}");
    assert_eq!(before_moving(), 0);
    assert_eq!(
        std::fs::read_to_string(lp.join("config.yml")).unwrap(),
        config
    );

    let out = sql_as(
        "mariadb",
        &name,
        &c.user,
        &c.password,
        &c.database,
        "DROP TABLE x;",
    );
    assert!(out.status.success(), "{}", text(&out));
    let e = core
        .block_on(core.use_database_for_plugin(&server, &db.id, "luckperms", false))
        .unwrap_err()
        .to_string();
    assert!(e.contains("Nothing was changed"), "{e}");
    assert_eq!(before_moving(), 1);
    assert_eq!(
        std::fs::read_to_string(lp.join("config.yml")).unwrap(),
        config
    );

    // PostgreSQL: its tables are counted in the database itself (not in `postgres`,
    // where information_schema would see none of them).
    let pg = core
        .block_on(core.create_database_with(
            Some(DbEngine::Postgres),
            None,
            "lp_pg",
            Some(server.clone()),
        ))
        .unwrap();
    core.block_on(core.query_database(
        &pg.id,
        "CREATE TABLE luckperms_players (uuid TEXT PRIMARY KEY)",
        raptr_core::databases::browse::QueryOptions {
            write: true,
            ..Default::default()
        },
    ))
    .unwrap();
    let e = core
        .block_on(core.use_database_for_plugin(&server, &pg.id, "luckperms", false))
        .unwrap_err()
        .to_string();
    assert!(e.contains("has tables in it already"), "{e}");
    assert_eq!(
        std::fs::read_to_string(lp.join("config.yml")).unwrap(),
        config
    );
}

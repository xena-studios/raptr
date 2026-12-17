use super::*;

thread_local! {
    /// The `ssh` this thread's tests run instead of the real one.
    pub(super) static FAKE_SSH: std::cell::RefCell<Option<OsString>> = const { std::cell::RefCell::new(None) };
}

fn target(host: &str) -> SshTarget {
    SshTarget {
        host: host.into(),
        user: None,
        port: None,
        identity: None,
    }
}

#[test]
fn machines_are_added_renamed_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    assert!(list(&paths).unwrap().is_empty());
    let a = add(&paths, target("box"), None).unwrap();
    assert_eq!((a.id.as_str(), a.name.as_str()), ("box", "box"));
    let b = add(&paths, target("box"), Some("  ".into())).unwrap();
    assert_eq!(b.id, "box-2", "ids stay unique");
    let c = add(&paths, target("10.0.0.5"), Some("Local".into())).unwrap();
    assert_eq!(c.id, "local-2", "`local` is this computer's");
    assert_eq!(rename(&paths, "box", "Big box").unwrap().name, "Big box");
    assert!(rename(&paths, "nope", "x").is_err());
    assert!(remove(&paths, "box-2").unwrap());
    assert!(!remove(&paths, "box-2").unwrap());
    let ids: Vec<String> = list(&paths).unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(ids, ["box", "local-2"]);
    assert_eq!(get(&paths, "box").unwrap().unwrap().name, "Big box");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn the_file_reads_like_the_docs_say() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    std::fs::write(
        dir.path().join(FILE),
        "[[machine]]\nid = \"box\"\nname = \"The box\"\n[machine.ssh]\nhost = \"box.lan\"\nuser = \"me\"\nport = 2222\n",
    )
    .unwrap();
    let machines = list(&paths).unwrap();
    assert_eq!(machines[0].ssh.port, Some(2222));
    assert_eq!(machines[0].ssh.user.as_deref(), Some("me"));
    assert_eq!(resolve(&paths, "box").unwrap().host, "box.lan");
    // A bare host works too.
    let bare = resolve(&paths, "pi@raspberry").unwrap();
    assert_eq!(
        (bare.host.as_str(), bare.user.as_deref()),
        ("raspberry", Some("pi"))
    );
    assert!(resolve(&paths, "-oProxyCommand=evil").is_err());
}

#[test]
fn targets_that_look_like_options_are_refused() {
    assert!(check(&target("box")).is_ok());
    assert!(check(&target("-oProxyCommand=x")).is_err());
    assert!(check(&target("a b")).is_err());
    assert!(check(&target("")).is_err());
    let mut t = target("box");
    t.user = Some("-l".into());
    assert!(check(&t).is_err());
    t.user = None;
    t.port = Some(0);
    assert!(check(&t).is_err());
    t.port = None;
    t.identity = Some("key\nfile".into());
    assert!(check(&t).is_err());
}

#[test]
fn ssh_gets_safe_arguments() {
    let t = SshTarget {
        host: "box".into(),
        user: Some("me".into()),
        port: Some(2222),
        identity: Some("/k/id".into()),
    };
    let args: Vec<String> = ssh_args(&t, &proxy_command(false))
        .into_iter()
        .map(|a| a.into_string().unwrap())
        .collect();
    let joined = args.join(" ");
    assert!(joined.starts_with("-T -o BatchMode=yes -o ConnectTimeout=10"));
    assert!(joined.contains("-p 2222 -l me -i /k/id box -- "));
    assert_eq!(
        args.last().unwrap(),
        "PATH=\"$HOME/.local/bin:/usr/local/bin:$PATH\" exec raptr proxy"
    );
    assert!(proxy_command(true).ends_with("raptr proxy --start"));
}

#[test]
fn failures_read_in_plain_words() {
    let auth = classify("box", "me@box: Permission denied (publickey).\n", Some(255));
    assert_eq!(auth, MachineError::Auth { host: "box".into() });
    assert!(auth.to_string().contains("check `ssh box` works"));
    assert!(matches!(
        classify(
            "box",
            "ssh: Could not resolve hostname box: nodename nor servname provided",
            Some(255)
        ),
        MachineError::UnknownHost { .. }
    ));
    assert!(matches!(
        classify(
            "box",
            "ssh: connect to host box port 22: Connection refused",
            Some(255)
        ),
        MachineError::Refused { .. }
    ));
    let unreachable = classify(
        "box",
        "ssh: connect to host box port 22: Operation timed out",
        Some(255),
    );
    assert_eq!(
        unreachable,
        MachineError::Unreachable {
            host: "box".into(),
            why: "Operation timed out".into()
        }
    );
    assert!(matches!(
        classify("box", "Host key verification failed.", Some(255)),
        MachineError::HostKey { .. }
    ));
    assert!(matches!(
        classify("box", "bash: line 1: raptr: command not found", Some(127)),
        MachineError::NotInstalled { .. }
    ));
    assert!(matches!(
        classify("box", "sh: 1: exec: raptr: not found", Some(127)),
        MachineError::NotInstalled { .. }
    ));
    assert!(matches!(
        classify("box", "Raptr isn't running on this machine.", Some(3)),
        MachineError::NotRunning { .. }
    ));
    assert_eq!(
        classify("box", "", Some(1)),
        MachineError::Closed {
            host: "box".into(),
            why: "ssh exited with code 1".into()
        }
    );
}

#[test]
fn ids_are_plain() {
    assert_eq!(new_id("My Big Box!", &[]), "my-big-box");
    assert_eq!(new_id("---", &[]), "machine");
    assert_eq!(new_id("local", &[]), "local-2");
}

/// A fake `ssh` (a shell script) stands in for the real one, so the transport's
/// plumbing is tested without a server.
#[cfg(unix)]
mod plumbing {
    use super::*;

    fn fake_ssh(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir.join("ssh");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn with_ssh<T>(body: &str, test: impl FnOnce() -> T) -> T {
        let dir = tempfile::tempdir().unwrap();
        let ssh = fake_ssh(dir.path(), body);
        FAKE_SSH.with(|f| *f.borrow_mut() = Some(ssh.into_os_string()));
        let out = test();
        FAKE_SSH.with(|f| *f.borrow_mut() = None);
        out
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn connect_says_hello_and_lines_flow() {
        // Answers hello, then echoes every line back.
        let script = r#"read line; echo '{"jsonrpc":"2.0","method":"event","params":{}}'; echo '{"jsonrpc":"2.0","id":0,"result":{"app":"raptr","version":"0.1.0"}}'; while read l; do echo "$l"; done"#;
        with_ssh(script, || {
            runtime().block_on(async {
                let (connection, hello) =
                    connect(&target("box"), false, Some("mcp")).await.unwrap();
                assert_eq!(hello["version"], "0.1.0");
                let (mut writer, mut reader) = connection.split();
                writer.send("ping").await.unwrap();
                assert_eq!(reader.next_line().await.unwrap(), "ping");
                drop(writer);
                assert!(matches!(
                    reader.next_line().await,
                    Err(MachineError::Closed { .. })
                ));
            });
        });
    }

    #[test]
    fn a_missing_raptr_reads_as_not_installed() {
        with_ssh(
            "echo 'bash: raptr: command not found' >&2; exit 127",
            || {
                runtime().block_on(async {
                    let err = connect(&target("box"), false, None).await.err().unwrap();
                    assert_eq!(err, MachineError::NotInstalled { host: "box".into() });
                });
            },
        );
        with_ssh(
            "echo \"Raptr isn't running on this machine.\" >&2; exit 3",
            || {
                let mut proxy = BlockingProxy::open(&target("box"), false).unwrap();
                let _ = proxy.send("{}");
                match proxy.recv(Duration::from_secs(5)) {
                    Err(RecvError::Closed(e)) => {
                        assert_eq!(e, MachineError::NotRunning { host: "box".into() });
                    }
                    other => panic!("{other:?}"),
                }
            },
        );
    }

    #[test]
    fn run_streams_output_and_its_exit_code() {
        with_ssh("echo one; echo two >&2; exit 4", || {
            runtime().block_on(async {
                let mut seen = Vec::new();
                let outcome = run(&target("box"), "whatever", Duration::from_secs(10), |l| {
                    seen.push(l.to_string());
                })
                .await
                .unwrap();
                seen.sort();
                assert_eq!(seen, ["one", "two"]);
                assert_eq!(outcome.code, Some(4));
                assert!(outcome.error.is_some());
            });
        });
    }

    #[test]
    fn no_ssh_says_so() {
        with_ssh("exit 0", || {
            FAKE_SSH.with(|f| *f.borrow_mut() = Some("/nonexistent/ssh".into()));
            let err = BlockingProxy::open(&target("box"), false).err().unwrap();
            assert_eq!(err, MachineError::NoSsh);
        });
    }
}

#[test]
fn hosts_and_users_are_plain_names() {
    for host in [
        "box",
        "box.lan",
        "10.0.0.5",
        "[fe80::1]",
        "fe80::1",
        "my_box-2",
    ] {
        assert!(check(&target(host)).is_ok(), "{host}");
    }
    for host in [
        "",
        "-oProxyCommand=x",
        "box;id",
        "$(id)",
        "a b",
        "box`x`",
        "%h",
        "b'x",
        "box\n",
    ] {
        assert!(check(&target(host)).is_err(), "{host:?}");
    }
    let with_user = |user: &str| SshTarget {
        user: Some(user.into()),
        ..target("box")
    };
    assert!(check(&with_user("me.you_2-x")).is_ok());
    for user in ["me;id", "$(x)", "-l", "a b", "me@x"] {
        assert!(check(&with_user(user)).is_err(), "{user:?}");
    }
}

#[tokio::test]
async fn lines_over_the_cap_end_the_connection() {
    let mut buf = Vec::new();
    let mut reader = tokio::io::BufReader::new(&b"one\r\ntwo\nthree"[..]);
    assert_eq!(
        read_capped(&mut reader, &mut buf, 64)
            .await
            .unwrap()
            .as_deref(),
        Some("one")
    );
    assert_eq!(
        read_capped(&mut reader, &mut buf, 64)
            .await
            .unwrap()
            .as_deref(),
        Some("two")
    );
    assert_eq!(
        read_capped(&mut reader, &mut buf, 64)
            .await
            .unwrap()
            .as_deref(),
        Some("three")
    );
    assert_eq!(read_capped(&mut reader, &mut buf, 64).await.unwrap(), None);
    let long = [b'x'; 100];
    let mut reader = tokio::io::BufReader::new(&long[..]);
    assert!(read_capped(&mut reader, &mut buf, 64).await.is_err());
}

#[test]
fn the_install_command_passes_the_user_on() {
    let plain = install_command(None);
    assert!(plain.contains("sh \"$f\" --service;"), "{plain}");
    let as_raptr = install_command(Some(SERVICE_USER));
    assert!(
        as_raptr.contains("sh \"$f\" --service --user raptr;"),
        "{as_raptr}"
    );
}

#[test]
fn only_plain_users_other_than_root_are_made() {
    assert!(check_service_user("raptr").is_ok());
    assert!(check_service_user("game_srv-2").is_ok());
    for bad in [
        "",
        "root",
        "-x",
        "Raptr",
        "a b",
        "a;b",
        "$(id)",
        &"x".repeat(33),
    ] {
        assert!(check_service_user(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn lingering_off_says_the_one_command_that_fixes_it() {
    let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(linger_warning("box", &lines(&["linger=yes"])), None);
    assert_eq!(
        linger_warning("box", &lines(&[])),
        None,
        "macOS, or no service"
    );
    let warning = linger_warning("box", &lines(&["linger=no raptr"])).unwrap();
    assert!(
        warning.contains("sudo loginctl enable-linger raptr"),
        "{warning}"
    );
    assert!(warning.contains("box"), "{warning}");
}

#[test]
fn a_machine_can_sign_in_as_another_user() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let mut root = target("box");
    root.user = Some("root".into());
    root.port = Some(2222);
    let added = add(&paths, root, None).unwrap();
    let changed = set_user(&paths, &added.id, "raptr").unwrap();
    assert_eq!(changed.ssh.user.as_deref(), Some("raptr"));
    let stored = get(&paths, &added.id).unwrap().unwrap();
    assert_eq!(
        (stored.ssh.user.as_deref(), stored.ssh.port),
        (Some("raptr"), Some(2222))
    );
    assert!(set_user(&paths, "nope", "raptr").is_err());
}

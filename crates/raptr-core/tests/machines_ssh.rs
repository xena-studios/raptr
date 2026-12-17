//! A machine over SSH, for real: `RAPTR_DOCKER_TESTS=1`. A container runs sshd and a
//! Linux `raptr`, and the transport reaches it the way the app does (`ssh … raptr
//! proxy`): not running, started, then hello, list_servers and subscribe; and a user
//! without `raptr` reads as not installed. Everything it makes is labelled
//! `raptr.test.machines` and removed at the end.
//!
//! It needs a Linux `raptr` that runs on Ubuntu 24.04: `RAPTR_LINUX_BIN`, or on Linux the
//! workspace's `target/debug/raptr` (CI's Linux job builds it first). Skips otherwise.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use raptr_core::integrations::control::{Client, ControlError};
use raptr_core::integrations::machines::{self, MachineError};
use raptr_core::protocol::SshTarget;
use serde_json::json;

/// Ubuntu 24.04, the same C library as CI's runners.
const IMAGE: &str = "ubuntu:noble-20261110";

/// Removes the container however the test ends.
struct Container(String);

impl Drop for Container {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", "-v", &self.0])
            .output();
    }
}

fn linux_raptr() -> Option<PathBuf> {
    if let Some(bin) = std::env::var_os("RAPTR_LINUX_BIN") {
        return Some(PathBuf::from(bin));
    }
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/raptr");
    (cfg!(target_os = "linux") && built.exists()).then_some(built)
}

fn docker(args: &[&str]) -> String {
    let out = Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs");
    assert!(
        out.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Installs sshd, adds `raptr` (with the binary) and `empty` (without), each signing in
/// with `key.pub`, then runs sshd. `raptr serve` isn't started: the test starts it.
const SETUP: &str = r#"set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq >/dev/null
apt-get install -y -qq --no-install-recommends openssh-server ca-certificates >/dev/null
mkdir -p /run/sshd
for u in raptr empty; do
  useradd -m -s /bin/bash "$u"
  mkdir -p "/home/$u/.ssh"
  cp /keys/key.pub "/home/$u/.ssh/authorized_keys"
  chown -R "$u:$u" "/home/$u/.ssh"
  chmod 700 "/home/$u/.ssh"
  chmod 600 "/home/$u/.ssh/authorized_keys"
done
mkdir -p /home/raptr/.local/bin
cp /opt/raptr /home/raptr/.local/bin/raptr
chmod 755 /home/raptr/.local/bin/raptr
chown -R raptr:raptr /home/raptr/.local
touch /ready
exec /usr/sbin/sshd -D -e
"#;

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_machine_over_ssh() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the SSH machine test (it needs Docker)");
    }
    let Some(bin) = linux_raptr() else {
        eprintln!(
            "No Linux raptr: set RAPTR_LINUX_BIN to one (cargo build -p raptr-cli on Linux); skipping"
        );
        return;
    };
    let bin = bin.canonicalize().expect("RAPTR_LINUX_BIN exists");

    // A key for this test only, and an ssh that keeps host keys out of ~/.ssh.
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("key");
    let status = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .status()
        .expect("ssh-keygen runs");
    assert!(status.success());
    let wrapper = dir.path().join("ssh");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec ssh -F /dev/null -o UserKnownHostsFile={} -o GlobalKnownHostsFile=/dev/null \"$@\"\n",
            dir.path().join("known_hosts").display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    // SAFETY: this is the only test in this binary, and nothing else runs yet.
    unsafe { std::env::set_var("RAPTR_SSH", &wrapper) };

    let id = docker(&[
        "run",
        "-d",
        "--label",
        "raptr.test.machines=1",
        "-p",
        "127.0.0.1::22",
        "-v",
        &format!("{}:/opt/raptr:ro", bin.display()),
        "-v",
        &format!("{}:/keys:ro", dir.path().display()),
        IMAGE,
        "sh",
        "-c",
        SETUP,
    ]);
    let container = Container(id);
    let port: u16 = docker(&["port", &container.0, "22/tcp"])
        .lines()
        .next()
        .and_then(|l| l.rsplit(':').next())
        .and_then(|p| p.parse().ok())
        .expect("a mapped port");
    let target = |user: &str| SshTarget {
        host: "127.0.0.1".into(),
        user: Some(user.into()),
        port: Some(port),
        identity: Some(key.display().to_string()),
    };

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        // sshd comes up once apt is done.
        let deadline = Instant::now() + Duration::from_secs(300);
        let first = loop {
            match machines::connect(&target("raptr"), false, None).await {
                Err(MachineError::Refused { .. } | MachineError::Closed { .. })
                    if Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                other => break other,
            }
        };
        assert_eq!(
            first.err(),
            Some(MachineError::NotRunning {
                host: "127.0.0.1".into()
            }),
            "raptr is there but not running"
        );
        let missing = machines::connect(&target("empty"), false, None).await;
        assert_eq!(
            missing.err(),
            Some(MachineError::NotInstalled {
                host: "127.0.0.1".into()
            })
        );

        // Started the way machine_start does it.
        let started = machines::run(
            &target("raptr"),
            &machines::start_command(),
            Duration::from_secs(60),
            |_| {},
        )
        .await
        .unwrap();
        assert_eq!(started.code, Some(0), "{:?}", started.output);

        let (connection, hello) = machines::connect(&target("raptr"), false, Some("test"))
            .await
            .unwrap();
        assert_eq!(hello["app"], "raptr");
        assert_eq!(hello["machine"]["os"], "linux");
        let (mut writer, mut reader) = connection.split();
        let mut ask = async |id: u64, method: &str| {
            writer
                .send_json(&json!({ "jsonrpc": "2.0", "id": id, "method": method }))
                .await
                .unwrap();
            loop {
                let line = reader.next_line().await.unwrap();
                let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
                if reply["id"] == id {
                    return reply;
                }
            }
        };
        assert_eq!(ask(1, "list_servers").await["result"], json!([]));
        assert_eq!(ask(2, "subscribe").await["result"]["subscribed"], true);
    });

    // The CLI's blocking client, the same way `raptr list --machine` connects.
    let mut client = Client::connect_ssh(&target("raptr"), false, None).unwrap();
    assert_eq!(client.list_servers().unwrap(), json!([]));
    let wrong_key = SshTarget {
        identity: Some(dir.path().join("nope").display().to_string()),
        ..target("nobody")
    };
    assert!(matches!(
        Client::connect_ssh(&wrong_key, false, None).err(),
        Some(ControlError::Machine(MachineError::Auth { .. }))
    ));
    drop(container);
}

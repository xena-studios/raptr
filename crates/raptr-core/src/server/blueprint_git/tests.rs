use super::*;
use base64::Engine as _;
use std::io::{Read as _, Write as _};
use std::sync::{Arc, Mutex};

fn paths() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    (dir, paths)
}

/// Saves a sign-in as `github::connect` would.
fn signed_in(paths: &Paths, expires: Option<&str>) {
    let file = serde_json::json!({ "token": "ghp_x", "login": "ada", "expires": expires });
    std::fs::write(paths.root().join("github.json"), file.to_string()).unwrap();
}

/// A private repo over http: every file of a bare repo, for `x-access-token:<token>`
/// only. Returns its address and the sign-ins it was sent.
fn private_repo(folder: &Path, token: &str) -> (String, Arc<Mutex<Vec<String>>>) {
    let work = folder.join("work");
    let bare = folder.join("repo.git");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("a.txt"), "hello\n").unwrap();
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-q", "-b", "main"]);
    run(&["add", "."]);
    run(&["commit", "-q", "-m", "one"]);
    run(&["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
    run(&["-C", bare.to_str().unwrap(), "update-server-info"]);

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let wanted = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"))
    );
    let (log, root) = (seen.clone(), folder.to_path_buf());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let text = String::from_utf8_lossy(&got).into_owned();
            let auth = text
                .lines()
                .find_map(|l| l.strip_prefix("Authorization: "))
                .unwrap_or("")
                .to_string();
            let path = text.split(' ').nth(1).unwrap_or("/");
            let path = path.split('?').next().unwrap().trim_start_matches('/');
            let (status, body) = if auth != wanted {
                (
                    "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"git\"",
                    Vec::new(),
                )
            } else {
                match std::fs::read(root.join(path)) {
                    Ok(body) => ("200 OK", body),
                    Err(_) => ("404 Not Found", Vec::new()),
                }
            };
            log.lock().unwrap().push(auth);
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&body);
        }
    });
    (host, seen)
}

#[test]
fn the_token_reaches_git_for_its_host_only() {
    let (dir, paths) = paths();
    let (host, seen) = private_repo(dir.path(), "secret-1");
    let url = format!("{host}/repo.git");
    let look = |sign_in_to: Option<(&str, &str)>| {
        let mut cmd = command(&paths, None);
        if let Some((host, token)) = sign_in_to {
            sign_in(&mut cmd, host, token);
            // Anyone can see a command line; the token isn't on it.
            assert!(cmd.get_args().all(|a| !a.to_string_lossy().contains(token)));
        }
        cmd.args(["ls-remote", "--", &url, "HEAD"]);
        run(cmd, LOOK)
    };
    assert!(look(Some((&host, "secret-1"))).unwrap().contains("HEAD"));
    seen.lock().unwrap().clear();

    let refused = look(Some((&host, "wrong"))).unwrap_err();
    assert!(is_access(&refused), "{refused}");
    seen.lock().unwrap().clear();

    let elsewhere = look(Some((github::HOST, "secret-1"))).unwrap_err();
    assert!(is_access(&elsewhere), "{elsewhere}");
    assert!(seen.lock().unwrap().iter().all(String::is_empty));

    // To Raptr it's a repo not everyone can read, and one it says it can't.
    assert!(!is_public(&paths, &url));
    let e = ls_remote(&paths, &url, None).unwrap_err();
    assert!(e.access, "{}", e.message);
}

#[test]
fn a_public_repo_is_one_read_without_a_sign_in() {
    let (dir, paths) = paths();
    // Nothing on this computer, nor over SSH, counts.
    assert!(!is_public(&paths, dir.path().to_str().unwrap()));
    assert!(!is_public(&paths, "git@github.com:owner/repo.git"));
    assert!(!is_public(&paths, "ssh://git@github.com/owner/repo"));
}

#[cfg(unix)]
#[test]
fn git_that_hangs_is_ended() {
    let mut cmd = Command::new("sh");
    // Its child holds the pipes open; the whole group ends.
    cmd.args(["-c", "sleep 30 & wait"]);
    let began = Instant::now();
    let error = run(cmd, Duration::from_millis(200)).unwrap_err();
    assert!(error.contains("took more than"), "{error}");
    assert!(began.elapsed() < Duration::from_secs(5));
}

#[test]
fn errors_name_the_machine_the_repo_and_the_fix() {
    let (_dir, paths) = paths();
    let machine = crate::integrations::machines::this_machine().name;
    let url = "https://github.com/owner/repo";
    let no_user =
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled";
    let gone = "remote: Repository not found.\nfatal: repository 'https://github.com/owner/repo/' not found";
    let refused = "remote: Invalid username or token.\nfatal: Authentication failed for 'https://github.com/owner/repo/'";

    let e = explain(&paths, url, no_user, false);
    assert!(e.access);
    for part in [machine.as_str(), "owner/repo", "raptr github login"] {
        assert!(e.message.contains(part), "{}", e.message);
    }
    let e = explain(&paths, url, gone, true);
    assert!(e.message.contains("gh command"), "{}", e.message);

    signed_in(&paths, None);
    let e = explain(&paths, url, gone, true);
    assert!(
        e.message.contains("(ada) can't see owner/repo"),
        "{}",
        e.message
    );
    let e = explain(&paths, url, refused, true);
    assert!(e.message.contains("turned down"), "{}", e.message);

    signed_in(&paths, Some("2020-01-01T00:00:00Z"));
    let e = explain(&paths, url, no_user, false);
    assert!(e.message.contains("has expired"), "{}", e.message);

    // SSH ends with advice; what happened comes first.
    let e = explain(
        &paths,
        "git@git.example.com:a/b.git",
        "Host key verification failed.\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.",
        false,
    );
    assert!(
        e.message.contains("ssh -T git@git.example.com"),
        "{}",
        e.message
    );

    // No internet isn't a sign-in problem.
    let e = explain(
        &paths,
        url,
        "fatal: unable to access 'https://github.com/owner/repo/': Could not resolve host: github.com",
        true,
    );
    assert!(!e.access);
    assert!(
        e.message.contains("Could not resolve host"),
        "{}",
        e.message
    );
}

#[test]
fn passwords_in_addresses_are_seen_and_hidden() {
    for bad in [
        "https://ada:hunter2@example.com/a/b",
        "https://ghp_abc@github.com/a/b",
        "https://x-access-token:ghp_abc@github.com/a/b",
        "https://GITHUB_PAT_abc@github.com/a/b",
        "https://0123456789012345678901234567890123@example.com/a/b",
    ] {
        assert!(has_password(bad), "{bad}");
        let shown = without_password(bad);
        assert!(!shown.contains('@') && shown.ends_with("/a/b"), "{shown}");
    }
    for fine in [
        "https://github.com/a/b",
        "https://org@dev.azure.com/org/p/_git/r",
        "ssh://git@github.com/a/b",
        "git@github.com:a/b.git",
        "a/b",
        "https://example.com/a@b/c",
    ] {
        assert!(!has_password(fine), "{fine}");
        assert_eq!(without_password(fine), fine);
    }
}

#[test]
fn one_repo_is_the_same_however_its_written() {
    for other in [
        "Owner/Repo",
        "https://github.com/owner/repo.git",
        "git@github.com:owner/repo.git",
        "ssh://git@github.com/owner/repo",
    ] {
        assert!(same_repo("owner/repo", other), "{other}");
    }
    assert!(!same_repo("owner/repo", "owner/other"));
    assert!(!same_repo("owner/repo", "https://example.com/owner/repo"));
}

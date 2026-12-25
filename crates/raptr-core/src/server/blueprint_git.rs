//! Running `git` for blueprints: fetching their repos and looking for new commits, signed
//! in to GitHub when this machine is, and saying plainly what's wrong when it can't.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::blueprint::lock::github_repo_of;
use crate::integrations::github;
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// The longest a look at a repo takes, and a fetch of one.
const LOOK: Duration = Duration::from_secs(60);
const FETCH: Duration = Duration::from_secs(10 * 60);

/// Why git couldn't do something.
#[derive(Debug)]
pub(super) struct GitError {
    pub message: String,
    /// The repo couldn't be read: no sign-in, a refused one, or no such repo. (Not a
    /// network that's down.)
    pub access: bool,
}

impl From<GitError> for Error {
    fn from(e: GitError) -> Self {
        Error::InvalidState(e.message)
    }
}

/// A folder with nothing in it: no hooks, and no settings of the user's.
fn empty_folder(paths: &Paths) -> PathBuf {
    let empty = paths.repos().join(".no-hooks");
    let _ = std::fs::create_dir_all(&empty);
    empty
}

/// `git`, never asking for a password in a terminal and never running hooks.
fn command(paths: &Paths, dir: Option<&Path>) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-c")
        .arg(format!("core.hooksPath={}", empty_folder(paths).display()))
        .args(["-c", "protocol.file.allow=user"])
        // A folder's own `.git/config` can name programs to run; none of them run.
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
        ])
        // A blueprint's files arrive as committed, whatever this computer's git does
        // to line endings (Git for Windows turns on `core.autocrlf`).
        .args(["-c", "core.autocrlf=false", "-c", "core.eol=lf"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        // Its errors are read below, in English.
        .env("LC_ALL", "C")
        .stdin(Stdio::null());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    cmd
}

/// Signs `cmd` in to `host` with `token` and nothing else. Git gets it from a helper that
/// reads the environment, so it's on no command line and no other helper is told to
/// keep it; it's asked for only when the host wants a sign-in.
fn sign_in(cmd: &mut Command, host: &str, token: &str) {
    cmd.args(["-c", "credential.helper="])
        .arg("-c")
        .arg(format!(
            "credential.{host}.helper=!f() {{ test \"$1\" = get && echo username=x-access-token && echo \"password=$RAPTR_GIT_TOKEN\"; }}; f"
        ))
        .env("RAPTR_GIT_TOKEN", token);
}

/// Runs it, for at most `limit`; what it printed, or all it said went wrong.
fn run(mut cmd: Command, limit: Duration) -> Result<String, String> {
    use std::io::Read as _;
    // Its own process group, so ending it ends the `ssh` or `git-remote-https` it started.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Git isn't installed. On a Mac, run `xcode-select --install`; elsewhere, install git."
                    .to_string()
            } else {
                format!("couldn't run git: {e}")
            }
        })?;
    let read = |mut from: Box<dyn std::io::Read + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = from.read_to_end(&mut bytes);
            let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        rx
    };
    let out = read(Box::new(child.stdout.take().expect("piped")));
    let err = read(Box::new(child.stderr.take().expect("piped")));
    let began = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if began.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
            Ok(None) => {
                #[cfg(unix)]
                if let Ok(group) = i32::try_from(child.id()) {
                    // SAFETY: a signal to the process group made for this child above.
                    unsafe { libc::kill(-group, libc::SIGKILL) };
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("it took more than {} seconds", limit.as_secs()));
            }
            Err(e) => return Err(format!("couldn't run git: {e}")),
        }
    };
    let text = |rx: std::sync::mpsc::Receiver<String>| {
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
    };
    if status.success() {
        Ok(text(out).trim().to_string())
    } else {
        Err(text(err).trim().to_string())
    }
}

/// Runs git on what's already on this computer.
pub(super) fn git(paths: &Paths, dir: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut cmd = command(paths, dir);
    cmd.args(args);
    run(cmd, LOOK).map_err(|e| Error::InvalidState(format!("Git: {}", last_line(&e))))
}

/// Runs git against the repo at `url`: signed in to GitHub if this machine is, then as
/// the user's own git is set up, then (for GitHub) with their SSH key.
fn remote(
    paths: &Paths,
    dir: Option<&Path>,
    url: &str,
    limit: Duration,
    args: impl Fn(&str) -> Vec<String>,
) -> std::result::Result<String, GitError> {
    let on_github = url
        .get(..HOST_SLASH.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(HOST_SLASH));
    let token = on_github.then(|| github::token(paths)).flatten();
    let mut first = None;
    if let Some(token) = &token {
        let mut cmd = command(paths, dir);
        sign_in(&mut cmd, github::HOST, token);
        cmd.args(args(url));
        match run(cmd, limit) {
            Ok(out) => return Ok(out),
            Err(e) if is_access(&e) => first = Some(e),
            Err(e) => return Err(explain(paths, url, &e, true)),
        }
    }
    let mut cmd = command(paths, dir);
    cmd.args(args(url));
    let failed = match run(cmd, limit) {
        Ok(out) => return Ok(out),
        Err(e) => e,
    };
    if on_github
        && is_access(&failed)
        && let Some(repo) = github_repo_of(url)
    {
        let mut cmd = command(paths, dir);
        cmd.args(args(&format!("ssh://git@github.com/{repo}.git")));
        if let Ok(out) = run(cmd, limit) {
            return Ok(out);
        }
    }
    let error = first.unwrap_or(failed);
    Err(explain(paths, url, &error, token.is_some()))
}

const HOST_SLASH: &str = "https://github.com/";

/// Git said the repo can't be read with the sign-in it had.
fn is_access(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "authentication failed",
        "could not read username",
        "could not read password",
        "permission denied (publickey",
        "host key verification failed",
        "repository not found",
        "invalid username or token",
        "access denied",
        "returned error: 401",
        "returned error: 403",
        "returned error: 404",
    ]
    .iter()
    .any(|s| error.contains(s))
        || (error.contains("repository '") && error.contains("' not found"))
}

fn last_line(text: &str) -> &str {
    text.lines()
        .rfind(|l| !l.trim().is_empty())
        .unwrap_or("it failed without saying why")
        .trim()
}

/// What went wrong, on which machine, and what to do about it.
fn explain(paths: &Paths, url: &str, error: &str, signed_in: bool) -> GitError {
    let machine = crate::integrations::machines::this_machine().name;
    let repo = github_repo_of(url);
    let name = repo.clone().unwrap_or_else(|| without_password(url));
    let lower = error.to_ascii_lowercase();
    if lower.contains("host key verification failed") {
        let host = ssh_host(url).unwrap_or("github.com".into());
        return GitError {
            message: format!(
                "{machine} doesn't know {host}'s SSH key yet. On {machine}, as the user Raptr runs as, run `ssh -T git@{host}` once and accept it."
            ),
            access: true,
        };
    }
    if !is_access(error) {
        // The line that says what happened, not the advice ssh ends with.
        let line = error
            .lines()
            .find(|l| l.starts_with("fatal:") || l.starts_with("ssh:"))
            .unwrap_or_else(|| last_line(error));
        return GitError {
            message: format!("Git couldn't read {name}: {}", line.trim()),
            access: false,
        };
    }
    const CONNECT: &str =
        "connect GitHub where you link the blueprint, or run `raptr github login` there";
    let saved = github::load(paths).ok().flatten();
    let message = match (&repo, saved) {
        (Some(repo), Some(s)) if s.expired() => format!(
            "{machine} can't read {repo}: its GitHub sign-in ({}) has expired. Make a new token and {CONNECT}.",
            s.login
        ),
        (Some(repo), Some(s)) if signed_in && !lower.contains("not found") => format!(
            "GitHub turned down {machine}'s sign-in ({}) for {repo}. The token may have been deleted, or isn't allowed to read this repo. Make a new one and {CONNECT}.",
            s.login
        ),
        (Some(repo), Some(s)) if signed_in => format!(
            "{machine}'s GitHub sign-in ({}) can't see {repo}. Check the name, and that the token includes this repo with read access to its contents.",
            s.login
        ),
        (Some(repo), _) if signed_in => format!(
            "{machine} can't read {repo} with the GitHub token it has (from its environment or the gh command). Check the name, or {CONNECT}."
        ),
        (Some(repo), _) => {
            format!("{machine} can't read {repo}. Check the name. If it's private, {CONNECT}.")
        }
        (None, _) => format!(
            "{machine} can't read {name}. Check the address. If it's private, set up git there (as the user Raptr runs as) so it can clone it: an SSH key or a saved sign-in."
        ),
    };
    GitError {
        message,
        access: true,
    }
}

/// The host of an SSH address.
fn ssh_host(url: &str) -> Option<String> {
    let rest = match url.strip_prefix("ssh://") {
        Some(rest) => rest.split('/').next()?,
        None if url.contains("://") => return None,
        None => url.split_once(':')?.0,
    };
    let host = rest.rsplit('@').next()?;
    Some(host.split(':').next()?.to_string()).filter(|h| !h.is_empty())
}

/// Fetches `wanted` (a branch, tag or commit) of `url` into the bare repo `store`.
pub(super) fn fetch_into(paths: &Paths, store: &Path, url: &str, wanted: &str) -> Result<()> {
    remote(paths, Some(store), url, FETCH, |url| {
        [
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--",
            url,
            wanted,
        ]
        .map(String::from)
        .to_vec()
    })?;
    Ok(())
}

/// The newest commit on a remote branch, without fetching it.
pub(super) fn ls_remote(
    paths: &Paths,
    url: &str,
    r#ref: Option<&str>,
) -> std::result::Result<String, GitError> {
    let wanted = r#ref.filter(|r| !r.is_empty()).unwrap_or("HEAD");
    let out = remote(paths, None, url, LOOK, |url| {
        ["ls-remote", "--", url, wanted].map(String::from).to_vec()
    })?;
    // A branch is listed before a tag of the same name; HEAD alone for the default.
    out.lines()
        .find_map(|l| {
            let (sha, name) = l.split_once('\t')?;
            (name == wanted
                || name == format!("refs/heads/{wanted}")
                || name == format!("refs/tags/{wanted}"))
            .then(|| sha.to_string())
        })
        .or_else(|| {
            out.lines()
                .next()
                .and_then(|l| l.split('\t').next())
                .map(str::to_string)
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GitError {
            message: format!("The branch {wanted} isn't there."),
            access: false,
        })
}

/// Whether anyone can read the repo: git with none of this machine's sign-ins or
/// settings. SSH always signs in, so an SSH address never counts.
pub(super) fn is_public(paths: &Paths, url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("https://") && !lower.starts_with("http://") {
        return false;
    }
    let empty = empty_folder(paths);
    let mut cmd = command(paths, Some(&empty));
    cmd.args(["-c", "credential.helper=", "ls-remote", "--", url, "HEAD"])
        // No ~/.gitconfig (helpers, `insteadOf` to SSH) and no ~/.netrc.
        .env("HOME", &empty)
        .env("USERPROFILE", &empty)
        .env("XDG_CONFIG_HOME", &empty)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_CONFIG_GLOBAL")
        .env_remove("GIT_CONFIG_SYSTEM")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_CONFIG_PARAMETERS");
    run(cmd, LOOK).is_ok()
}

/// The user part of `https://user:password@host/…`, and where it is.
fn user_part(url: &str) -> Option<(usize, &str)> {
    let start = url.find("://")? + 3;
    let host = url[start..].split('/').next()?;
    Some((start, &host[..host.rfind('@')?]))
}

/// An address with a password or token in it. It would be saved in the server's
/// `raptr.toml`, which the server can read, and shown to everyone who sees the link.
pub(super) fn has_password(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    user_part(&lower).is_some_and(|(_, user)| {
        user.contains(':')
            || (!lower.starts_with("ssh://")
                && (user.len() >= 30
                    || ["ghp_", "gho_", "ghs_", "github_pat_", "glpat-"]
                        .iter()
                        .any(|p| user.starts_with(p))))
    })
}

/// The address to show: without a password in it.
pub fn without_password(url: &str) -> String {
    match user_part(url) {
        Some((start, user)) if has_password(url) => {
            format!("{}{}", &url[..start], &url[start + user.len() + 1..])
        }
        _ => url.to_string(),
    }
}

/// Two addresses of one repo, however each is written.
pub fn same_repo(a: &str, b: &str) -> bool {
    let key = |url: &str| {
        let url = normalize_repo(url);
        github_repo_of(&url).map_or(url, |r| format!("github:{}", r.to_ascii_lowercase()))
    };
    key(a) == key(b)
}

/// A folder on this computer (rather than a Git address).
pub(super) fn local_folder(repo: &str) -> Option<PathBuf> {
    let looks_remote = repo.contains("://") || (repo.contains('@') && repo.contains(':'));
    let path = PathBuf::from(shellexpand_home(repo));
    (!looks_remote && path.is_dir()).then_some(path)
}

pub(super) fn shellexpand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => path.to_string(),
    }
}

/// Whether a repo is a Git address on another computer (`https://`, `http://`, `ssh://`,
/// `git://`, `user@host:path`, or `owner/repo` for GitHub): never a folder here, nor a
/// `file://` or other local address, so fetching it can't read this computer's files.
pub fn is_remote_repo(repo: &str) -> bool {
    let repo = repo.trim();
    if repo.is_empty() || local_folder(repo).is_some() {
        return false;
    }
    let url = normalize_repo(repo);
    let lower = url.to_ascii_lowercase();
    if ["https://", "http://", "ssh://", "git://"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
    {
        return true;
    }
    // `user@host:path`, as scp writes it.
    match url.split_once(':') {
        Some((login, path)) => login.split_once('@').is_some_and(|(user, host)| {
            !user.is_empty()
                && !host.is_empty()
                && !host.starts_with('-')
                && !login.contains('/')
                && !path.is_empty()
                && !path.starts_with(':')
        }),
        None => false,
    }
}

/// `github.com/owner/repo` and `owner/repo` become full addresses.
pub fn normalize_repo(repo: &str) -> String {
    let repo = repo.trim().trim_end_matches('/');
    if local_folder(repo).is_some() || repo.contains("://") || repo.contains('@') {
        return repo.to_string();
    }
    if let Some(rest) = repo.strip_prefix("github.com/") {
        return format!("https://github.com/{rest}");
    }
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() == 2 && parts.iter().all(|p| !p.is_empty() && !p.contains('.')) {
        return format!("https://github.com/{repo}");
    }
    repo.to_string()
}

#[cfg(test)]
mod tests;

//! The `Host` entries in ~/.ssh/config, offered when adding a machine. Patterns with
//! wildcards (`Host *`, `Host *.lan`) aren't machines, so they're left out. `Include`
//! is followed one level deep (its files' own includes aren't).

use std::path::{Path, PathBuf};

/// The concrete host names in the user's SSH config, in the order they're written.
pub fn hosts() -> Vec<String> {
    let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
    else {
        return Vec::new();
    };
    let ssh = home.join(".ssh");
    let mut out = Vec::new();
    read(&ssh, &ssh.join("config"), 0, &mut out);
    out
}

fn read(ssh_dir: &Path, file: &Path, depth: u8, out: &mut Vec<String>) {
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    for (keyword, args) in text.lines().filter_map(directive) {
        if keyword.eq_ignore_ascii_case("host") {
            for name in args.split_whitespace() {
                let name = name.trim_matches('"');
                let concrete = !name.is_empty() && !name.contains(['*', '?', '!', '%']);
                if concrete && !out.iter().any(|h| h == name) {
                    out.push(name.to_string());
                }
            }
        } else if keyword.eq_ignore_ascii_case("include") && depth == 0 {
            for pattern in args.split_whitespace() {
                for path in expand(ssh_dir, pattern.trim_matches('"')) {
                    read(ssh_dir, &path, depth + 1, out);
                }
            }
        }
    }
}

/// `Keyword args` or `Keyword=args`, without comments and blank lines.
fn directive(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let split = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let (keyword, rest) = line.split_at(split);
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    Some((keyword, rest.trim()))
}

/// An Include's files: relative to ~/.ssh, `~/` for home, and `*` in the file name.
fn expand(ssh_dir: &Path, pattern: &str) -> Vec<PathBuf> {
    let path = if let Some(rest) = pattern.strip_prefix("~/") {
        ssh_dir.parent().unwrap_or(ssh_dir).join(rest)
    } else {
        let p = Path::new(pattern);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            ssh_dir.join(p)
        }
    };
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    if !name.contains('*') {
        return vec![path];
    }
    let (prefix, suffix) = name.split_once('*').unwrap_or((name, ""));
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(suffix) && n.len() >= name.len() - 1)
        })
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concrete_hosts_and_one_level_of_includes() {
        let dir = std::env::temp_dir().join(format!("raptr-ssh-config-{}", std::process::id()));
        let ssh = dir.join(".ssh");
        std::fs::create_dir_all(ssh.join("config.d")).unwrap();
        std::fs::write(
            ssh.join("config"),
            "# mine\nHost box nas\n  User me\nHost *\n  ServerAliveInterval 30\n\
             Host=*.lan\nInclude config.d/*\nhost \"pi\" box\n",
        )
        .unwrap();
        std::fs::write(
            ssh.join("config.d/work"),
            "Host build-server\nInclude deeper\n",
        )
        .unwrap();
        std::fs::write(ssh.join("deeper"), "Host too-deep\n").unwrap();
        let mut out = Vec::new();
        read(&ssh, &ssh.join("config"), 0, &mut out);
        assert_eq!(out, ["box", "nas", "build-server", "pi"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn directives_take_either_form() {
        assert_eq!(directive("Host box"), Some(("Host", "box")));
        assert_eq!(directive("  Include = a b"), Some(("Include", "a b")));
        assert_eq!(directive("# Host x"), None);
        assert_eq!(directive(""), None);
    }
}

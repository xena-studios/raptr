//! Minimal `.properties` editing that keeps comments, order and unknown keys.

use std::path::Path;

use crate::Result;
use crate::storage::files::{read_inside, write_inside};

/// Sets `key=value` pairs in a `.properties` file in the server folder `root`,
/// creating it if needed.
pub fn set(root: &Path, path: &Path, pairs: &[(&str, String)]) -> Result<()> {
    let existing = read_inside(root, path)?.unwrap_or_default();
    write_inside(root, path, apply(&existing, pairs).as_bytes())
}

/// For egg "file" rules: a line starting with a key is replaced by that key's value.
pub fn set_lines(root: &Path, path: &Path, pairs: &[(&str, String)]) -> Result<()> {
    // Pterodactyl only edits files that exist.
    let Some(existing) = read_inside(root, path)? else {
        return Ok(());
    };
    let mut out = String::with_capacity(existing.len());
    for line in existing.lines() {
        match pairs.iter().find(|(k, _)| line.starts_with(k)) {
            Some((_, value)) => out.push_str(value),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    write_inside(root, path, out.as_bytes())
}

pub(crate) fn apply(existing: &str, pairs: &[(&str, String)]) -> String {
    let mut done = vec![false; pairs.len()];
    let mut out = String::with_capacity(existing.len() + 64);
    for line in existing.lines() {
        let trimmed = line.trim_start();
        let key = (!trimmed.starts_with('#') && !trimmed.starts_with('!'))
            .then(|| trimmed.split(['=', ':']).next().unwrap_or("").trim());
        match key.and_then(|k| pairs.iter().position(|(pk, _)| *pk == k)) {
            Some(i) => {
                out.push_str(&format!("{}={}\n", pairs[i].0, pairs[i].1));
                done[i] = true;
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    for (i, (k, v)) in pairs.iter().enumerate() {
        if !done[i] {
            out.push_str(&format!("{k}={v}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::apply;

    #[test]
    fn replaces_and_appends_keeping_comments() {
        let input = "#Minecraft server properties\nmotd=Hi\nserver-port=25565\n";
        let out = apply(
            input,
            &[
                ("server-port", "25570".into()),
                ("online-mode", "true".into()),
            ],
        );
        assert_eq!(
            out,
            "#Minecraft server properties\nmotd=Hi\nserver-port=25570\nonline-mode=true\n"
        );
    }
}

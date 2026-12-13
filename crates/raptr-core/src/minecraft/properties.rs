//! Minimal `.properties` editing that keeps comments, order and unknown keys.

use std::path::Path;

use crate::storage::files::{TextFile, read_text_inside, write_inside};
use crate::{Error, Result};

/// Sets `key=value` pairs in a `.properties` file in the server folder `root`,
/// creating it if needed. Values are plain text, escaped as Java reads them
/// ([`escape`]).
pub fn set(root: &Path, path: &Path, pairs: &[(&str, String)]) -> Result<()> {
    let (existing, bom) = match read_text_inside(root, path)? {
        TextFile::Missing => (String::new(), false),
        TextFile::Text { text, bom } => (text, bom),
        TextFile::NotUtf8 => {
            return Err(Error::InvalidState(format!(
                "{} isn't UTF-8 text, so Raptr left it as it is.",
                path.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
    };
    write_inside(root, path, &TextFile::bytes(bom, &edit(&existing, pairs)))
}

/// [`set`] on a file's text.
pub fn edit(existing: &str, pairs: &[(&str, String)]) -> String {
    let pairs: Vec<(&str, String)> = pairs.iter().map(|(k, v)| (*k, escape(v))).collect();
    apply(existing, &pairs)
}

/// For egg "file" rules: a line starting with a key is replaced by that key's value.
pub fn edit_lines(existing: &str, pairs: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(existing.len());
    for line in existing.lines() {
        match pairs.iter().find(|(k, _)| line.starts_with(k)) {
            Some((_, value)) => out.push_str(value),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

/// A value as a `.properties` file holds it: anything beyond ASCII as `\uXXXX`, line
/// breaks as `\n`, and a backslash doubled. A backslash that already starts an escape
/// people type on purpose (`\n` for a second MOTD line, `\u00A7`, `\\`) is kept, so
/// what the server's settings say stays what it means.
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let chars: Vec<char> = value.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let next = chars.get(i + 1).copied();
                let unicode = next == Some('u')
                    && chars.len() >= i + 6
                    && chars[i + 2..i + 6].iter().all(char::is_ascii_hexdigit);
                if matches!(next, Some('n' | 't' | 'r' | 'f')) || unicode {
                    out.push('\\');
                } else if next == Some('\\') {
                    out.push_str("\\\\");
                    i += 1;
                } else {
                    out.push_str("\\\\");
                }
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04X}"));
                }
            }
        }
        i += 1;
    }
    out
}

/// Reads a value as Java does: `\uXXXX`, `\n`, `\t`, `\r`, `\f`, and a backslash
/// before anything else stands for that character.
pub fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    let mut high: Option<u16> = None;
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = chars.clone().take(4).collect();
                match u16::from_str_radix(&hex, 16) {
                    Ok(unit) if hex.len() == 4 => {
                        chars.nth(3);
                        match (high.take(), unit) {
                            (Some(h), 0xDC00..=0xDFFF) => {
                                out.extend(char::decode_utf16([h, unit]).flatten())
                            }
                            (_, 0xD800..=0xDBFF) => high = Some(unit),
                            (_, unit) => out.extend(char::from_u32(u32::from(unit))),
                        }
                    }
                    _ => out.push('u'),
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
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
    use super::{apply, escape, unescape};

    #[test]
    fn values_are_escaped_as_java_reads_them() {
        assert_eq!(escape("§aHi"), "\\u00A7aHi");
        assert_eq!(escape("C:\\games\\x"), "C:\\\\games\\\\x");
        assert_eq!(
            escape("one\\ntwo"),
            "one\\ntwo",
            "a typed \\n stays a second line"
        );
        assert_eq!(escape("a\nb=c"), "a\\nb=c", "a line break can't add a key");
        assert_eq!(escape("pass\\\\word"), "pass\\\\word");
        assert_eq!(escape("😀"), "\\uD83D\\uDE00");
        for (value, read) in [
            ("§aHi", "§aHi"),
            ("C:\\games\\x", "C:\\games\\x"),
            ("pass\\\\word", "pass\\word"),
            ("😀 ünïcödé", "😀 ünïcödé"),
            ("a=b:c #d", "a=b:c #d"),
        ] {
            assert_eq!(unescape(&escape(value)), read, "{value}");
        }
        assert!(escape("§ é").is_ascii());
    }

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

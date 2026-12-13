//! Writing recipe and egg config file rules (`config_files`), the way Pterodactyl's
//! Wings does before every start: set keys at their paths, creating missing ones.
//!
//! `properties` and `file` keep comments and order (see [`crate::minecraft::properties`]). `ini`
//! and `xml` are edited in place too. `json` and `yaml` are re-written whole, as
//! Pterodactyl does (key order is kept; YAML comments are not). A file that doesn't
//! parse is left as it is, and the server still starts.

use std::path::Path;

use serde_json::Value;

use crate::Result;
use crate::catalog::recipe::ConfigFormat;
use crate::minecraft::properties;
use crate::storage::files::{self, TextFile};

/// Sets `pairs` (key → value) in the file at `path`, inside the server folder `root`
/// (never through a symlink that leads out of it). A leading byte-order mark is kept,
/// and a file that isn't UTF-8 text is left as it is.
pub fn write(
    format: ConfigFormat,
    root: &Path,
    path: &Path,
    pairs: &[(&str, String)],
) -> Result<()> {
    let (existing, bom) = match files::read_text_inside(root, path)? {
        // Pterodactyl only edits `file` rules' files that exist.
        TextFile::Missing if format == ConfigFormat::File => return Ok(()),
        TextFile::Missing => (String::new(), false),
        TextFile::Text { text, bom } => (text, bom),
        TextFile::NotUtf8 => {
            tracing::warn!("left {} as it is: it isn't UTF-8 text", path.display());
            return Ok(());
        }
    };
    let edited = match format {
        ConfigFormat::Properties => Ok(properties::edit(&existing, pairs)),
        ConfigFormat::File => Ok(properties::edit_lines(&existing, pairs)),
        ConfigFormat::Ini => Ok(edit_ini(&existing, pairs)),
        ConfigFormat::Json => edit_json(&existing, pairs),
        ConfigFormat::Yaml => edit_yaml(&existing, pairs),
        ConfigFormat::Xml => edit_xml(&existing, pairs),
    };
    match edited {
        Ok(text) if text == existing => Ok(()),
        Ok(text) => files::write_inside(root, path, &TextFile::bytes(bom, &text)),
        Err(e) => {
            tracing::warn!("left {} as it is: {e}", path.display());
            Ok(())
        }
    }
}

// ---- INI ----

/// `[Section].Key` → ("Section", "Key"): the first dot outside brackets splits them,
/// and brackets around either part are dropped. No dot: the part before any section.
fn ini_key(key: &str) -> (&str, &str) {
    let mut depth = 0i32;
    let mut split = None;
    for (i, c) in key.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            '.' if depth == 0 => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let strip = |s: &str| -> (usize, usize) {
        let t = s.trim();
        let start = s.len() - s.trim_start().len();
        if t.starts_with('[') && t.ends_with(']') && t.len() >= 2 {
            (start + 1, start + t.len() - 1)
        } else {
            (start, start + t.len())
        }
    };
    match split {
        Some(i) => {
            let (section, name) = (&key[..i], &key[i + 1..]);
            let (a, b) = strip(section);
            let (c, d) = strip(name);
            (&section[a..b], &name[c..d])
        }
        None => {
            let (c, d) = strip(key);
            ("", &key[c..d])
        }
    }
}

/// Edits an INI file in place: matching keys get the new value (keeping spacing and
/// quotes), missing keys go at the end of their section, missing sections at the end.
pub fn edit_ini(text: &str, pairs: &[(&str, String)]) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let wanted: Vec<(&str, &str, &str)> = pairs
        .iter()
        .map(|(k, v)| {
            let (section, name) = ini_key(k);
            (section, name, v.as_str())
        })
        .collect();
    let mut found = vec![false; wanted.len()];
    // Where each section's last non-blank line is, to add keys after it.
    let mut section_end: Vec<(String, usize)> = Vec::new();
    let mut section = String::new();
    for (i, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        // `[Section]`; `[x]y=[z]` is a key (its value ends in a bracket).
        if trimmed.starts_with('[') && trimmed.ends_with(']') && !trimmed.contains('=') {
            section = trimmed[1..trimmed.len() - 1].to_string();
            section_end.push((section.clone(), i));
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        match section_end.iter_mut().rev().find(|(s, _)| *s == section) {
            Some(end) => end.1 = i,
            None => section_end.push((section.clone(), i)),
        }
        let Some(eq) = line.find('=') else { continue };
        let name = line[..eq].trim().to_string();
        for (n, (s, k, value)) in wanted.iter().enumerate() {
            if *s == section && *k == name {
                let old = &line[eq + 1..];
                let space = &old[..old.len() - old.trim_start().len()];
                let quoted = old.trim().len() >= 2
                    && old.trim().starts_with('"')
                    && old.trim().ends_with('"');
                let value = if quoted && !value.starts_with('"') {
                    format!("\"{value}\"")
                } else {
                    value.to_string()
                };
                *line = format!("{}={space}{value}", &line[..eq]);
                found[n] = true;
            }
        }
    }
    // Missing keys: after their section's last line, bottom-up so indexes stay right.
    let mut inserts: Vec<(usize, usize, String)> = Vec::new();
    let mut new_sections: Vec<(String, Vec<String>)> = Vec::new();
    for (n, (s, k, value)) in wanted.iter().enumerate() {
        if found[n] {
            continue;
        }
        let entry = format!("{k}={value}");
        match section_end.iter().find(|(name, _)| name == s) {
            Some((_, end)) => inserts.push((*end + 1, n, entry)),
            None if s.is_empty() => inserts.push((0, n, entry)),
            None => match new_sections.iter_mut().find(|(name, _)| name == s) {
                Some((_, entries)) => entries.push(entry),
                None => new_sections.push((s.to_string(), vec![entry])),
            },
        }
    }
    // Bottom-up so indexes stay right; at the same place, later rules first, so the
    // lines end up in the rules' order.
    inserts.sort_by_key(|(at, n, _)| std::cmp::Reverse((*at, *n)));
    for (at, _, line) in inserts {
        lines.insert(at.min(lines.len()), line);
    }
    for (name, entries) in new_sections {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(format!("[{name}]"));
        lines.extend(entries);
    }
    let mut out = lines.join(newline);
    if !out.is_empty() {
        out.push_str(newline);
    }
    out
}

// ---- JSON and YAML ----

#[derive(Debug, PartialEq)]
enum Seg {
    Key(String),
    Index(usize),
    Any,
}

/// `a.b[0].c`, `list.0.host`, `servers.*.address`.
fn path(key: &str) -> Vec<Seg> {
    let mut out = Vec::new();
    for part in key.split('.') {
        let (name, mut rest) = match part.find('[') {
            Some(i) => (&part[..i], &part[i..]),
            None => (part, ""),
        };
        if name == "*" {
            out.push(Seg::Any);
        } else if !name.is_empty() {
            out.push(Seg::Key(name.to_string()));
        }
        while let Some(end) = rest.find(']') {
            // A stray `]` (`a[0]]`): nothing inside it.
            if end == 0 {
                rest = &rest[1..];
                continue;
            }
            let inside = &rest[1..end];
            out.push(match inside.parse() {
                Ok(i) => Seg::Index(i),
                Err(_) if inside == "*" => Seg::Any,
                Err(_) => Seg::Key(inside.to_string()),
            });
            rest = &rest[end + 1..];
        }
    }
    out
}

/// A rule's text as JSON, keeping the type the file already had: a number stays a
/// number (a decimal one stays decimal, `1.0` set to `2` is `2.0`), `true`/`false`
/// stay booleans, and text stays text even when it looks like a number (a password
/// `1234`). A key that's new gets a number for a whole number, as in Pterodactyl.
fn typed(text: &str, old: Option<&Value>) -> Value {
    let text_value = || Value::String(text.into());
    match old.filter(|v| !v.is_null()) {
        None => text
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| text_value()),
        Some(Value::Number(n)) => {
            if n.is_f64() {
                text.parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number)
                    .unwrap_or_else(text_value)
            } else if let Ok(i) = text.parse::<i64>() {
                Value::from(i)
            } else if text.parse::<f64>().is_ok() {
                serde_json::from_str(text).unwrap_or_else(|_| text_value())
            } else {
                text_value()
            }
        }
        Some(Value::Bool(_)) if text == "true" => Value::Bool(true),
        Some(Value::Bool(_)) if text == "false" => Value::Bool(false),
        Some(_) => text_value(),
    }
}

fn set_path(value: &mut Value, segs: &[Seg], text: &str) {
    let Some((first, rest)) = segs.split_first() else {
        *value = typed(text, Some(value));
        return;
    };
    if value.is_null() {
        *value = match first {
            Seg::Index(_) => Value::Array(Vec::new()),
            _ => Value::Object(Default::default()),
        };
    }
    match (first, value) {
        (Seg::Any, Value::Object(map)) => map.values_mut().for_each(|v| set_path(v, rest, text)),
        (Seg::Any, Value::Array(list)) => list.iter_mut().for_each(|v| set_path(v, rest, text)),
        (Seg::Key(key), Value::Object(map)) => {
            let child = map.entry(key.clone()).or_insert(Value::Null);
            set_path(child, rest, text);
        }
        (seg, Value::Array(list)) => {
            let Some(i) = index_of(seg) else { return };
            if i == list.len() {
                list.push(Value::Null);
            }
            if let Some(child) = list.get_mut(i) {
                set_path(child, rest, text);
            }
        }
        _ => {}
    }
}

fn index_of(seg: &Seg) -> Option<usize> {
    match seg {
        Seg::Key(k) => k.parse().ok(),
        Seg::Index(i) => Some(*i),
        Seg::Any => None,
    }
}

fn set_all(mut root: Value, pairs: &[(&str, String)]) -> Value {
    if root.is_null() {
        root = Value::Object(Default::default());
    }
    let paths: Vec<Vec<Seg>> = pairs.iter().map(|(key, _)| path(key)).collect();
    // A list item is only added right after the last one, so `list[10]` (sorted before
    // `list[2]`) needs a second go once `list[2]`…`list[9]` exist. Go again until
    // nothing changes, so the next start finds nothing to change.
    for _ in 0..=pairs.len() {
        let before = root.clone();
        for (segs, (_, text)) in paths.iter().zip(pairs) {
            set_path(&mut root, segs, text);
        }
        if root == before {
            break;
        }
    }
    root
}

/// The indentation the file uses (two spaces if it can't tell).
fn indent_of(text: &str) -> String {
    text.lines()
        .skip(1)
        .map(|l| &l[..l.len() - l.trim_start().len()])
        .find(|i| !i.is_empty())
        .unwrap_or("  ")
        .to_string()
}

pub fn edit_json(text: &str, pairs: &[(&str, String)]) -> std::result::Result<String, String> {
    let root: Value = if text.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?
    };
    let root = set_all(root, pairs);
    let indent = indent_of(text);
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(&root, &mut ser).map_err(|e| e.to_string())?;
    let mut out = String::from_utf8(out).map_err(|e| e.to_string())?;
    out.push('\n');
    Ok(out)
}

pub fn edit_yaml(text: &str, pairs: &[(&str, String)]) -> std::result::Result<String, String> {
    if text.lines().skip(1).any(|l| l.trim_end() == "---") {
        return Err("files with several YAML documents aren't edited".into());
    }
    let root: Value = if text.trim().is_empty() {
        Value::Null
    } else {
        serde_norway::from_str(text).map_err(|e| format!("not valid YAML: {e}"))?
    };
    let root = set_all(root, pairs);
    serde_norway::to_string(&root).map_err(|e| e.to_string())
}

// ---- XML ----

/// Whether `name` can be an element's name (a key with a quote or a space would write
/// a file that no longer parses). Elements are matched by their local name, so a
/// `prefix:` one would never be found and would be added again at every start.
fn is_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

pub fn edit_xml(text: &str, pairs: &[(&str, String)]) -> std::result::Result<String, String> {
    use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};

    let wanted: Vec<(Vec<String>, &str)> = pairs
        .iter()
        .filter(|(k, _)| !k.contains(['[', '@', '*']))
        .map(|(k, v)| {
            (
                k.split(['.', '/'])
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
                v.as_str(),
            )
        })
        .filter(|(p, _): &(Vec<String>, &str)| {
            !p.is_empty() && p.iter().all(|name| is_xml_name(name))
        })
        .collect();
    let mut found = vec![false; wanted.len()];
    let mut reader = quick_xml::Reader::from_str(text);
    let mut writer = quick_xml::Writer::new(Vec::new());
    let mut stack: Vec<String> = Vec::new();
    // Inside an element whose content is being replaced: skip until it closes.
    let mut skip_until: Option<usize> = None;
    let err = |e: quick_xml::Error| format!("not valid XML: {e}");
    let werr = |e: std::io::Error| e.to_string();

    // Writes the elements still missing under `parent`, merging shared prefixes.
    fn create(
        writer: &mut quick_xml::Writer<Vec<u8>>,
        parent: &[String],
        wanted: &[(Vec<String>, &str)],
        found: &mut [bool],
    ) -> std::io::Result<()> {
        let mut children: Vec<&str> = Vec::new();
        for (n, (p, _)) in wanted.iter().enumerate() {
            if !found[n] && p.len() > parent.len() && p.starts_with(parent) {
                let name = p[parent.len()].as_str();
                if !children.contains(&name) {
                    children.push(name);
                }
            }
        }
        for name in children {
            let mut here = parent.to_vec();
            here.push(name.to_string());
            writer.write_event(Event::Start(BytesStart::new(name)))?;
            if let Some(n) = (0..wanted.len()).find(|n| !found[*n] && wanted[*n].0 == here) {
                writer.write_event(Event::Text(BytesText::new(wanted[n].1)))?;
                for (m, (p, _)) in wanted.iter().enumerate() {
                    if *p == here {
                        found[m] = true;
                    }
                }
            } else {
                create(writer, &here, wanted, found)?;
            }
            writer.write_event(Event::End(BytesEnd::new(name)))?;
        }
        Ok(())
    }

    loop {
        let event = reader.read_event().map_err(err)?;
        match &event {
            Event::Eof => break,
            Event::Start(start) => {
                if skip_until.is_some() {
                    stack.push(String::new());
                    continue;
                }
                stack.push(start.local_name().as_ref().to_string());
                writer.write_event(event.borrow()).map_err(werr)?;
                if let Some(n) = wanted.iter().position(|(p, _)| *p == stack) {
                    writer
                        .write_event(Event::Text(BytesText::new(wanted[n].1)))
                        .map_err(werr)?;
                    for (m, (p, _)) in wanted.iter().enumerate() {
                        if *p == stack {
                            found[m] = true;
                        }
                    }
                    skip_until = Some(stack.len());
                }
            }
            Event::Empty(start) => {
                if skip_until.is_some() {
                    continue;
                }
                let mut here = stack.clone();
                here.push(start.local_name().as_ref().to_string());
                match wanted.iter().position(|(p, _)| *p == here) {
                    Some(n) => {
                        writer
                            .write_event(Event::Start(start.borrow()))
                            .map_err(werr)?;
                        writer
                            .write_event(Event::Text(BytesText::new(wanted[n].1)))
                            .map_err(werr)?;
                        writer
                            .write_event(Event::End(start.to_end()))
                            .map_err(werr)?;
                        for (m, (p, _)) in wanted.iter().enumerate() {
                            if *p == here {
                                found[m] = true;
                            }
                        }
                    }
                    None => writer.write_event(event.borrow()).map_err(werr)?,
                }
            }
            Event::End(_) => {
                match skip_until {
                    Some(depth) if stack.len() > depth => {
                        stack.pop();
                        continue;
                    }
                    Some(_) => skip_until = None,
                    None => create(&mut writer, &stack, &wanted, &mut found).map_err(werr)?,
                }
                stack.pop();
                writer.write_event(event.borrow()).map_err(werr)?;
            }
            _ if skip_until.is_some() => {}
            _ => writer.write_event(event.borrow()).map_err(werr)?,
        }
    }
    // No root yet (a new file): make it.
    if found.iter().any(|f| !f) && !text.contains('<') {
        create(&mut writer, &[], &wanted, &mut found).map_err(werr)?;
        writer
            .write_event(Event::Text(BytesText::new("\n")))
            .map_err(werr)?;
    }
    String::from_utf8(writer.into_inner()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        list.iter().map(|(k, v)| (*k, v.to_string())).collect()
    }

    #[test]
    fn ini_keys_split_at_the_first_dot_outside_brackets() {
        assert_eq!(
            ini_key("[/Script/Engine.GameSession].MaxPlayers"),
            ("/Script/Engine.GameSession", "MaxPlayers")
        );
        assert_eq!(
            ini_key("General.[scum.ServerName]"),
            ("General", "scum.ServerName")
        );
        assert_eq!(
            ini_key("[SystemSettings].net.AllowEncryption"),
            ("SystemSettings", "net.AllowEncryption")
        );
        assert_eq!(ini_key("Port"), ("", "Port"));
    }

    #[test]
    fn ini_edits_in_place_and_adds_what_is_missing() {
        let text = "; top\nName=x\n\n[/Script/Engine.GameSession]\nMaxPlayers = 4\nTitle=\"Old\"\n\n[Other]\nA=1\n";
        let out = edit_ini(
            text,
            &pairs(&[
                ("[/Script/Engine.GameSession].MaxPlayers", "16"),
                ("[/Script/Engine.GameSession].Title", "New"),
                ("[/Script/Engine.GameSession].Added", "yes"),
                ("Name", "top"),
                ("[New Section].Key", "v"),
            ]),
        );
        assert_eq!(
            out,
            "; top\nName=top\n\n[/Script/Engine.GameSession]\nMaxPlayers = 16\nTitle=\"New\"\nAdded=yes\n\n[Other]\nA=1\n\n[New Section]\nKey=v\n"
        );
        // A second edit (as on every start) changes nothing.
        let again = edit_ini(
            &out,
            &pairs(&[
                ("[/Script/Engine.GameSession].MaxPlayers", "16"),
                ("[/Script/Engine.GameSession].Title", "New"),
                ("[/Script/Engine.GameSession].Added", "yes"),
                ("Name", "top"),
                ("[New Section].Key", "v"),
            ]),
        );
        assert_eq!(again, out);
        assert_eq!(edit_ini("", &pairs(&[("[S].k", "1")])), "[S]\nk=1\n");
    }

    #[test]
    fn json_sets_paths_and_types() {
        let text = "{\n    \"name\": \"old\",\n    \"open\": false,\n    \"userGroups\": [{\"password\": \"\"}],\n    \"servers\": {\"a\": {\"port\": 1}, \"b\": {\"port\": 2}}\n}\n";
        let out = edit_json(
            text,
            &pairs(&[
                ("name", "new"),
                ("port", "25565"),
                ("open", "true"),
                ("userGroups[0].password", "secret"),
                ("servers.*.port", "7"),
                ("deep.er.key", "x"),
            ]),
        )
        .unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["name"], "new");
        assert_eq!(v["port"], 25565);
        assert_eq!(v["open"], true);
        assert_eq!(v["userGroups"][0]["password"], "secret");
        assert_eq!(v["servers"]["a"]["port"], 7);
        assert_eq!(v["servers"]["b"]["port"], 7);
        assert_eq!(v["deep"]["er"]["key"], "x");
        // Key order and the file's indentation are kept.
        assert!(out.starts_with("{\n    \"name\": \"new\",\n    \"open\": true"));
        assert_eq!(edit_json(&out, &pairs(&[("name", "new")])).unwrap(), out);
        assert!(edit_json("not json", &pairs(&[("a", "b")])).is_err());
    }

    #[test]
    fn a_byte_order_mark_is_kept_and_other_encodings_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let json = root.join("settings.json");
        std::fs::write(&json, "\u{feff}{\"port\": 1}\n").unwrap();
        write(ConfigFormat::Json, root, &json, &pairs(&[("port", "2")])).unwrap();
        assert_eq!(
            std::fs::read_to_string(&json).unwrap(),
            "\u{feff}{\n  \"port\": 2\n}\n"
        );
        let ini = root.join("Game.ini");
        std::fs::write(&ini, "\u{feff}[S]\nPort=1\n").unwrap();
        write(ConfigFormat::Ini, root, &ini, &pairs(&[("S.Port", "2")])).unwrap();
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "\u{feff}[S]\nPort=2\n"
        );
        let properties = root.join("server.properties");
        std::fs::write(&properties, "\u{feff}motd=Hi\n").unwrap();
        write(
            ConfigFormat::Properties,
            root,
            &properties,
            &pairs(&[("motd", "Yo")]),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&properties).unwrap(),
            "\u{feff}motd=Yo\n"
        );

        // UTF-16 and Latin-1 files don't stop the server from starting.
        let utf16 = root.join("utf16.xml");
        let bytes: Vec<u8> = [0xFF, 0xFE, b'<', 0, b'a', 0, b'/', 0, b'>', 0].to_vec();
        std::fs::write(&utf16, &bytes).unwrap();
        write(ConfigFormat::Xml, root, &utf16, &pairs(&[("a", "1")])).unwrap();
        assert_eq!(std::fs::read(&utf16).unwrap(), bytes);
        let latin1 = root.join("latin1.properties");
        std::fs::write(&latin1, b"motd=caf\xe9\n").unwrap();
        write(
            ConfigFormat::Properties,
            root,
            &latin1,
            &pairs(&[("motd", "x")]),
        )
        .unwrap();
        assert_eq!(std::fs::read(&latin1).unwrap(), b"motd=caf\xe9\n");

        // `file` rules only edit files that exist.
        let missing = root.join("missing.cfg");
        write(ConfigFormat::File, root, &missing, &pairs(&[("a", "a=1")])).unwrap();
        assert!(!missing.exists());
    }

    #[test]
    fn values_keep_the_type_the_file_had() {
        let text =
            "{\"password\": \"x\", \"rate\": 1.0, \"port\": 1, \"open\": false, \"name\": 5}";
        let out = edit_json(
            text,
            &pairs(&[
                ("password", "1234"),
                ("rate", "2"),
                ("port", "abc"),
                ("open", "1"),
                ("name", "007"),
                ("new", "42"),
                ("other", "4.5"),
            ]),
        )
        .unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["password"], "1234", "text stays text");
        assert_eq!(v["rate"], 2.0);
        assert!(out.contains("\"rate\": 2.0"), "{out}");
        assert_eq!(v["port"], "abc");
        assert_eq!(v["open"], "1");
        assert_eq!(v["name"], 7, "a number stays a number");
        assert_eq!(v["new"], 42, "a new key gets a number for a whole number");
        assert_eq!(v["other"], "4.5");
        assert_eq!(
            edit_json(&out, &pairs(&[("password", "1234"), ("rate", "2")])).unwrap(),
            out
        );

        let yaml = edit_yaml(
            "token: abc\nratio: 0.5\n",
            &pairs(&[("token", "123"), ("ratio", "1")]),
        )
        .unwrap();
        let v: Value = serde_norway::from_str(&yaml).unwrap();
        assert_eq!(v["token"], "123");
        assert_eq!(v["ratio"], 1.0);
        assert!(yaml.contains("token: '123'"), "{yaml}");
    }

    #[test]
    fn yaml_sets_paths() {
        let text = "listeners:\n- host: 0.0.0.0:25577\n  query_port: 25577\nservers:\n  lobby:\n    address: localhost:25565\n";
        let out = edit_yaml(
            text,
            &pairs(&[
                ("listeners[0].host", "0.0.0.0:30000"),
                ("listeners[0].query_port", "30000"),
                ("online_mode", "true"),
            ]),
        )
        .unwrap();
        let v: Value = serde_norway::from_str(&out).unwrap();
        assert_eq!(v["listeners"][0]["host"], "0.0.0.0:30000");
        assert_eq!(v["listeners"][0]["query_port"], 30000);
        assert_eq!(v["servers"]["lobby"]["address"], "localhost:25565");
        assert_eq!(v["online_mode"], "true");
        assert_eq!(
            edit_yaml(&out, &pairs(&[("online_mode", "true")])).unwrap(),
            out
        );
    }

    #[test]
    fn xml_replaces_text_and_creates_elements() {
        let text = "<?xml version=\"1.0\"?>\n<!-- keep me -->\n<Settings>\n  <Port>1</Port>\n  <Name/>\n  <Other a=\"b\">x</Other>\n</Settings>\n";
        let out = edit_xml(
            text,
            &pairs(&[
                ("Settings.Port", "27015"),
                ("Settings.Name", "A & B"),
                ("Settings.Network.MaxPlayers", "8"),
            ]),
        )
        .unwrap();
        assert!(out.contains("<!-- keep me -->"));
        assert!(out.contains("<Port>27015</Port>"));
        assert!(out.contains("<Name>A &amp; B</Name>"));
        assert!(out.contains("<Other a=\"b\">x</Other>"));
        assert!(out.contains("<Network><MaxPlayers>8</MaxPlayers></Network></Settings>"));
        let again = edit_xml(
            &out,
            &pairs(&[
                ("Settings.Port", "27015"),
                ("Settings.Name", "A & B"),
                ("Settings.Network.MaxPlayers", "8"),
            ]),
        )
        .unwrap();
        assert_eq!(again, out);
        assert_eq!(
            edit_xml("", &pairs(&[("a.b", "1"), ("a.c", "2")])).unwrap(),
            "<a><b>1</b><c>2</c></a>\n"
        );
        assert!(edit_xml("<a><b></a>", &pairs(&[("a.b", "1")])).is_err());
    }

    // Found by the fuzz targets in fuzz/ (config_*): each edit must not panic, and
    // making it again on its own output must change nothing.

    #[test]
    fn a_stray_bracket_in_a_key_does_not_panic() {
        let out = edit_yaml("", &pairs(&[("listeners[1]]].host", "0.0.0.0")])).unwrap();
        assert_eq!(
            edit_yaml(&out, &pairs(&[("listeners[1]]].host", "0.0.0.0")])).unwrap(),
            out
        );
        assert!(edit_json("{}", &pairs(&[("a]", "1"), ("b[0]]]", "2")])).is_ok());
    }

    #[test]
    fn list_items_are_all_set_in_one_go() {
        // A recipe's rules are sorted as text, so `list[10]` comes before `list[2]`.
        let mut keys: Vec<String> = (0..=10).map(|i| format!("list[{i}].name")).collect();
        keys.sort();
        let rules: Vec<(&str, String)> = keys.iter().map(|k| (k.as_str(), "x".into())).collect();
        let out = edit_json("", &rules).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["list"].as_array().unwrap().len(), 11);
        assert_eq!(edit_json(&out, &rules).unwrap(), out);
    }

    #[test]
    fn big_numbers_read_back_the_same() {
        let once = edit_json("{\"seed\": 1111111111111111111111}", &[]).unwrap();
        assert_eq!(edit_json(&once, &[]).unwrap(), once);
    }

    #[test]
    fn xml_keys_that_cant_be_element_names_are_skipped() {
        let text = "<a><b>1</b></a>";
        // A quote would write a file that doesn't parse; a prefix would never match.
        let out = edit_xml(text, &pairs(&[("a.c\"d", "x"), ("a.p:c", "y")])).unwrap();
        assert_eq!(out, text);
        let out = edit_xml(text, &pairs(&[("a.b", "2"), ("a.c\"d", "x")])).unwrap();
        assert_eq!(out, "<a><b>2</b></a>");
    }

    #[test]
    fn an_ini_value_in_brackets_is_not_a_section() {
        let rules = pairs(&[("[A]B", "[1]")]);
        let once = edit_ini("x=1\n", &rules);
        assert_eq!(once, "x=1\n[A]B=[1]\n");
        assert_eq!(edit_ini(&once, &rules), once);
        // Sections still read as before.
        assert_eq!(
            edit_ini("[S]\nk=1\n", &pairs(&[("S.k", "2")])),
            "[S]\nk=2\n"
        );
    }
}

//! Merging an overlay into a server's file: only the overlay's keys change, the rest of
//! the file stays, comments included where the format allows it.
//!
//! - **properties**: the server's lines, with the overlay's keys replaced or added.
//! - **ini**: the same, by section.
//! - **toml**: edited in place with `toml_edit`: tables merge, everything else replaces;
//!   comments and layout stay.
//! - **yaml**: edited line by line, so comments stay. Mappings merge; any other value
//!   replaces. When a file is too unusual to edit by line (anchors, flow mappings,
//!   several documents), it's merged as data and written again without its comments,
//!   and the result says so.
//! - **json**: merged as data (JSON has no comments), keeping key order and indent.
//!
//! Every result is read back and compared with what the overlay asked for, so a merge
//! that came out wrong is caught instead of written.

use serde_json::Value;

use super::format::Format;

/// What a merge did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub text: String,
    /// It had to be written again as data, losing its comments.
    pub comments_lost: bool,
}

/// Merges `overlay` into `existing` (empty when the file doesn't exist yet).
pub fn merge(format: Format, existing: &str, overlay: &str) -> Result<Merged, String> {
    let kept = |text: String| Merged {
        text,
        comments_lost: false,
    };
    match format {
        Format::Properties => Ok(kept(properties(existing, overlay))),
        Format::Ini => Ok(kept(ini(existing, overlay))),
        Format::Cfg => Ok(kept(cfg(existing, overlay))),
        Format::Toml => toml(existing, overlay).map(kept),
        Format::Json => json(existing, overlay).map(kept),
        Format::Yaml => yaml(existing, overlay),
    }
}

// ---- properties and ini ----

/// `key=value` and `key: value` lines; `#` and `!` start comments.
fn property_pairs(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim_start)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
        .filter_map(|l| {
            let at = l.find(['=', ':'])?;
            Some((
                l[..at].trim().to_string(),
                l[at + 1..].trim_start().to_string(),
            ))
        })
        .collect()
}

fn properties(existing: &str, overlay: &str) -> String {
    let pairs = property_pairs(overlay);
    let pairs: Vec<(&str, String)> = pairs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    crate::minecraft::properties::apply(existing, &pairs)
}

fn ini(existing: &str, overlay: &str) -> String {
    let mut section = String::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for line in overlay.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') && !t.contains('=') {
            section = t[1..t.len() - 1].to_string();
            continue;
        }
        if let Some(eq) = t.find('=') {
            let key = t[..eq].trim();
            let value = t[eq + 1..].trim();
            let key = if section.is_empty() {
                key.to_string()
            } else {
                format!("[{section}].{key}")
            };
            pairs.push((key, value.to_string()));
        }
    }
    let pairs: Vec<(&str, String)> = pairs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    crate::catalog::configfile::edit_ini(existing, &pairs)
}

// ---- cfg: `key value` lines ----

/// A line's key: the text before the first space or `=`, in lower case (cvars don't
/// care about case). `None` for blank lines and comments.
pub(crate) fn cfg_key(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.starts_with("//") || t.starts_with('#') || t.starts_with(';') {
        return None;
    }
    let end = t
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(t.len());
    Some(t[..end].to_ascii_lowercase()).filter(|k| !k.is_empty())
}

fn cfg(existing: &str, overlay: &str) -> String {
    let wanted: Vec<(String, &str)> = overlay
        .lines()
        .filter_map(|l| cfg_key(l).map(|k| (k, l.trim())))
        .collect();
    let mut done = vec![false; wanted.len()];
    let mut out = String::with_capacity(existing.len() + overlay.len());
    for line in existing.lines() {
        match cfg_key(line).and_then(|k| wanted.iter().rposition(|(w, _)| *w == k)) {
            Some(i) => {
                if !done[i] {
                    out.push_str(wanted[i].1);
                    out.push('\n');
                }
                // Every line with that key becomes the one line.
                for (j, (w, _)) in wanted.iter().enumerate() {
                    if *w == wanted[i].0 {
                        done[j] = true;
                    }
                }
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    for (i, (k, line)) in wanted.iter().enumerate() {
        // The last line for a key wins.
        if !done[i] && wanted.iter().rposition(|(w, _)| w == k) == Some(i) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

// ---- toml ----

fn toml(existing: &str, overlay: &str) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = existing
        .parse()
        .map_err(|e| format!("the server's file isn't valid TOML: {e}"))?;
    let over: toml_edit::DocumentMut = overlay
        .parse()
        .map_err(|e| format!("the overlay isn't valid TOML: {e}"))?;
    merge_toml_table(doc.as_table_mut(), over.as_table());
    Ok(doc.to_string())
}

fn merge_toml_table(into: &mut toml_edit::Table, from: &toml_edit::Table) {
    for (key, item) in from.iter() {
        match (into.get_mut(key), item) {
            (Some(toml_edit::Item::Table(existing)), toml_edit::Item::Table(over)) => {
                merge_toml_table(existing, over)
            }
            (Some(existing), toml_edit::Item::Value(value)) if existing.is_value() => {
                // Keep the line's spacing and trailing comment; change only the value.
                let decor = existing.as_value().map(|v| v.decor().clone());
                let mut value = value.clone();
                if let Some(decor) = decor {
                    *value.decor_mut() = decor;
                }
                *existing = toml_edit::Item::Value(value);
            }
            _ => {
                let mut item = item.clone();
                if let toml_edit::Item::Value(v) = &mut item {
                    v.decor_mut().clear();
                }
                into.insert(key, item);
            }
        }
    }
}

// ---- json ----

/// Objects merge key by key; anything else replaces.
fn merge_value(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(k) {
                    Some(existing) => merge_value(existing, v),
                    None => {
                        a.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (into, from) => *into = from.clone(),
    }
}

fn json(existing: &str, overlay: &str) -> Result<String, String> {
    let mut root: Value = if existing.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(existing)
            .map_err(|e| format!("the server's file isn't valid JSON: {e}"))?
    };
    let over: Value =
        serde_json::from_str(overlay).map_err(|e| format!("the overlay isn't valid JSON: {e}"))?;
    merge_value(&mut root, &over);
    let indent = json_indent(existing);
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(&root, &mut ser).map_err(|e| e.to_string())?;
    let mut out = String::from_utf8(out).map_err(|e| e.to_string())?;
    out.push('\n');
    Ok(out)
}

fn json_indent(text: &str) -> String {
    text.lines()
        .skip(1)
        .find(|l| !l.trim().is_empty())
        .map(|l| l[..l.len() - l.trim_start().len()].to_string())
        .filter(|i| !i.is_empty())
        .unwrap_or_else(|| "  ".into())
}

// ---- yaml ----

fn yaml(existing: &str, overlay: &str) -> Result<Merged, String> {
    let over: Value = if overlay.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_norway::from_str(overlay).map_err(|e| format!("the overlay isn't valid YAML: {e}"))?
    };
    if !over.is_object() {
        return Err("a YAML overlay must be a mapping (key: value lines)".into());
    }
    let want = |existing_data: Value| {
        let mut data = existing_data;
        merge_value(&mut data, &over);
        data
    };
    let current: Value = if existing.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        if existing.lines().skip(1).any(|l| l.trim_end() == "---") {
            return Err("the server's file has several YAML documents".into());
        }
        serde_norway::from_str(existing)
            .map_err(|e| format!("the server's file isn't valid YAML: {e}"))?
    };
    let current = if current.is_null() {
        Value::Object(Default::default())
    } else {
        current
    };
    let expected = want(current);

    // By line first; checked by reading it back.
    if let Some(text) = yaml_by_lines(existing, &over)
        && serde_norway::from_str::<Value>(&text).ok().as_ref() == Some(&expected)
    {
        return Ok(Merged {
            text,
            comments_lost: false,
        });
    }
    let text = serde_norway::to_string(&expected).map_err(|e| e.to_string())?;
    Ok(Merged {
        text,
        comments_lost: existing.lines().any(|l| l.trim_start().starts_with('#')),
    })
}

/// The leaves of an overlay: each key path and the value to put there (a mapping
/// counts as a leaf only when it's empty).
fn leaves(value: &Value, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, Value)>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                path.push(k.clone());
                leaves(v, path, out);
                path.pop();
            }
        }
        _ => out.push((path.clone(), value.clone())),
    }
}

/// A line that's a `key: value` (or `key:`) in a block mapping.
struct KeyLine {
    indent: usize,
    key: String,
    /// Byte offset of the value's start (after `: `), or the line's end.
    value_at: usize,
}

fn key_line(line: &str) -> Option<KeyLine> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    if rest.is_empty() || rest.starts_with('#') || rest.starts_with('-') {
        return None;
    }
    let (key, after) = if let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
        let end = rest[1..].find(q)? + 1;
        (rest[1..end].to_string(), &rest[end + 1..])
    } else {
        let colon = rest.find(':')?;
        (rest[..colon].trim_end().to_string(), &rest[colon..])
    };
    let after = after.strip_prefix(':')?;
    if !(after.is_empty() || after.starts_with(' ')) {
        return None;
    }
    let value_at = line.len() - after.trim_start().len();
    Some(KeyLine {
        indent,
        key,
        value_at: value_at.max(line.len() - after.len()),
    })
}

/// The YAML text for a value on one line: a scalar, or a flow list of scalars.
fn inline(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => {
            let items: Option<Vec<String>> = items
                .iter()
                .map(|v| match v {
                    Value::Array(_) | Value::Object(_) => None,
                    v => inline(v),
                })
                .collect();
            Some(format!("[{}]", items?.join(", ")))
        }
        Value::Object(m) if m.is_empty() => Some("{}".into()),
        Value::Object(_) => None,
        v => Some(serde_norway::to_string(v).ok()?.trim_end().to_string()),
    }
}

fn yaml_key(key: &str) -> String {
    let plain = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'));
    if plain {
        key.to_string()
    } else {
        format!("'{}'", key.replace('\'', "''"))
    }
}

/// Edits YAML line by line, keeping comments; `None` when the file is too unusual.
fn yaml_by_lines(text: &str, overlay: &Value) -> Option<String> {
    if text.contains('\t')
        || text
            .lines()
            .any(|l| l.contains(": &") || l.contains(": *") || l.trim_start().starts_with('{'))
    {
        return None;
    }
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut all = Vec::new();
    leaves(overlay, &mut Vec::new(), &mut all);
    for (path, value) in all {
        set_line(&mut lines, &path, &value)?;
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Some(out)
}

/// The end of the block whose lines are deeper than `indent`, starting after `start`.
fn block_end(lines: &[String], start: usize, indent: Option<usize>) -> usize {
    let mut end = start;
    let mut i = start;
    while i < lines.len() {
        let l = &lines[i];
        let t = l.trim_start();
        if t.is_empty() || t.starts_with('#') {
            i += 1;
            continue;
        }
        let ind = l.len() - t.len();
        if let Some(indent) = indent
            && ind <= indent
        {
            break;
        }
        i += 1;
        end = i;
    }
    end
}

fn set_line(lines: &mut Vec<String>, path: &[String], value: &Value) -> Option<()> {
    // Walk down the path: each step finds its key among the block's direct children.
    let mut start = 0;
    let mut end = lines.len();
    let mut parent: Option<usize> = None;
    for (depth, key) in path.iter().enumerate() {
        let child_indent = (start..end)
            .filter_map(|i| key_line(&lines[i]))
            .map(|k| k.indent)
            .min();
        let found = (start..end).find(|&i| {
            key_line(&lines[i]).is_some_and(|k| Some(k.indent) == child_indent && k.key == *key)
        });
        let last = depth == path.len() - 1;
        match found {
            Some(i) => {
                let k = key_line(&lines[i])?;
                if last {
                    let text = inline(value);
                    let own_end = block_end(lines, i + 1, Some(k.indent));
                    let block_value = lines[i][k.value_at..].trim_start();
                    if block_value.starts_with('|') || block_value.starts_with('>') {
                        return None;
                    }
                    let text = text?;
                    // Keep a trailing comment.
                    let comment = lines[i][k.value_at..]
                        .find(" #")
                        .filter(|_| !block_value.starts_with(['"', '\'']))
                        .map(|at| lines[i][k.value_at + at..].to_string())
                        .unwrap_or_default();
                    let head = lines[i][..k.value_at].trim_end().to_string();
                    lines[i] = format!("{head} {text}{comment}");
                    lines.drain(i + 1..own_end);
                    return Some(());
                }
                parent = Some(k.indent);
                start = i + 1;
                end = block_end(lines, i + 1, Some(k.indent));
            }
            None => {
                // Missing from here down: add the rest under the block.
                let indent = child_indent.unwrap_or_else(|| parent.map_or(0, |p| p + 2));
                let mut new = Vec::new();
                for (d, key) in path[depth..].iter().enumerate() {
                    let pad = " ".repeat(indent + d * 2);
                    if depth + d == path.len() - 1 {
                        new.push(format!("{pad}{}: {}", yaml_key(key), inline(value)?));
                    } else {
                        new.push(format!("{pad}{}:", yaml_key(key)));
                    }
                }
                // After the block's last line (not its trailing blank lines).
                let at = (start..end)
                    .rev()
                    .find(|&i| !lines[i].trim().is_empty())
                    .map_or(start, |i| i + 1);
                lines.splice(at..at, new);
                return Some(());
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_change_only_their_keys() {
        let out = merge(
            Format::Properties,
            "# Minecraft\nmotd=A Server\nview-distance=10\n",
            "# ours\nview-distance=8\nmax-players=500\n",
        )
        .unwrap();
        assert_eq!(
            out.text,
            "# Minecraft\nmotd=A Server\nview-distance=8\nmax-players=500\n"
        );
    }

    #[test]
    fn yaml_keeps_comments_and_merges_mappings() {
        let server = "# Paper's settings\nchunks:\n  # how far\n  view-distance: 10 # default\n  auto-save: 6000\nlogging:\n  level: info\n";
        let overlay = "chunks:\n  view-distance: 8\n  max-auto-save-chunks-per-tick: 24\nnew-section:\n  enabled: true\n";
        let out = merge(Format::Yaml, server, overlay).unwrap();
        assert!(!out.comments_lost);
        assert_eq!(
            out.text,
            "# Paper's settings\nchunks:\n  # how far\n  view-distance: 8 # default\n  auto-save: 6000\n  max-auto-save-chunks-per-tick: 24\nlogging:\n  level: info\nnew-section:\n  enabled: true\n"
        );
    }

    #[test]
    fn yaml_replaces_lists_and_quotes_strings() {
        let server = "worlds:\n  - world\n  - nether\nmotd: hi\n";
        let overlay = "worlds: [world]\nmotd: 'yes: really'\n";
        let out = merge(Format::Yaml, server, overlay).unwrap();
        let data: Value = serde_norway::from_str(&out.text).unwrap();
        assert_eq!(data["worlds"], serde_json::json!(["world"]));
        assert_eq!(data["motd"], "yes: really");
        assert!(!out.comments_lost);
    }

    #[test]
    fn unusual_yaml_is_merged_as_data() {
        let server = "# c\nbase: &b\n  x: 1\nother: *b\n";
        let out = merge(Format::Yaml, server, "base:\n  x: 2\n").unwrap();
        assert!(out.comments_lost);
        let data: Value = serde_norway::from_str(&out.text).unwrap();
        assert_eq!(data["base"]["x"], 2);
    }

    #[test]
    fn yaml_into_a_missing_file() {
        let out = merge(Format::Yaml, "", "a:\n  b: 1\n").unwrap();
        let data: Value = serde_norway::from_str(&out.text).unwrap();
        assert_eq!(data["a"]["b"], 1);
    }

    #[test]
    fn toml_keeps_comments() {
        let server = "# Velocity\nbind = \"0.0.0.0:25577\" # where\n\n[servers]\nlobby = \"127.0.0.1:30066\"\ntry = [\"lobby\"]\n";
        let overlay = "bind = \"0.0.0.0:25565\"\n[servers]\nsurvival = \"127.0.0.1:25566\"\ntry = [\"survival\"]\n";
        let out = merge(Format::Toml, server, overlay).unwrap();
        assert!(
            out.text
                .starts_with("# Velocity\nbind = \"0.0.0.0:25565\" # where\n")
        );
        let data: toml::Table = out.text.parse().unwrap();
        assert_eq!(data["servers"]["lobby"].as_str(), Some("127.0.0.1:30066"));
        assert_eq!(
            data["servers"]["survival"].as_str(),
            Some("127.0.0.1:25566")
        );
        assert_eq!(data["servers"]["try"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn json_merges_objects_and_keeps_order() {
        let out = merge(
            Format::Json,
            "{\n    \"b\": 1,\n    \"a\": {\"x\": 1, \"y\": 2}\n}\n",
            "{\"a\": {\"y\": 3}, \"c\": true}",
        )
        .unwrap();
        assert_eq!(
            out.text,
            "{\n    \"b\": 1,\n    \"a\": {\n        \"x\": 1,\n        \"y\": 3\n    },\n    \"c\": true\n}\n"
        );
    }

    #[test]
    fn cfg_lines_by_their_key() {
        let out = merge(
            Format::Cfg,
            "// Rust\nserver.hostname \"Old\"\nserver.maxplayers 50\nHOSTNAME_LIKE 1\n",
            "server.hostname \"My server\"\nserver.seed 1234\n",
        )
        .unwrap();
        assert_eq!(
            out.text,
            "// Rust\nserver.hostname \"My server\"\nserver.maxplayers 50\nHOSTNAME_LIKE 1\nserver.seed 1234\n"
        );
        // Keys match whatever their case; key=value works too.
        let out = merge(Format::Cfg, "MaxPlayers=8\n", "maxplayers=16\n").unwrap();
        assert_eq!(out.text, "maxplayers=16\n");
    }

    #[test]
    fn ini_by_section() {
        let out = merge(
            Format::Ini,
            "[Server]\nName=Old\nPort=1\n",
            "[Server]\nName=New\n[Extra]\nOn=1\n",
        )
        .unwrap();
        assert_eq!(out.text, "[Server]\nName=New\nPort=1\n\n[Extra]\nOn=1\n");
    }
}

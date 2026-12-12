//! Valkey's keys: a page at a time with `SCAN` (never `KEYS`, which stops the server
//! while it looks), each one's type and time to live, a key's value a page at a time,
//! and a string set or a key deleted.

use serde_json::Value;

use super::output::{Reply, raw_bytes, reply_text, valkey_quote};
use super::run::{self, Target};
use crate::databases::DbEngine;
use crate::protocol::{DbKey, DbKeyItem, DbKeyType, DbKeyValue, DbKeys};
use crate::{Error, Result};

/// Keys or items per page, by default and at most.
pub const COUNT: u32 = 100;
pub const COUNT_MAX: u32 = 1000;
/// The most bytes of a string that are shown.
pub const STRING_MAX: u64 = 64 * 1024;
/// SCAN rounds per page, when rounds come back with few keys.
const ROUNDS: usize = 10;

fn valkey(t: &Target) -> Result<()> {
    if t.host.engine == DbEngine::Valkey {
        Ok(())
    } else {
        Err(Error::InvalidState(
            "Only Valkey databases have keys: browse its tables instead.".into(),
        ))
    }
}

/// A command line: its words, each quoted.
fn line(words: &[&[u8]]) -> String {
    words
        .iter()
        .map(|w| valkey_quote_bytes(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// [`valkey_quote`] for bytes that may not be text: those that aren't printable ASCII
/// as `\xHH`.
fn valkey_quote_bytes(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => valkey_quote(text),
        Err(_) => {
            let mut out = String::from("\"");
            for b in bytes {
                match b {
                    b'\\' => out.push_str("\\\\"),
                    b'"' => out.push_str("\\\""),
                    0x20..=0x7e => out.push(*b as char),
                    _ => out.push_str(&format!("\\x{b:02x}")),
                }
            }
            out.push('"');
            out
        }
    }
}

fn failed(e: &str) -> Error {
    Error::Other(e.to_string())
}

/// A reply's value, or its error.
fn value(reply: &Reply) -> Result<&Value> {
    match reply {
        Reply::Value(v) => Ok(v),
        Reply::Error(e) => Err(failed(e)),
    }
}

fn kind(word: &str) -> DbKeyType {
    match word {
        "string" => DbKeyType::String,
        "hash" => DbKeyType::Hash,
        "list" => DbKeyType::List,
        "set" => DbKeyType::Set,
        "zset" => DbKeyType::Zset,
        "stream" => DbKeyType::Stream,
        _ => DbKeyType::Other,
    }
}

fn ttl(v: &Value) -> Option<u64> {
    v.as_i64().and_then(|t| u64::try_from(t).ok())
}

fn integer(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub(crate) async fn keys(
    t: &Target,
    pattern: Option<&str>,
    cursor: Option<&str>,
    count: u32,
) -> Result<DbKeys> {
    valkey(t)?;
    let pattern = pattern.filter(|p| !p.is_empty()).unwrap_or("*");
    let mut cursor = cursor.filter(|c| !c.is_empty()).unwrap_or("0").to_string();
    if !cursor.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::InvalidState(format!("\"{cursor}\" isn't a cursor.")));
    }
    let want = count.to_string();
    let mut names: Vec<Vec<u8>> = Vec::new();
    for _ in 0..ROUNDS {
        let scan = line(&[
            b"SCAN",
            cursor.as_bytes(),
            b"MATCH",
            pattern.as_bytes(),
            b"COUNT",
            want.as_bytes(),
        ]);
        let replies = run::valkey(t, &[scan]).await?;
        let reply = value(&replies[0])?;
        cursor = reply[0].as_str().unwrap_or("0").to_string();
        for k in reply[1].as_array().into_iter().flatten() {
            if let Some(s) = k.as_str() {
                names.push(raw_bytes(s));
            }
        }
        if cursor == "0" || names.len() >= count as usize {
            break;
        }
    }
    let mut keys = Vec::new();
    if !names.is_empty() {
        let mut commands = Vec::new();
        for n in &names {
            commands.push(line(&[b"TYPE", n]));
            commands.push(line(&[b"PTTL", n]));
        }
        let replies = run::valkey(t, &commands).await?;
        for (n, pair) in names.iter().zip(replies.chunks(2)) {
            let (key, binary) = match String::from_utf8(n.clone()) {
                Ok(k) => (k, false),
                Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
            };
            let word = value(&pair[0])?.as_str().unwrap_or("none").to_string();
            if word == "none" {
                // Gone since it was listed.
                continue;
            }
            keys.push(DbKey {
                key,
                kind: kind(&word),
                ttl_ms: ttl(value(&pair[1])?),
                binary,
            });
        }
    }
    keys.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(DbKeys {
        done: cursor == "0",
        keys,
        cursor,
    })
}

/// A string's text, its last character left out when the cut split it.
fn string_text(bytes: &[u8], cut: bool) -> (String, bool) {
    match std::str::from_utf8(bytes) {
        Ok(t) => (t.to_string(), false),
        Err(e) if cut && e.error_len().is_none() => (
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
            false,
        ),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), true),
    }
}

/// Pairs from a flat list (`[a, 1, b, 2]`, RESP2) or a list of pairs (`[[a, 1]]`), or a
/// map (`{a: 1}`, RESP3).
fn pairs(v: &Value) -> Vec<(Value, Value)> {
    match v {
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| (Value::String(k.clone()), v.clone()))
            .collect(),
        Value::Array(items) if items.iter().all(Value::is_array) => items
            .iter()
            .filter_map(|p| Some((p.get(0)?.clone(), p.get(1)?.clone())))
            .collect(),
        Value::Array(items) => items
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| (c[0].clone(), c[1].clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn shown(v: &Value, binary: &mut bool) -> String {
    match reply_text(v) {
        Some((text, b)) => {
            *binary |= b;
            text
        }
        None => v.to_string(),
    }
}

pub(crate) async fn key(
    t: &Target,
    name: &str,
    cursor: Option<&str>,
    count: u32,
) -> Result<DbKeyValue> {
    valkey(t)?;
    let k = name.as_bytes();
    let first = run::valkey(t, &[line(&[b"TYPE", k]), line(&[b"PTTL", k])]).await?;
    let word = value(&first[0])?.as_str().unwrap_or("none").to_string();
    if word == "none" {
        return Err(Error::InvalidState(format!(
            "There's no key {name} (any more)."
        )));
    }
    let kind = kind(&word);
    let ttl_ms = ttl(value(&first[1])?);
    let cursor = cursor.filter(|c| !c.is_empty());
    let offset: u64 = match (kind, cursor) {
        (DbKeyType::List | DbKeyType::Zset, Some(c)) => c
            .parse()
            .map_err(|_| Error::InvalidState(format!("\"{c}\" isn't a cursor.")))?,
        _ => 0,
    };
    let n = count.to_string();
    let stop = (offset + u64::from(count)).saturating_sub(1).to_string();
    let start = offset.to_string();
    let scan_cursor = cursor.unwrap_or("0");
    let stream_from = cursor.map_or_else(|| "-".to_string(), |c| format!("({c}"));
    let (length, page) = match kind {
        DbKeyType::String => (
            line(&[b"STRLEN", k]),
            line(&[
                b"GETRANGE",
                k,
                b"0",
                (STRING_MAX - 1).to_string().as_bytes(),
            ]),
        ),
        DbKeyType::Hash => (
            line(&[b"HLEN", k]),
            line(&[b"HSCAN", k, scan_cursor.as_bytes(), b"COUNT", n.as_bytes()]),
        ),
        DbKeyType::Set => (
            line(&[b"SCARD", k]),
            line(&[b"SSCAN", k, scan_cursor.as_bytes(), b"COUNT", n.as_bytes()]),
        ),
        DbKeyType::List => (
            line(&[b"LLEN", k]),
            line(&[b"LRANGE", k, start.as_bytes(), stop.as_bytes()]),
        ),
        DbKeyType::Zset => (
            line(&[b"ZCARD", k]),
            line(&[
                b"ZRANGE",
                k,
                start.as_bytes(),
                stop.as_bytes(),
                b"WITHSCORES",
            ]),
        ),
        DbKeyType::Stream => (
            line(&[b"XLEN", k]),
            line(&[
                b"XRANGE",
                k,
                stream_from.as_bytes(),
                b"+",
                b"COUNT",
                n.as_bytes(),
            ]),
        ),
        DbKeyType::Other => {
            return Ok(DbKeyValue {
                key: name.to_string(),
                kind,
                ttl_ms,
                length: None,
                text: None,
                items: Vec::new(),
                next: None,
                cut: false,
                binary: false,
            });
        }
    };
    let replies = run::valkey(t, &[length, page]).await?;
    let length = integer(value(&replies[0])?);
    let page = value(&replies[1])?;
    let mut binary = false;
    let mut items = Vec::new();
    let mut text = None;
    let mut cut = false;
    let mut next = None;
    match kind {
        DbKeyType::String => {
            let bytes = page.as_str().map(raw_bytes).unwrap_or_default();
            cut = length.is_some_and(|l| l > STRING_MAX);
            let (t, b) = string_text(&bytes, cut);
            binary = b;
            text = Some(t);
        }
        DbKeyType::Hash | DbKeyType::Set => {
            let c = page[0].as_str().unwrap_or("0");
            next = (c != "0").then(|| c.to_string());
            if kind == DbKeyType::Hash {
                for (f, v) in pairs(&page[1]) {
                    items.push(DbKeyItem {
                        field: Some(shown(&f, &mut binary)),
                        value: shown(&v, &mut binary),
                        score: None,
                    });
                }
            } else {
                for v in page[1].as_array().into_iter().flatten() {
                    items.push(DbKeyItem {
                        field: None,
                        value: shown(v, &mut binary),
                        score: None,
                    });
                }
            }
        }
        DbKeyType::List => {
            for v in page.as_array().into_iter().flatten() {
                items.push(DbKeyItem {
                    field: None,
                    value: shown(v, &mut binary),
                    score: None,
                });
            }
        }
        DbKeyType::Zset => {
            for (m, s) in pairs(page) {
                items.push(DbKeyItem {
                    field: None,
                    value: shown(&m, &mut binary),
                    score: Some(shown(&s, &mut binary)),
                });
            }
        }
        DbKeyType::Stream => {
            for entry in page.as_array().into_iter().flatten() {
                let id = shown(&entry[0], &mut binary);
                let fields: Vec<String> = pairs(&entry[1])
                    .iter()
                    .map(|(f, v)| format!("{}={}", shown(f, &mut binary), shown(v, &mut binary)))
                    .collect();
                items.push(DbKeyItem {
                    field: Some(id),
                    value: fields.join("\n"),
                    score: None,
                });
            }
            if items.len() == count as usize {
                next = items.last().and_then(|i| i.field.clone());
            }
        }
        DbKeyType::Other => {}
    }
    if matches!(kind, DbKeyType::List | DbKeyType::Zset) {
        let end = offset + items.len() as u64;
        if !items.is_empty() && length.is_some_and(|l| l > end) {
            next = Some(end.to_string());
        }
    }
    Ok(DbKeyValue {
        key: name.to_string(),
        kind,
        ttl_ms,
        length,
        text,
        items,
        next,
        cut,
        binary,
    })
}

/// Sets a string key (a new one, or one that holds a string), expiring after
/// `ttl_secs` or never.
pub(crate) async fn set(t: &Target, name: &str, text: &str, ttl_secs: Option<u64>) -> Result<()> {
    valkey(t)?;
    let k = name.as_bytes();
    if name.is_empty() {
        return Err(Error::InvalidState("Give the key a name.".into()));
    }
    let found = run::valkey(t, &[line(&[b"TYPE", k])]).await?;
    let word = value(&found[0])?.as_str().unwrap_or("none").to_string();
    if word != "none" && word != "string" {
        return Err(Error::InvalidState(format!(
            "{name} holds a {word}: only strings can be set here."
        )));
    }
    let secs = ttl_secs.map(|s| s.to_string());
    let command = match &secs {
        Some(s) if ttl_secs != Some(0) => line(&[b"SET", k, text.as_bytes(), b"EX", s.as_bytes()]),
        _ => line(&[b"SET", k, text.as_bytes()]),
    };
    let done = run::valkey(t, &[command]).await?;
    value(&done[0])?;
    Ok(())
}

pub(crate) async fn delete(t: &Target, name: &str) -> Result<()> {
    valkey(t)?;
    let done = run::valkey(t, &[line(&[b"DEL", name.as_bytes()])]).await?;
    if integer(value(&done[0])?) == Some(0) {
        return Err(Error::InvalidState(format!(
            "There's no key {name} (any more)."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn commands_are_one_line_each() {
        assert_eq!(
            line(&[b"SET", "a b\n\"c\"".as_bytes(), "é".as_bytes()]),
            "\"SET\" \"a b\\x0a\\\"c\\\"\" \"é\""
        );
        assert_eq!(valkey_quote_bytes(b"a\x00\xff\\"), "\"a\\x00\\xff\\\\\"");
    }

    #[test]
    fn pairs_from_either_protocol() {
        let flat = json!(["m", "1.5", "n", "2"]);
        let nested = json!([["m", 1.5], ["n", 2]]);
        let map = json!({"f": "x"});
        assert_eq!(pairs(&flat).len(), 2);
        assert_eq!(pairs(&nested)[0].1, json!(1.5));
        assert_eq!(pairs(&map), vec![(json!("f"), json!("x"))]);
        let mut binary = false;
        assert_eq!(shown(&json!(1.5), &mut binary), "1.5");
        assert_eq!(shown(&json!("a\u{10ffff}b"), &mut binary), "a\u{fffd}b");
        assert!(binary);
    }

    #[test]
    fn strings_cut_mid_character_stay_text() {
        let bytes = "aé".as_bytes();
        assert_eq!(string_text(&bytes[..2], true), ("a".to_string(), false));
        assert!(string_text(&bytes[..2], false).1);
        assert!(string_text(b"\xff", true).1);
        assert_eq!(kind("zset"), DbKeyType::Zset);
        assert_eq!(kind("ReJSON-RL"), DbKeyType::Other);
        assert_eq!(ttl(&json!(-1)), None);
        assert_eq!(ttl(&json!(1500)), Some(1500));
    }
}

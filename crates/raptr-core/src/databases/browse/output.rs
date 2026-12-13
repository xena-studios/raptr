//! Reading what the engines' clients print, exactly:
//! - **MariaDB** and **MySQL**: `mariadb --xml` / `mysql --xml`, where NULL is `xsi:nil` (so it's never mistaken for
//!   the text `NULL`), text is escaped XML, and binary columns come as `0x…` hex
//!   (`--binary-as-hex`). A result set with no rows names no columns.
//! - **PostgreSQL**: `psql --csv`, with NULL printed as a random word no value holds, and
//!   a line of Raptr's own after each statement (with its row count) to tell where one
//!   result ends.
//! - **Valkey**: `valkey-cli --json`, a JSON value per reply line, errors as
//!   `error:"…"`. Its strings hold a value's bytes as they are, which may not be UTF-8:
//!   each byte that isn't is kept as a character of its own until it's read back
//!   ([`raw_bytes`]), so a key's name goes back exactly as it came.
//!
//! Output cut short (too long, or the query stopped) gives what came whole before the cut.

use crate::protocol::DbCellNote;

/// The most characters of one value that are shown; longer ones are cut.
pub const CELL_MAX: usize = 16 * 1024;

/// One result set as the client printed it: its columns and rows, each value's bytes
/// (`None`: NULL).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
}

/// A value as shown: text (bytes that aren't UTF-8 replaced), whether it had such bytes,
/// and whether it was cut at [`CELL_MAX`] characters.
pub fn cell(bytes: &[u8]) -> (String, bool, bool) {
    let (text, binary) = match std::str::from_utf8(bytes) {
        Ok(t) => (t.to_string(), false),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), true),
    };
    match text.char_indices().nth(CELL_MAX) {
        Some((cut_at, _)) => (text[..cut_at].to_string(), binary, true),
        None => (text, binary, false),
    }
}

/// Rows as the protocol has them, with notes on the cells that are bytes or cut, keeping
/// at most `max` rows (and whether there were more).
pub fn rows_of(
    set: &RawSet,
    max: usize,
    binary_columns: &[usize],
) -> (Vec<Vec<Option<String>>>, Vec<DbCellNote>, bool) {
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    for (r, raw) in set.rows.iter().take(max).enumerate() {
        let mut row = Vec::with_capacity(raw.len());
        for (c, value) in raw.iter().enumerate() {
            match value {
                None => row.push(None),
                Some(bytes) => {
                    let (text, binary, cut) = cell(bytes);
                    let binary = binary || binary_columns.contains(&c);
                    if binary || cut {
                        notes.push(DbCellNote {
                            row: u32::try_from(r).unwrap_or(u32::MAX),
                            column: u32::try_from(c).unwrap_or(u32::MAX),
                            binary,
                            cut,
                        });
                    }
                    row.push(Some(text));
                }
            }
        }
        rows.push(row);
    }
    (rows, notes, set.rows.len() > max)
}

// MariaDB ---------------------------------------------------------------------------

/// The result sets in `mariadb --xml` output, in order. One cut short keeps its whole
/// rows.
pub fn mariadb_xml(out: &[u8]) -> Vec<RawSet> {
    let mut sets: Vec<RawSet> = Vec::new();
    let mut row: Option<Vec<Option<Vec<u8>>>> = None;
    let mut names: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(lt) = find(out, i, b"<") {
        let Some(gt) = find(out, lt, b">") else { break };
        let tag = &out[lt + 1..gt];
        i = gt + 1;
        if tag.starts_with(b"resultset") {
            sets.push(RawSet::default());
        } else if tag == b"row" {
            row = Some(Vec::new());
            names.clear();
        } else if tag == b"/row" {
            if let (Some(r), Some(set)) = (row.take(), sets.last_mut()) {
                if set.columns.is_empty() && set.rows.is_empty() {
                    set.columns = std::mem::take(&mut names);
                }
                set.rows.push(r);
            }
        } else if tag.starts_with(b"field ") {
            let name = attribute(tag, b"name").unwrap_or_default();
            let value = if tag.ends_with(b"/") {
                // `<field name="x" xsi:nil="true" />`: NULL.
                None
            } else {
                let Some(end) = find(out, i, b"</field>") else {
                    break;
                };
                let text = unescape(&out[i..end]);
                i = end + b"</field>".len();
                Some(text)
            };
            if let Some(r) = &mut row {
                r.push(value);
                names.push(String::from_utf8_lossy(&name).into_owned());
            }
        }
    }
    sets
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// An attribute's value in a tag, unescaped.
fn attribute(tag: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    let mut key = name.to_vec();
    key.extend_from_slice(b"=\"");
    let start = find(tag, 0, &key)? + key.len();
    let end = find(tag, start, b"\"")?;
    Some(unescape(&tag[start..end]))
}

/// XML's escapes (`&lt;` `&gt;` `&amp;` `&quot;` `&apos;` `&#…;`) back to bytes.
pub fn unescape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'&'
            && let Some(semi) = text[i..].iter().take(12).position(|b| *b == b';')
        {
            let entity = &text[i + 1..i + semi];
            let named = match entity {
                b"lt" => Some(b'<'),
                b"gt" => Some(b'>'),
                b"amp" => Some(b'&'),
                b"quot" => Some(b'"'),
                b"apos" => Some(b'\''),
                _ => None,
            };
            if let Some(b) = named {
                out.push(b);
                i += semi + 1;
                continue;
            }
            let number = std::str::from_utf8(entity).ok().and_then(|e| {
                let n = e.strip_prefix('#')?;
                match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse().ok(),
                }
            });
            if let Some(c) = number.and_then(char::from_u32) {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                i += semi + 1;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

// PostgreSQL ------------------------------------------------------------------------

/// What `psql --csv` printed for each statement, split at Raptr's lines (`<mark> <rows>`):
/// the statement's result set (`None` when it returned none) and its row count. What
/// comes after the last line (a statement cut short) is left out.
pub fn psql_sections(out: &str, mark: &str, null: &str) -> Vec<(Option<RawSet>, u64)> {
    let mut sections = Vec::new();
    let mut from = 0;
    let line = format!("{mark} ");
    let mut search = 0;
    while let Some(found) = out[search..].find(&line) {
        let at = search + found;
        search = at + line.len();
        if at != 0 && !out[..at].ends_with('\n') {
            continue;
        }
        let end = out[at..].find('\n').map_or(out.len(), |e| at + e);
        let count = out[at + line.len()..end].trim().parse().unwrap_or(0);
        let body = &out[from..at];
        let set = (!body.trim().is_empty()).then(|| csv_set(body, null));
        sections.push((set, count));
        from = (end + 1).min(out.len());
        search = from;
    }
    sections
}

/// A CSV result: its header, then its rows. `null` is NULL.
pub fn csv_set(text: &str, null: &str) -> RawSet {
    let mut records = csv_records(text).into_iter();
    let columns = records
        .next()
        .map(|r| r.into_iter().map(|(v, _)| v).collect())
        .unwrap_or_default();
    let rows = records
        .map(|r| {
            r.into_iter()
                .map(|(v, quoted)| (quoted || v != null).then(|| v.into_bytes()))
                .collect()
        })
        .collect();
    RawSet { columns, rows }
}

/// CSV records (each field, and whether it was quoted), as psql writes them: `"` around
/// fields with a comma, quote or line break, `""` for a quote inside.
pub fn csv_records(text: &str) -> Vec<Vec<(String, bool)>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => {
                in_quotes = true;
                quoted = true;
            }
            ',' => record.push((std::mem::take(&mut field), std::mem::take(&mut quoted))),
            '\n' => {
                record.push((std::mem::take(&mut field), std::mem::take(&mut quoted)));
                records.push(std::mem::take(&mut record));
                any = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            c => field.push(c),
        }
    }
    if any && !in_quotes {
        record.push((field, quoted));
        records.push(record);
    }
    records
}

// Valkey ------------------------------------------------------------------------------

/// One reply of `valkey-cli --json`.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Value(serde_json::Value),
    Error(String),
}

/// Where the bytes that aren't UTF-8 go while a line is read as text: the last 256
/// characters of Unicode (private use, which no key or value is expected to hold).
const STRAY: u32 = 0x10_FF00;

/// A line's bytes as text, each byte that isn't part of UTF-8 kept as a character of
/// its own.
fn lossless(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        for b in chunk.invalid() {
            out.push(char::from_u32(STRAY + u32::from(*b)).expect("a private use character"));
        }
    }
    out
}

/// A string from a reply as the bytes Valkey holds.
pub fn raw_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        let n = c as u32;
        if n >= STRAY {
            out.push(u8::try_from(n - STRAY).unwrap_or(b'?'));
        } else {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    out
}

/// The replies, one per line.
pub fn valkey_replies(out: &[u8]) -> Vec<Reply> {
    out.split(|b| *b == b'\n')
        .map(lossless)
        .filter(|l| !l.trim().is_empty())
        .map(|line| match line.strip_prefix("error:") {
            Some(e) => Reply::Error(
                serde_json::from_str::<String>(e)
                    .map(|s| String::from_utf8_lossy(&raw_bytes(&s)).into_owned())
                    .unwrap_or_else(|_| e.to_string()),
            ),
            None => match serde_json::from_str(&line) {
                Ok(v) => Reply::Value(v),
                // Not JSON (a status line printed as is): the text.
                Err(_) => Reply::Value(serde_json::Value::String(line)),
            },
        })
        .collect()
}

/// A reply's string as text, and whether it had bytes that aren't text (shown
/// replaced).
pub fn reply_text(v: &serde_json::Value) -> Option<(String, bool)> {
    let s = match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Number(n) => return Some((n.to_string(), false)),
        _ => return None,
    };
    Some(match String::from_utf8(raw_bytes(s)) {
        Ok(t) => (t, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    })
}

/// `text` as one argument on a `valkey-cli` line: in `"…"`, with `\`, `"` and every
/// control character escaped, so a line is always exactly one command.
pub fn valkey_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARIADB: &[u8] = b"<?xml version=\"1.0\"?>\n\n<resultset statement=\"SELECT * FROM x\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  <row>\n\t<field name=\"id\">1</field>\n\
\t<field name=\"s\" xsi:nil=\"true\" />\n\t<field name=\"b\">0x00FF10</field>\n  </row>\n\n  <row>\n\
\t<field name=\"id\">2</field>\n\t<field name=\"s\">NULL</field>\n\t<field name=\"b\">x</field>\n  </row>\n\n\
  <row>\n\t<field name=\"id\">3</field>\n\t<field name=\"s\">a\tb\nc&lt;&amp;&gt;&quot;\\\xc3\xa9</field>\n\
\t<field name=\"b\"></field>\n  </row>\n</resultset>\n<?xml version=\"1.0\"?>\n\n<resultset statement=\"SELECT 1 FROM x WHERE 0\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"></resultset>\n<?xml version=\"1.0\"?>\n\n\
<resultset statement=\"SELECT 1 AS `a&quot;b&lt;`\" xmlns:xsi=\"x\">\n  <row>\n\t<field name=\"a&quot;b&lt;\">\xff\xfe</field>\n  </row>\n</resultset>\n";

    #[test]
    fn mariadb_null_is_never_the_text_null() {
        let sets = mariadb_xml(MARIADB);
        assert_eq!(sets.len(), 3);
        assert_eq!(sets[0].columns, ["id", "s", "b"]);
        let rows = &sets[0].rows;
        assert_eq!(rows[0][1], None);
        assert_eq!(rows[1][1].as_deref(), Some(&b"NULL"[..]));
        // Tabs, newlines, escapes and unicode, exactly.
        assert_eq!(
            String::from_utf8(rows[2][1].clone().unwrap()).unwrap(),
            "a\tb\nc<&>\"\\é"
        );
        // Empty is not NULL.
        assert_eq!(rows[2][2].as_deref(), Some(&b""[..]));
        // No rows: no columns either.
        assert_eq!(sets[1], RawSet::default());
        assert_eq!(sets[2].columns, ["a\"b<"]);
        let (shown, notes, more) = rows_of(&sets[2], 10, &[]);
        assert!(!more);
        assert!(notes[0].binary && !notes[0].cut);
        assert_eq!(shown[0][0].as_deref(), Some("\u{fffd}\u{fffd}"));
    }

    #[test]
    fn mariadb_output_cut_short_keeps_whole_rows() {
        let cut = &MARIADB[..MARIADB.len() / 3];
        let sets = mariadb_xml(cut);
        assert_eq!(sets.len(), 1);
        assert!(!sets[0].rows.is_empty());
        assert!(sets[0].rows.iter().all(|r| r.len() == 3));
    }

    #[test]
    fn xml_escapes() {
        assert_eq!(
            unescape(b"&lt;a&gt; &amp;amp; &#233; &#x41; &bogus; &"),
            "<a> &amp; é A &bogus; &".as_bytes()
        );
    }

    #[test]
    fn rows_are_capped_and_cells_cut() {
        let long = "é".repeat(CELL_MAX + 5);
        let set = RawSet {
            columns: vec!["a".into(), "b".into()],
            rows: vec![
                vec![Some(long.into_bytes()), None],
                vec![Some(b"x".to_vec()), Some(b"0x00".to_vec())],
                vec![None, None],
            ],
        };
        let (rows, notes, more) = rows_of(&set, 2, &[1]);
        assert!(more);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][0].as_ref().unwrap().chars().count(), CELL_MAX);
        assert_eq!(rows[0][1], None);
        assert_eq!(notes.len(), 2);
        assert!(notes[0].cut && !notes[0].binary && notes[0].row == 0);
        assert!(notes[1].binary && notes[1].row == 1 && notes[1].column == 1);
    }

    #[test]
    fn psql_csv_tells_null_from_empty_and_the_text_null() {
        let null = "N7f3a";
        let mark = "M9c2e";
        let out = format!(
            "{mark} 0\n{mark} 4\nid,s,b\n1,{null},{null}\n2,NULL,\\x00ff10\n3,\"a\tb\nc\"\"é,\",\\x78\n4,,{null}\n5,\"{null}\",x\n{mark} 5\na\n{mark} 0\n"
        );
        let sections = psql_sections(&out, mark, null);
        assert_eq!(sections.len(), 4);
        assert_eq!(sections[0], (None, 0));
        assert_eq!(sections[1], (None, 4));
        let (set, count) = &sections[2];
        assert_eq!(*count, 5);
        let set = set.as_ref().unwrap();
        assert_eq!(set.columns, ["id", "s", "b"]);
        let text = |r: usize, c: usize| {
            set.rows[r][c]
                .as_ref()
                .map(|b| String::from_utf8(b.clone()).unwrap())
        };
        assert_eq!(text(0, 1), None);
        assert_eq!(text(1, 1).as_deref(), Some("NULL"));
        assert_eq!(text(1, 2).as_deref(), Some("\\x00ff10"));
        assert_eq!(text(2, 1).as_deref(), Some("a\tb\nc\"é,"));
        assert_eq!(text(3, 1).as_deref(), Some(""));
        // A value that happens to be the NULL word, quoted, is text.
        assert_eq!(text(4, 1).as_deref(), Some(null));
        // No rows: still its columns.
        let empty = sections[3].0.as_ref().unwrap();
        assert_eq!(empty.columns, ["a"]);
        assert!(empty.rows.is_empty());
        // Cut short: only what's closed by a mark.
        let cut = &out[..out.find("3,").unwrap()];
        assert_eq!(psql_sections(cut, mark, null).len(), 2);
    }

    #[test]
    fn valkey_replies_keep_every_byte() {
        let mut out =
            b"\"OK\"\n[\"0\",[\"a\\u0000b\",\"h\"]]\n\"v\xff\\n1 \\\"q\\\" \xc3\xa9\"\n".to_vec();
        out.extend_from_slice(b"{\"f\":\"x\"}\nnull\n-1\n[[\"m\",1.5]]\n");
        out.extend_from_slice(
            b"error:\"NOPERM User ro has no permissions to run the 'set' command\"\n",
        );
        let replies = valkey_replies(&out);
        assert_eq!(replies.len(), 8);
        let Reply::Value(scan) = &replies[1] else {
            panic!()
        };
        assert_eq!(raw_bytes(scan[1][0].as_str().unwrap()), b"a\0b");
        let Reply::Value(v) = &replies[2] else {
            panic!()
        };
        assert_eq!(raw_bytes(v.as_str().unwrap()), b"v\xff\n1 \"q\" \xc3\xa9");
        assert_eq!(
            reply_text(v).unwrap(),
            ("v\u{fffd}\n1 \"q\" é".to_string(), true)
        );
        assert_eq!(replies[4], Reply::Value(serde_json::Value::Null));
        let Reply::Value(z) = &replies[6] else {
            panic!()
        };
        assert_eq!(reply_text(&z[0][1]).unwrap().0, "1.5");
        assert!(matches!(&replies[7], Reply::Error(e) if e.starts_with("NOPERM")));
        assert_eq!(raw_bytes("é🐉"), "é🐉".as_bytes());
        assert_eq!(
            valkey_quote("a\"b\\c\nd é\0"),
            "\"a\\\"b\\\\c\\x0ad é\\x00\""
        );
    }
}

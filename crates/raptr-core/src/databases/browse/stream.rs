//! A query's output read as the client prints it, never kept whole: `mariadb --xml` and
//! `psql --csv` are read a piece at a time ([`MariadbReader`], [`PsqlReader`]) into a
//! [`Collector`], which keeps at most a page of rows of each result (one more, to tell
//! there are more) and counts the rest. Memory stays bounded by the page, whatever the
//! query returns.
//!
//! A later page ([`PageAt`]) runs the statements again up to the one it's in, skips the
//! rows before it, keeps a page and asks the run to stop there ([`Stop::Enough`]): LIMIT
//! and OFFSET as the browser drives them, for any read-only SQL.

use super::output::{self, CELL_MAX, RawSet};

/// The most bytes of rows kept for one run, and the most a single value may take while
/// it's read: past them, rows are counted but not kept, or the run stops.
pub const KEEP_MAX: usize = 32 * 1024 * 1024;

/// Why a run stopped taking output before the client was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// A value too long to read ([`KEEP_MAX`]).
    TooMuch,
    /// The page asked for is there.
    Enough,
}

/// Which page of which result to keep: statement and result from 0, and the rows to skip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageAt {
    pub statement: usize,
    pub set: usize,
    pub offset: u64,
}

/// What to keep of a run's results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Keep {
    /// Rows of each result shown; one more is kept to tell there are more.
    pub rows: usize,
    /// Only this page of this result (none of the others').
    pub page: Option<PageAt>,
}

impl Keep {
    /// Everything up to `rows` rows of each result (Raptr's own queries).
    pub fn rows(rows: usize) -> Keep {
        Keep { rows, page: None }
    }
}

/// How much of one result came, beyond the rows kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// Rows the client printed for it (skipped, kept and left out).
    pub rows: u64,
    /// Rows skipped before the page.
    pub skipped: u64,
    /// It ended (so `rows` is all it had).
    pub complete: bool,
}

/// What a statement printed: its result sets (the rows kept) and how much of each came,
/// and the rows it changed (or returned).
#[derive(Debug, Clone, Default)]
pub(crate) struct StatementOut {
    pub sets: Vec<RawSet>,
    pub seen: Vec<Seen>,
    pub rows: Option<i64>,
}

/// Results as they come, kept as [`Keep`] says.
pub(crate) struct Collector {
    keep: Keep,
    pub statements: Vec<StatementOut>,
    current: StatementOut,
    pub connection: Option<u64>,
    bytes: usize,
    pub stop: Option<Stop>,
}

impl Collector {
    pub fn new(keep: Keep) -> Collector {
        Collector {
            keep,
            statements: Vec::new(),
            current: StatementOut::default(),
            connection: None,
            bytes: 0,
            stop: None,
        }
    }

    fn close_set(&mut self) {
        if let Some(seen) = self.current.seen.last_mut() {
            seen.complete = true;
        }
    }

    /// A new result of the current statement, with its columns.
    pub fn set(&mut self, columns: Vec<String>) {
        self.close_set();
        self.current.sets.push(RawSet {
            columns,
            rows: Vec::new(),
        });
        self.current.seen.push(Seen::default());
    }

    /// A row of the current result.
    pub fn row(&mut self, values: Vec<Option<Vec<u8>>>) {
        if self.current.sets.is_empty() {
            self.set(Vec::new());
        }
        let statement = self.statements.len();
        let set = self.current.sets.len() - 1;
        let seen = &mut self.current.seen[set];
        let index = seen.rows;
        seen.rows += 1;
        if let Some(page) = self.keep.page {
            if page.statement != statement || page.set != set {
                return;
            }
            if index < page.offset {
                seen.skipped += 1;
                return;
            }
        }
        let kept = &mut self.current.sets[set].rows;
        if kept.len() > self.keep.rows || self.bytes > KEEP_MAX {
            return;
        }
        let values: Vec<Option<Vec<u8>>> = values.into_iter().map(|v| v.map(trimmed)).collect();
        self.bytes += values
            .iter()
            .map(|v| v.as_ref().map_or(0, Vec::len) + 8)
            .sum::<usize>();
        kept.push(values);
        if self.keep.page.is_some() && kept.len() > self.keep.rows {
            self.stop = Some(Stop::Enough);
        }
    }

    /// The statements that ended, and with `partial` the one under way when the run
    /// stopped (a page that was there before its statement ended).
    pub fn into_statements(mut self, partial: bool) -> Vec<StatementOut> {
        if partial && !self.current.sets.is_empty() {
            self.statements.push(self.current);
        }
        self.statements
    }

    /// The current statement ended, having changed (or returned) `rows` rows.
    pub fn end(&mut self, rows: Option<i64>) {
        self.close_set();
        let mut done = std::mem::take(&mut self.current);
        done.rows = rows;
        self.statements.push(done);
        // Past the page's statement nothing more is needed.
        if self
            .keep
            .page
            .is_some_and(|p| self.statements.len() > p.statement)
        {
            self.stop.get_or_insert(Stop::Enough);
        }
    }
}

/// A value kept no longer than what can be shown: [`CELL_MAX`] characters and a few
/// more (so it still reads as cut), ending where a character does.
fn trimmed(mut value: Vec<u8>) -> Vec<u8> {
    let most = CELL_MAX * 4 + 8;
    if value.len() <= most {
        return value;
    }
    value.truncate(most);
    if let Err(e) = std::str::from_utf8(&value)
        && e.error_len().is_none()
    {
        // A character cut in two at the end.
        value.truncate(e.valid_up_to());
    }
    value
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

// MariaDB ---------------------------------------------------------------------------

/// A row's values (`None`: NULL).
type Row = Vec<Option<Vec<u8>>>;

/// `mariadb --xml` read as it comes. Raptr's run prints the connection's id first, then
/// after each statement a mark (`SELECT '<mark>' AS raptr_mark, ROW_COUNT()`).
pub(crate) struct MariadbReader {
    mark: Vec<u8>,
    buf: Vec<u8>,
    /// Where to look on from for what's awaited (so a long value isn't searched again).
    from: usize,
    sets: usize,
    row: Option<(Vec<String>, Row)>,
    /// In a result with no row yet; in a mark's result.
    fresh: bool,
    in_mark: bool,
}

impl MariadbReader {
    pub fn new(mark: &str) -> MariadbReader {
        MariadbReader {
            mark: mark.as_bytes().to_vec(),
            buf: Vec::new(),
            from: 0,
            sets: 0,
            row: None,
            fresh: false,
            in_mark: false,
        }
    }

    /// Reads `data`, telling `c` what came whole.
    pub fn feed(&mut self, data: &[u8], c: &mut Collector) {
        self.buf.extend_from_slice(data);
        let mut i = 0;
        loop {
            let Some(lt) = find(&self.buf, i, b"<") else {
                i = self.buf.len();
                break;
            };
            let Some(gt) = find(&self.buf, lt, b">") else {
                i = lt;
                break;
            };
            let tag = self.buf[lt + 1..gt].to_vec();
            let mut next = gt + 1;
            if tag.starts_with(b"field ") && !tag.ends_with(b"/") {
                let Some(end) = find(&self.buf, self.from.max(next), b"</field>") else {
                    // The rest of the value is still to come.
                    self.from = self.buf.len().saturating_sub(7).max(next);
                    i = lt;
                    break;
                };
                let value = output::unescape(&self.buf[next..end]);
                next = end + b"</field>".len();
                self.field(&tag, Some(value));
            } else if tag.starts_with(b"field ") {
                // `<field name="x" xsi:nil="true" />`: NULL.
                self.field(&tag, None);
            } else {
                self.tag(&tag, c);
            }
            self.from = 0;
            i = next;
        }
        self.buf.drain(..i);
        self.from = self.from.saturating_sub(i);
        if self.buf.len() > KEEP_MAX {
            c.stop.get_or_insert(Stop::TooMuch);
        }
    }

    fn field(&mut self, tag: &[u8], value: Option<Vec<u8>>) {
        let name = attribute(tag, b"name").unwrap_or_default();
        if let Some((names, values)) = &mut self.row {
            names.push(String::from_utf8_lossy(&name).into_owned());
            values.push(value);
        }
    }

    fn tag(&mut self, tag: &[u8], c: &mut Collector) {
        if tag.starts_with(b"resultset") {
            self.sets += 1;
            self.fresh = true;
            self.in_mark = false;
        } else if tag == b"row" {
            self.row = Some((Vec::new(), Vec::new()));
        } else if tag == b"/row" {
            let Some((names, values)) = self.row.take() else {
                return;
            };
            if self.sets == 1 {
                // The connection's id.
                c.connection = values
                    .first()
                    .cloned()
                    .flatten()
                    .and_then(|b| String::from_utf8(b).ok()?.parse().ok());
                return;
            }
            if self.fresh {
                self.fresh = false;
                let mark = names.first().is_some_and(|n| n == "raptr_mark")
                    && values.first().cloned().flatten().as_deref() == Some(&self.mark[..]);
                if mark {
                    self.in_mark = true;
                    let rows = values
                        .get(1)
                        .cloned()
                        .flatten()
                        .and_then(|b| String::from_utf8(b).ok()?.parse().ok());
                    c.end(rows);
                    return;
                }
                c.set(names);
            }
            if !self.in_mark {
                c.row(values);
            }
        } else if tag == b"/resultset" {
            // A result with no rows names no columns.
            if self.fresh && self.sets > 1 {
                c.set(Vec::new());
            }
            self.fresh = false;
            self.in_mark = false;
        }
    }
}

/// An attribute's value in a tag, unescaped.
fn attribute(tag: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    let mut key = name.to_vec();
    key.extend_from_slice(b"=\"");
    let start = find(tag, 0, &key)? + key.len();
    let end = find(tag, start, b"\"")?;
    Some(output::unescape(&tag[start..end]))
}

// PostgreSQL ------------------------------------------------------------------------

/// `psql --csv` read as it comes, a record at a time. Raptr's run prints the backend's
/// pid first, then after each statement a line `<mark> <rows>`; NULL is `null`.
pub(crate) struct PsqlReader {
    mark: Vec<u8>,
    null: String,
    buf: Vec<u8>,
    /// How far the current record was looked through, and whether that's in quotes.
    scanned: usize,
    in_quotes: bool,
    sections: usize,
    /// The current section has its header.
    header: bool,
}

impl PsqlReader {
    pub fn new(mark: &str, null: &str) -> PsqlReader {
        let mut line = mark.as_bytes().to_vec();
        line.push(b' ');
        PsqlReader {
            mark: line,
            null: null.to_string(),
            buf: Vec::new(),
            scanned: 0,
            in_quotes: false,
            sections: 0,
            header: false,
        }
    }

    pub fn feed(&mut self, data: &[u8], c: &mut Collector) {
        self.buf.extend_from_slice(data);
        let mut start = 0;
        let mut i = self.scanned;
        while i < self.buf.len() {
            let b = self.buf[i];
            if b == b'"' {
                self.in_quotes = !self.in_quotes;
            } else if b == b'\n' && !self.in_quotes {
                let record = self.buf[start..i].to_vec();
                self.record(&record, c);
                start = i + 1;
            }
            i += 1;
        }
        self.buf.drain(..start);
        self.scanned = self.buf.len();
        if self.buf.len() > KEEP_MAX {
            c.stop.get_or_insert(Stop::TooMuch);
        }
    }

    fn record(&mut self, record: &[u8], c: &mut Collector) {
        if let Some(rest) = record.strip_prefix(&self.mark[..]) {
            let rows = String::from_utf8_lossy(rest).trim().parse().ok();
            if self.sections > 0 {
                c.end(rows);
            }
            self.sections += 1;
            self.header = false;
            return;
        }
        let text = String::from_utf8_lossy(record);
        let fields = output::csv_records(&text)
            .into_iter()
            .next()
            .unwrap_or_default();
        if !self.header {
            self.header = true;
            if self.sections > 0 {
                c.set(fields.into_iter().map(|(v, _)| v).collect());
            }
            return;
        }
        let values: Vec<Option<Vec<u8>>> = fields
            .into_iter()
            .map(|(v, quoted)| (quoted || v != self.null).then(|| v.into_bytes()))
            .collect();
        if self.sections == 0 {
            // The backend's pid.
            c.connection = values
                .first()
                .cloned()
                .flatten()
                .and_then(|b| String::from_utf8(b).ok()?.trim().parse().ok());
            return;
        }
        c.row(values);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `out` in pieces of `size` bytes.
    fn mariadb(out: &str, keep: Keep, size: usize) -> Collector {
        let mut c = Collector::new(keep);
        let mut r = MariadbReader::new("m");
        for piece in out.as_bytes().chunks(size) {
            r.feed(piece, &mut c);
        }
        c
    }

    fn xml_row(fields: &[(&str, Option<&str>)]) -> String {
        let mut s = String::from("<row>\n");
        for (name, value) in fields {
            match value {
                Some(v) => s.push_str(&format!("\t<field name=\"{name}\">{v}</field>\n")),
                None => s.push_str(&format!("\t<field name=\"{name}\" xsi:nil=\"true\" />\n")),
            }
        }
        s.push_str("</row>\n");
        s
    }

    fn xml_set(rows: &[String]) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<resultset statement=\"SELECT &lt;x&gt;\" xmlns:xsi=\"x\">\n{}</resultset>\n",
            rows.concat()
        )
    }

    fn xml_mark(rows: i64) -> String {
        xml_set(&[xml_row(&[
            ("raptr_mark", Some("m")),
            ("raptr_rows", Some(&rows.to_string())),
        ])])
    }

    fn sample(n: usize) -> String {
        let rows: Vec<String> = (0..n)
            .map(|i| {
                let v = i.to_string();
                xml_row(&[
                    ("id", Some(&v)),
                    ("note", if i % 2 == 0 { None } else { Some("a&amp;b") }),
                ])
            })
            .collect();
        format!(
            "{}{}{}{}{}",
            xml_set(&[xml_row(&[("raptr_connection", Some("42"))])]),
            xml_set(&rows),
            xml_mark(-1),
            xml_set(&[]),
            xml_mark(0),
        )
    }

    #[test]
    fn mariadb_output_is_read_a_piece_at_a_time() {
        let out = sample(10);
        for size in [1, 7, 64, 100_000] {
            let c = mariadb(&out, Keep::rows(4), size);
            assert_eq!(c.connection, Some(42), "{size}");
            assert_eq!(c.statements.len(), 2);
            let s = &c.statements[0];
            assert_eq!(s.rows, Some(-1));
            assert_eq!(s.sets[0].columns, ["id", "note"]);
            // A page and one more kept; every row counted.
            assert_eq!(s.sets[0].rows.len(), 5);
            assert_eq!(s.sets[0].rows[0], vec![Some(b"0".to_vec()), None]);
            assert_eq!(s.sets[0].rows[1][1].as_deref(), Some(&b"a&b"[..]));
            assert_eq!(
                s.seen[0],
                Seen {
                    rows: 10,
                    skipped: 0,
                    complete: true
                }
            );
            // An empty result names no columns.
            assert_eq!(c.statements[1].sets.len(), 1);
            assert!(c.statements[1].sets[0].columns.is_empty());
            assert_eq!(c.stop, None);
        }
    }

    #[test]
    fn a_later_page_skips_to_its_rows_and_stops_there() {
        let out = sample(10);
        let page = Keep {
            rows: 3,
            page: Some(PageAt {
                statement: 0,
                set: 0,
                offset: 4,
            }),
        };
        let c = mariadb(&out, page, 13);
        assert_eq!(c.stop, Some(Stop::Enough));
        let s = c
            .statements
            .first()
            .cloned()
            .unwrap_or_else(|| c.current.clone());
        let ids: Vec<_> = s.sets[0]
            .rows
            .iter()
            .map(|r| r[0].clone().unwrap())
            .collect();
        assert_eq!(
            ids,
            [b"4".to_vec(), b"5".to_vec(), b"6".to_vec(), b"7".to_vec()]
        );
        assert_eq!(s.seen[0].skipped, 4);
        // The last page: what's left, to the end.
        let page = Keep {
            rows: 3,
            page: Some(PageAt {
                statement: 0,
                set: 0,
                offset: 8,
            }),
        };
        let c = mariadb(&out, page, 5);
        let s = &c.statements[0];
        assert_eq!(s.sets[0].rows.len(), 2);
        assert_eq!(
            s.seen[0],
            Seen {
                rows: 10,
                skipped: 8,
                complete: true
            }
        );
        // Stopped once its statement ended.
        assert_eq!(c.stop, Some(Stop::Enough));
        // Another statement's rows aren't kept.
        let page = Keep {
            rows: 3,
            page: Some(PageAt {
                statement: 1,
                set: 0,
                offset: 0,
            }),
        };
        let c = mariadb(&out, page, 5);
        assert!(c.statements[0].sets[0].rows.is_empty());
    }

    #[test]
    fn long_values_are_kept_short_and_huge_ones_stop_the_run() {
        let long = "é".repeat(CELL_MAX * 3);
        let out = format!(
            "{}{}{}",
            xml_set(&[xml_row(&[("raptr_connection", Some("1"))])]),
            xml_set(&[xml_row(&[("v", Some(&long))])]),
            xml_mark(1)
        );
        let c = mariadb(&out, Keep::rows(10), 4096);
        let v = c.statements[0].sets[0].rows[0][0].clone().unwrap();
        assert!(v.len() <= CELL_MAX * 4 + 8);
        let (text, binary, cut) = output::cell(&v);
        assert!(cut && !binary);
        assert_eq!(text.chars().count(), CELL_MAX);
        let mut c = Collector::new(Keep::rows(10));
        let mut r = MariadbReader::new("m");
        r.feed(b"<resultset><row><field name=\"v\">", &mut c);
        let chunk = vec![b'x'; 1024 * 1024];
        for _ in 0..33 {
            r.feed(&chunk, &mut c);
        }
        assert_eq!(c.stop, Some(Stop::TooMuch));
    }

    fn psql(out: &str, keep: Keep, size: usize) -> Collector {
        let mut c = Collector::new(keep);
        let mut r = PsqlReader::new("m", "N");
        for piece in out.as_bytes().chunks(size) {
            r.feed(piece, &mut c);
        }
        c
    }

    #[test]
    fn psql_output_is_read_a_record_at_a_time() {
        let out = "raptr_backend\n4242\nm 1\n\
                   a,b\n1,N\n2,\"line\nbreak, \"\"q\"\"\"\n3,\"N\"\nm 3\n\
                   m 0\n\
                   x\nm 0\n";
        for size in [1, 3, 1000] {
            let c = psql(out, Keep::rows(2), size);
            assert_eq!(c.connection, Some(4242), "{size}");
            assert_eq!(c.statements.len(), 3);
            let s = &c.statements[0];
            assert_eq!(s.rows, Some(3));
            assert_eq!(s.sets[0].columns, ["a", "b"]);
            assert_eq!(s.sets[0].rows.len(), 3);
            assert_eq!(s.sets[0].rows[0], vec![Some(b"1".to_vec()), None]);
            assert_eq!(
                s.sets[0].rows[1][1].as_deref(),
                Some(&b"line\nbreak, \"q\""[..])
            );
            // Quoted, the null word is text.
            assert_eq!(s.sets[0].rows[2][1].as_deref(), Some(&b"N"[..]));
            assert_eq!(s.seen[0].rows, 3);
            // No result; a result with no rows.
            assert!(c.statements[1].sets.is_empty());
            assert_eq!(c.statements[2].sets[0].columns, ["x"]);
            assert!(c.statements[2].sets[0].rows.is_empty());
        }
        let page = Keep {
            rows: 1,
            page: Some(PageAt {
                statement: 0,
                set: 0,
                offset: 1,
            }),
        };
        let c = psql(out, page, 2);
        assert_eq!(c.stop, Some(Stop::Enough));
    }
}

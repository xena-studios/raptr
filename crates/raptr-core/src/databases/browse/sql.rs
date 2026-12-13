//! SQL text as the browser sees it: split into statements (strings, quoted names and
//! comments understood the way each engine reads them), checked before it's run, and the
//! values and names Raptr writes into its own SQL, quoted.
//!
//! The checks are for clear messages, not what keeps a query in bounds: they read SQL
//! as Raptr does, which an engine or its client can read differently (settings like
//! `NO_BACKSLASH_ESCAPES` or `standard_conforming_strings` change where strings end).
//! What keeps it in bounds is how it runs (see `run`): the client as `nobody`, never
//! reading PostgreSQL's SQL as a script, and read-only queries as the read-only user.
//!
//! MariaDB's `DELIMITER` lines are understood as its client reads them: a line that
//! starts a statement with `DELIMITER <text>` sets what ends the statements after it
//! (`//`, `$$`), so procedures, functions and triggers with `;` inside can be run. They
//! never reach the client as written: `run` sends each statement with a delimiter of its
//! own. PostgreSQL's dollar-quoted bodies (`$$ … $$`, `$tag$ … $tag$`) are one string.
//!
//! The checks:
//! - Never the client's own commands (`\…`, MariaDB's `use`, `connect`, `source`…): the
//!   SQL goes through the engine's client in its container, and those reach outside the
//!   database (files, other connections).
//! - Never `COPY … FROM STDIN / TO STDOUT`, which would read the rest of the input.
//! - Read-only: nothing that ends the read-only transaction it runs in or changes how
//!   the next one starts. The engine refuses every change inside it; this keeps it from
//!   being left.

use crate::databases::DbEngine;

/// One statement, without its `;`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub text: String,
    /// Its words outside strings, quoted names and comments, in capitals.
    pub words: Vec<String>,
    /// A `\` outside strings and comments (a client command).
    pub backslash: bool,
    /// A MariaDB comment that's run (`/*! … */`).
    pub run_comment: bool,
}

/// Whether the engine's client runs what's in `/*! … */` comments as SQL (MariaDB's and
/// MySQL's).
pub fn runs_comments(engine: DbEngine) -> bool {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => true,
        // MongoDB has no SQL: its finds are JSON.
        DbEngine::Postgres | DbEngine::Valkey | DbEngine::Mongodb => false,
    }
}

/// Whether the engine's client takes `DELIMITER` lines (MariaDB's and MySQL's).
pub fn has_delimiter_lines(engine: DbEngine) -> bool {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => true,
        // MongoDB has no SQL: its finds are JSON.
        DbEngine::Postgres | DbEngine::Valkey | DbEngine::Mongodb => false,
    }
}

/// The most characters a `DELIMITER` may set.
const DELIMITER_MAX: usize = 16;

/// A `DELIMITER` line starting at `at` (the start of a line, with no statement begun):
/// the delimiter it sets and where the line ends, or `None` when it isn't one. An error
/// for one the client would refuse.
fn delimiter_line(chars: &[char], at: usize) -> Option<Result<(String, usize), String>> {
    let mut i = at;
    while i < chars.len() && matches!(chars[i], ' ' | '\t') {
        i += 1;
    }
    let word: String = chars[i..].iter().take(9).collect();
    if !word.eq_ignore_ascii_case("delimiter")
        || !chars.get(i + 9).is_some_and(|c| matches!(c, ' ' | '\t'))
    {
        return None;
    }
    let end = line_end(chars, i);
    let rest: String = chars[i + 9..end].iter().collect();
    let rest = rest.trim();
    // Its first word, or a quoted one.
    let delimiter = match rest.chars().next() {
        Some(q @ ('\'' | '"' | '`')) => rest[1..].split(q).next().unwrap_or_default(),
        _ => rest.split_whitespace().next().unwrap_or_default(),
    };
    Some(if delimiter.is_empty() {
        Err("A DELIMITER line needs the text to end statements with, like DELIMITER //.".into())
    } else if delimiter.contains('\\') {
        Err("A delimiter can't hold a \\.".into())
    } else if delimiter.chars().count() > DELIMITER_MAX {
        Err(format!(
            "A delimiter can be at most {DELIMITER_MAX} characters."
        ))
    } else {
        Ok((delimiter.to_string(), end))
    })
}

/// Splits `sql` at its `;`s (outside strings, quoted names and comments), leaving out
/// empty statements. MariaDB's and MySQL's `DELIMITER` lines change what ends them. An error for a
/// string, quoted name or comment left open.
pub fn split(engine: DbEngine, sql: &str) -> Result<Vec<Statement>, String> {
    let chars: Vec<char> = sql.chars().collect();
    let maria = engine.mysql_like();
    let delimiter_lines = has_delimiter_lines(engine);
    let mut delimiter: Vec<char> = vec![';'];
    let mut out = Vec::new();
    let mut start = 0;
    let mut words = Vec::new();
    let mut backslash = false;
    let mut run_comment = false;
    let mut code = false;
    // Inside a comment the client runs (`/*! … */`, `/*M! … */`).
    let mut in_run = false;
    let mut i = 0;
    let open = |what: &str| Err(format!("A {what} is never closed."));
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if delimiter_lines && !code && (i == 0 || chars[i - 1] == '\n') {
            match delimiter_line(&chars, i) {
                Some(Ok((d, end))) => {
                    delimiter = d.chars().collect();
                    // What came before it (comments) isn't a statement.
                    (backslash, run_comment) = (false, false);
                    words.clear();
                    i = end;
                    start = i;
                    continue;
                }
                Some(Err(e)) => return Err(e),
                None => {}
            }
        }
        if chars[i..].starts_with(&delimiter) {
            if code {
                out.push(Statement {
                    text: chars[start..i]
                        .iter()
                        .collect::<String>()
                        .trim()
                        .to_string(),
                    words: std::mem::take(&mut words),
                    backslash,
                    run_comment,
                });
            }
            (backslash, run_comment, code) = (false, false, false);
            words.clear();
            i += delimiter.len();
            start = i;
            continue;
        }
        match c {
            '\'' => {
                // PostgreSQL's E'…' takes backslash escapes; its plain strings don't.
                let escapes = maria
                    || (i > 0
                        && matches!(chars[i - 1], 'e' | 'E')
                        && !(i > 1 && is_word(chars[i - 2])));
                match end_of_quoted(&chars, i, '\'', escapes) {
                    Some(end) => i = end,
                    None => return open("string"),
                }
                code = true;
                continue;
            }
            '"' => {
                // MariaDB: a string; PostgreSQL: a quoted name.
                match end_of_quoted(&chars, i, '"', maria) {
                    Some(end) => i = end,
                    None => return open("quoted name"),
                }
                code = true;
                continue;
            }
            '`' if maria => {
                match end_of_quoted(&chars, i, '`', false) {
                    Some(end) => i = end,
                    None => return open("quoted name"),
                }
                code = true;
                continue;
            }
            '$' if !maria => {
                if let Some(tag_end) = dollar_tag(&chars, i) {
                    let tag: String = chars[i..=tag_end].iter().collect();
                    let body: String = chars[tag_end + 1..].iter().collect();
                    match body.find(&tag) {
                        Some(at) => {
                            i = tag_end + 1 + body[..at].chars().count() + tag.chars().count();
                        }
                        None => return open("$$ string"),
                    }
                    code = true;
                    continue;
                }
            }
            '-' if next == Some('-')
                && (!maria
                    || chars
                        .get(i + 2)
                        .is_none_or(|c| c.is_whitespace() || c.is_control())) =>
            {
                i = line_end(&chars, i);
                continue;
            }
            '#' if maria => {
                i = line_end(&chars, i);
                continue;
            }
            '*' if in_run && next == Some('/') => {
                in_run = false;
                i += 2;
                continue;
            }
            '/' if next == Some('*') => {
                if maria && matches!(chars.get(i + 2), Some('!' | 'M')) {
                    // Run as SQL: a statement even with nothing else in it.
                    (run_comment, code) = (true, true);
                }
                let opens = match (chars.get(i + 2), chars.get(i + 3)) {
                    (Some('!'), _) => Some(3),
                    (Some('M'), Some('!')) => Some(4),
                    _ => None,
                };
                if let Some(len) = opens.filter(|_| runs_comments(engine)) {
                    // Its inside is code to the client: read as code (words, `\`, the
                    // delimiter), after the version it may start with.
                    in_run = true;
                    i += len;
                    while chars.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                    continue;
                }
                match comment_end(&chars, i, !maria) {
                    Some(end) => i = end,
                    None => return open("comment"),
                }
                continue;
            }
            '\\' => backslash = true,
            _ => {}
        }
        if is_word_start(c) {
            let begin = i;
            // A word ends where the delimiter starts (`END$$`).
            while i < chars.len() && is_word(chars[i]) && !chars[i..].starts_with(&delimiter) {
                i += 1;
            }
            words.push(chars[begin..i].iter().collect::<String>().to_uppercase());
            code = true;
            continue;
        }
        if !c.is_whitespace() {
            code = true;
        }
        i += 1;
    }
    if in_run {
        return open("comment");
    }
    if code {
        out.push(Statement {
            text: chars[start..].iter().collect::<String>().trim().to_string(),
            words,
            backslash,
            run_comment,
        });
    }
    Ok(out)
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Past the closing `quote` of the quoted text starting at `at`. Doubled quotes stay
/// inside; with `escapes`, so does a quote after `\`.
fn end_of_quoted(chars: &[char], at: usize, quote: char, escapes: bool) -> Option<usize> {
    let mut i = at + 1;
    while i < chars.len() {
        let c = chars[i];
        if escapes && c == '\\' {
            i += 2;
            continue;
        }
        if c == quote {
            if chars.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

/// Where a `$tag$` that starts at `at` ends (its last `$`), if it is one (`$1` isn't).
/// As PostgreSQL reads it: a `$` right after a character of a name (letters, digits,
/// `_`, `$` and every character outside ASCII, whose bytes are all 0x80 or more) is part
/// of that name, and a tag is such characters, not starting with a digit.
fn dollar_tag(chars: &[char], at: usize) -> Option<usize> {
    let name = |c: char| c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii();
    if at > 0 && (name(chars[at - 1]) || chars[at - 1] == '$') {
        return None;
    }
    let mut i = at + 1;
    if chars.get(i).is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    while i < chars.len() && name(chars[i]) {
        i += 1;
    }
    (chars.get(i) == Some(&'$')).then_some(i)
}

fn line_end(chars: &[char], at: usize) -> usize {
    chars[at..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |p| at + p + 1)
}

/// Past the `*/` of the comment starting at `at`; PostgreSQL's nest.
fn comment_end(chars: &[char], at: usize, nested: bool) -> Option<usize> {
    let mut depth = 1;
    let mut i = at + 2;
    while i + 1 < chars.len() {
        if chars[i] == '*' && chars[i + 1] == '/' {
            depth -= 1;
            i += 2;
            if depth == 0 || !nested {
                return Some(i);
            }
            continue;
        }
        if nested && chars[i] == '/' && chars[i + 1] == '*' {
            depth += 1;
            i += 2;
            continue;
        }
        i += 1;
    }
    None
}

/// MariaDB's client commands, which it runs itself when a statement starts with them.
const MARIADB_CLIENT: &[&str] = &[
    "USE",
    "CONNECT",
    "DELIMITER",
    "SOURCE",
    "SYSTEM",
    "TEE",
    "NOTEE",
    "PAGER",
    "NOPAGER",
    "CHARSET",
    "REHASH",
    "EGO",
    "GO",
    "PRINT",
    "PROMPT",
    "QUIT",
    "EXIT",
    "STATUS",
    "WARNINGS",
    "NOWARNING",
    "EDIT",
    "HELP",
    "RESETCONNECTION",
];

/// What ends a transaction or starts another (in any engine).
const LEAVES_TRANSACTION: &[&str] = &[
    "COMMIT",
    "ROLLBACK",
    "BEGIN",
    "START",
    "END",
    "ABORT",
    "XA",
    "PREPARE",
    "EXECUTE",
    "LOCK",
    "UNLOCK",
    "CHECKPOINT",
];

/// Settings that would make the next transaction writable (or end this one).
fn changes_transaction(word: &str) -> bool {
    word.contains("TRANSACTION")
        || word.contains("READ_ONLY")
        || word.contains("READONLY")
        || [
            "CHARACTERISTICS",
            "AUTHORIZATION",
            "AUTOCOMMIT",
            "COMPLETION_TYPE",
        ]
        .contains(&word)
}

/// Checks the statements before they run: why one can't, or nothing.
pub fn check(engine: DbEngine, statements: &[Statement], write: bool) -> Result<(), String> {
    for (n, s) in statements.iter().enumerate() {
        let n = n + 1;
        let first = s.words.first().map_or("", String::as_str);
        if s.backslash {
            return Err(format!(
                "Statement {n} has a \\ outside a string: the client's own commands (like \\G \
                 or \\copy) aren't run here."
            ));
        }
        if engine.mysql_like() && MARIADB_CLIENT.contains(&first) {
            return Err(format!(
                "Statement {n} is a command of the {} client ({}), which isn't run here.",
                crate::databases::engines::client(engine),
                first.to_lowercase()
            ));
        }
        // The client takes `delimiter` as its own command wherever it is.
        if has_delimiter_lines(engine) && s.words.iter().any(|w| w == "DELIMITER") {
            return Err(format!(
                "Statement {n} has the word delimiter in it. Put a DELIMITER line on a line of \
                 its own before a statement, or quote a name like `delimiter`."
            ));
        }
        if first == "COPY" && s.words.iter().any(|w| w == "STDIN" || w == "STDOUT") {
            return Err(format!(
                "Statement {n} copies from or to the client, which isn't run here. Import a \
                 file instead, or SELECT the rows."
            ));
        }
        if write {
            continue;
        }
        let read_only = |what: &str| {
            Err(format!(
                "Statement {n} {what}, and the query is read-only. Allow changes to run it."
            ))
        };
        if s.run_comment {
            return read_only("has a /*! … */ comment that runs");
        }
        if LEAVES_TRANSACTION.contains(&first) || (engine.mysql_like() && first == "CALL") {
            return read_only(&format!("is {first}"));
        }
        if (first == "SET" || first == "RESET") && s.words.iter().any(|w| changes_transaction(w)) {
            return read_only("changes how transactions run");
        }
        if s.words.iter().any(|w| w == "PASSWORD") {
            return read_only("changes a password");
        }
    }
    Ok(())
}

// Quoting -------------------------------------------------------------------------------

/// A name in the engine's SQL: `` `name` `` (MariaDB) or `"name"` (PostgreSQL).
pub fn ident(engine: DbEngine, name: &str) -> String {
    match engine {
        DbEngine::Postgres => crate::databases::engines::pg_ident(name),
        _ => crate::databases::engines::quote_ident(name),
    }
}

/// A table's name, with its schema (PostgreSQL).
pub fn table(engine: DbEngine, schema: Option<&str>, name: &str) -> String {
    match (engine, schema) {
        (DbEngine::Postgres, s) => format!(
            "{}.{}",
            ident(engine, s.unwrap_or("public")),
            ident(engine, name)
        ),
        _ => ident(engine, name),
    }
}

/// A value as a string literal: MariaDB's with every character that matters escaped
/// (so the client's line reading never sees a raw newline or NUL), PostgreSQL's as
/// `E'…'`. PostgreSQL text can't hold NUL: an error.
pub fn literal(engine: DbEngine, value: &str) -> Result<String, String> {
    match engine {
        DbEngine::Postgres => {
            if value.contains('\0') {
                return Err("PostgreSQL text can't hold a NUL character.".into());
            }
            Ok(crate::databases::engines::pg_str(value))
        }
        _ => {
            let mut out = String::with_capacity(value.len() + 2);
            out.push('\'');
            for c in value.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\'' => out.push_str("\\'"),
                    '\0' => out.push_str("\\0"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\u{1a}' => out.push_str("\\Z"),
                    c => out.push(c),
                }
            }
            out.push('\'');
            Ok(out)
        }
    }
}

/// A value for a column: NULL, a literal, or for a MariaDB or MySQL binary column given as
/// `0x…` hex, its bytes.
pub fn value(engine: DbEngine, value: Option<&str>, binary: bool) -> Result<String, String> {
    let Some(v) = value else {
        return Ok("NULL".into());
    };
    if engine.mysql_like() && binary {
        let hex = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X"));
        return match hex {
            Some(h) if h.len() % 2 == 0 && h.chars().all(|c| c.is_ascii_hexdigit()) => {
                Ok(format!("X'{h}'"))
            }
            _ => Err(format!(
                "\"{}\" isn't bytes: write them as hex, like 0x00ff.",
                v.chars().take(40).collect::<String>()
            )),
        };
    }
    literal(engine, v)
}

/// `pattern` for LIKE, with its own `%`, `_` and `\` taken literally.
pub fn like_escaped(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    for c in pattern.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: DbEngine = DbEngine::Mariadb;
    const P: DbEngine = DbEngine::Postgres;

    fn texts(engine: DbEngine, sql: &str) -> Vec<String> {
        split(engine, sql)
            .unwrap()
            .into_iter()
            .map(|s| s.text)
            .collect()
    }

    #[test]
    fn statements_split_outside_strings_and_comments() {
        assert_eq!(
            texts(M, "SELECT 'a;b', \"c;\", `d;e`; -- x;\n SELECT 2 # y;\n;;"),
            ["SELECT 'a;b', \"c;\", `d;e`", "-- x;\n SELECT 2 # y;"]
        );
        // MariaDB's backslash escapes, PostgreSQL's doubled quotes.
        assert_eq!(
            texts(M, r"SELECT 'it\'s;'; SELECT 1"),
            [r"SELECT 'it\'s;'", "SELECT 1"]
        );
        assert_eq!(
            texts(P, "SELECT 'it''s;\\'; SELECT 1"),
            ["SELECT 'it''s;\\'", "SELECT 1"]
        );
        assert_eq!(
            texts(P, r"SELECT E'a\';'; SELECT 1"),
            [r"SELECT E'a\';'", "SELECT 1"]
        );
        // Dollar quotes, $1 isn't one; nested comments.
        assert_eq!(
            texts(
                P,
                "DO $f$ BEGIN PERFORM 1; END $f$; SELECT $1; /* a /* b; */ c; */ SELECT 2"
            ),
            [
                "DO $f$ BEGIN PERFORM 1; END $f$",
                "SELECT $1",
                "/* a /* b; */ c; */ SELECT 2"
            ]
        );
        assert_eq!(texts(P, "SELECT $$a;b$$"), ["SELECT $$a;b$$"]);
        // Only comments: nothing to run.
        assert!(split(M, "-- nothing\n/* here */ ; ").unwrap().is_empty());
        // MariaDB's -- needs a space after it.
        assert_eq!(
            texts(M, "SELECT 1--1; SELECT 2"),
            ["SELECT 1--1", "SELECT 2"]
        );
        assert!(split(M, "SELECT 'open").is_err());
        assert!(split(P, "SELECT $$ open").is_err());
        assert!(split(P, "/* open").is_err());
        // Unicode survives.
        assert_eq!(texts(P, "SELECT 'é;ü'"), ["SELECT 'é;ü'"]);
    }

    #[test]
    fn mariadb_delimiter_lines_change_what_ends_a_statement() {
        let sql = "DROP PROCEDURE IF EXISTS p;\n\
                   DELIMITER //\n\
                   CREATE PROCEDURE p()\nBEGIN\n  SELECT 1;\n  SELECT ';//';\nEND //\n\
                   CREATE TRIGGER t BEFORE INSERT ON x FOR EACH ROW BEGIN SET @a = 1; END//\n\
                   delimiter ;\n\
                   SELECT 2;\n\
                   DELIMITER $$\nCREATE FUNCTION f() RETURNS INT BEGIN RETURN 1; END$$";
        assert_eq!(
            texts(M, sql),
            [
                "DROP PROCEDURE IF EXISTS p",
                "CREATE PROCEDURE p()\nBEGIN\n  SELECT 1;\n  SELECT ';//';\nEND",
                "CREATE TRIGGER t BEFORE INSERT ON x FOR EACH ROW BEGIN SET @a = 1; END",
                "SELECT 2",
                "CREATE FUNCTION f() RETURNS INT BEGIN RETURN 1; END",
            ]
        );
        // Quoted, after comments, with spaces before it.
        assert_eq!(
            texts(M, "-- x\n  DELIMITER '||'\nSELECT 1; SELECT 2||SELECT 3"),
            ["SELECT 1; SELECT 2", "SELECT 3"]
        );
        // Inside a statement or a string it's just a word (and refused by the checks).
        assert_eq!(
            texts(M, "SELECT 'a\nDELIMITER //\n';"),
            ["SELECT 'a\nDELIMITER //\n'"]
        );
        assert!(checked(M, "SELECT 1 AS x\ndelimiter //", true).is_err());
        assert!(checked(M, "SELECT `delimiter` FROM t", true).is_ok());
        assert!(split(M, "DELIMITER\nSELECT 1").is_ok_and(|s| s.len() == 1));
        assert!(split(M, "DELIMITER \nSELECT 1").is_err());
        assert!(split(M, "DELIMITER \\\\\nSELECT 1").is_err());
        // PostgreSQL has no such lines.
        assert_eq!(
            texts(P, "DELIMITER //\nSELECT 1"),
            ["DELIMITER //\nSELECT 1"]
        );
        // The checks still hold after one.
        assert!(checked(M, "DELIMITER //\nsystem ls//", true).is_err());
        assert!(checked(M, "DELIMITER //\nCALL p()//", false).is_err());
        assert!(
            checked(
                M,
                "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; END//",
                true
            )
            .is_ok()
        );
    }

    #[test]
    fn comments_the_client_runs_are_read_as_code() {
        // Its own commands and delimiter in one are refused, even allowed to write.
        for sql in [
            "/*! \\r db evil.example */",
            "/*!\n delimiter x */ SELECT 1",
            "/*M!100100 \\! id */",
            "/*!50000 system id */",
            "SELECT 1 /*! ; use mysql */",
        ] {
            assert!(checked(M, sql, true).is_err(), "{sql}");
        }
        // What mariadb-dump writes is fine.
        assert!(checked(M, "/*!40101 SET NAMES utf8mb4 */", true).is_ok());
        assert!(
            checked(
                M,
                "/*M!100616 SET NOTE_VERBOSITY=@OLD_NOTE_VERBOSITY */",
                true
            )
            .is_ok()
        );
        let s = split(M, "/*!40014 SET @x = 'a;*/b' */").unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].words, ["SET", "X"]);
        assert!(s[0].run_comment);
        // Read-only, they're refused as before; one left open is an error.
        assert!(checked(M, "/*!40101 SET NAMES utf8mb4 */", false).is_err());
        assert!(split(M, "/*! SELECT 1").is_err());
        // A plain comment stays a comment; PostgreSQL's never run.
        assert!(checked(M, "/* \\r x */ SELECT 1", true).is_ok());
        assert!(checked(P, "/*! \\r x */ SELECT 1", true).is_ok());
    }

    #[test]
    fn mysql_comments_the_client_runs_are_read_as_code() {
        // MySQL's client runs `/*! … */` as SQL too: what's in one is read like code.
        let my = DbEngine::Mysql;
        assert!(runs_comments(my));
        for sql in [
            "/*! \\r db evil.example */",
            "/*!\n delimiter x */ SELECT 1",
            "/*!50000 system id */",
            "/*!80000 \\! id */",
            "SELECT 1 /*! ; use mysql */",
            "/*!50003 SET SESSION TRANSACTION READ WRITE */",
        ] {
            assert!(
                checked(my, sql, true).is_err() || sql.contains("READ WRITE"),
                "{sql}"
            );
            assert!(checked(my, sql, false).is_err(), "{sql}");
        }
        // What mysqldump writes is fine when allowed to write.
        assert!(checked(my, "/*!40101 SET NAMES utf8mb4 */", true).is_ok());
        assert!(checked(my, "/*!50503 SET character_set_client = utf8mb4 */", true).is_ok());
        let s = split(my, "/*!40014 SET @x = 'a;*/b' */").unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0].run_comment);
        assert!(checked(my, "/* \\r x */ SELECT 1", true).is_ok());
    }

    #[test]
    fn postgres_dollar_quoted_bodies_are_one_string() {
        let sql = "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $body$\n\
                   BEGIN\n  RAISE NOTICE '$$;';\n  RETURN 1;\nEND\n$body$;\n\
                   DO $$ BEGIN PERFORM 1; END $$;\n\
                   SELECT $a$ $b$ ; $b$ $a$, $_x1$;$_x1$";
        assert_eq!(
            texts(P, sql),
            [
                "CREATE FUNCTION f() RETURNS int LANGUAGE plpgsql AS $body$\nBEGIN\n  RAISE NOTICE '$$;';\n  RETURN 1;\nEND\n$body$",
                "DO $$ BEGIN PERFORM 1; END $$",
                "SELECT $a$ $b$ ; $b$ $a$, $_x1$;$_x1$",
            ]
        );
        // A name with $ in it, and $1, aren't quotes.
        assert_eq!(
            texts(P, "SELECT a$b, $1; SELECT 2"),
            ["SELECT a$b, $1", "SELECT 2"]
        );
        assert!(split(P, "SELECT $t$ open $T$").is_err());
        // A $ after a character outside ASCII is part of a name, never a quote: the
        // COMMIT here is a statement of its own, and refused when read-only.
        let sql = "SELECT 1 AS €$a$; COMMIT; SELECT 1 AS €$a$";
        assert_eq!(
            texts(P, sql),
            ["SELECT 1 AS €$a$", "COMMIT", "SELECT 1 AS €$a$"]
        );
        assert!(checked(P, sql, false).is_err());
        assert_eq!(
            texts(P, "SELECT é$x$; SELECT 2"),
            ["SELECT é$x$", "SELECT 2"]
        );
        // A tag may hold such characters.
        assert_eq!(
            texts(P, "SELECT $€$ ; $€$; SELECT 2"),
            ["SELECT $€$ ; $€$", "SELECT 2"]
        );
        assert_eq!(texts(P, "SELECT $é1$;$é1$"), ["SELECT $é1$;$é1$"]);
    }

    #[test]
    fn words_leave_out_strings() {
        let s = &split(P, "SET x = 'transaction'; select \"COMMIT\" from t").unwrap();
        assert_eq!(s[0].words, ["SET", "X"]);
        assert_eq!(s[1].words, ["SELECT", "FROM", "T"]);
    }

    fn checked(engine: DbEngine, sql: &str, write: bool) -> Result<(), String> {
        check(engine, &split(engine, sql).unwrap(), write)
    }

    #[test]
    fn read_only_queries_cant_leave_their_transaction() {
        for sql in [
            "COMMIT",
            "select 1; rollback",
            "SET SESSION TRANSACTION READ WRITE",
            "SET transaction_read_only = off",
            "SET default_transaction_read_only TO off",
            "set @@session.tx_read_only = 0",
            "SET STATEMENT transaction_read_only=0 FOR DELETE FROM t",
            "SET autocommit = 1",
            "BEGIN",
            "START TRANSACTION",
            "END",
            "PREPARE s FROM 'DELETE FROM t'",
            "EXECUTE IMMEDIATE 'DELETE FROM t'",
            "LOCK TABLES t WRITE",
            "/*!50000 SET SESSION TRANSACTION READ WRITE */",
            "SET PASSWORD = PASSWORD('x')",
            "ALTER USER CURRENT_USER() IDENTIFIED BY PASSWORD 'x'",
        ] {
            assert!(checked(M, sql, false).is_err(), "{sql}");
            assert!(
                checked(M, sql, true).is_ok() || sql.starts_with("/*"),
                "{sql}"
            );
        }
        assert!(checked(M, "CALL p()", false).is_err());
        assert!(
            checked(
                P,
                "SET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE",
                false
            )
            .is_err()
        );
        assert!(checked(P, "abort", false).is_err());
        for sql in [
            "SELECT * FROM t WHERE note = 'COMMIT'",
            "SET @x = 1",
            "SET search_path TO public",
            "WITH a AS (SELECT 1) SELECT * FROM a",
            "EXPLAIN SELECT 1",
            "SHOW TABLES",
        ] {
            assert!(checked(M, sql, false).is_ok(), "{sql}");
        }
    }

    #[test]
    fn client_commands_are_never_run() {
        for sql in ["\\! ls", "SELECT 1 \\G", "select 1; \\copy t to '/tmp/x'"] {
            assert!(checked(P, sql, true).is_err(), "{sql}");
        }
        assert!(checked(M, "system ls", true).is_err());
        assert!(checked(M, "use mysql", true).is_err());
        assert!(checked(M, "connect other 127.0.0.1", true).is_err());
        assert!(checked(M, "SOURCE /etc/raptr/root.cnf", true).is_err());
        assert!(checked(P, "COPY t FROM STDIN", true).is_err());
        assert!(checked(P, "copy (select 1) to stdout", true).is_err());
        // A backslash in a string is just a character.
        assert!(checked(P, r"SELECT E'\\x' , '\'", true).is_ok());
        assert!(checked(M, r"SELECT 'a\\b'", true).is_ok());
        // `use` in a string or as a column isn't the command.
        assert!(checked(M, "SELECT `use` FROM t", true).is_ok());
    }

    #[test]
    fn mysql_client_commands_are_never_run() {
        // MySQL's client has no --sandbox (its commands are off when it runs, too), so
        // its shell and file commands are refused here first, wherever they are.
        let my = DbEngine::Mysql;
        for sql in [
            "system ls",
            "SYSTEM touch /tmp/x",
            "select 1;\nsystem touch /tmp/x",
            "\\! touch /tmp/x",
            "select 1; \\! touch /tmp/x",
            "SELECT 1 \\! touch /tmp/x",
            "source /etc/raptr/root.cnf",
            "\\. /etc/raptr/root.cnf",
            "tee /tmp/out",
            "use mysql",
            "connect other",
        ] {
            let e = checked(my, sql, true).unwrap_err();
            assert!(e.contains("client"), "{sql}: {e}");
        }
        let e = checked(my, "system ls", true).unwrap_err();
        assert!(e.contains("mysql client"), "{e}");
        // As for MariaDB: backticks, backslash escapes and `#` comments.
        assert_eq!(
            split(my, "SELECT `a;b`, 'it\\'s;'; # c;\nSELECT 2")
                .unwrap()
                .len(),
            2
        );
        assert!(checked(my, "SELECT 'system \\! x' FROM t", true).is_ok());
        assert!(checked(my, "CALL p()", false).is_err());
        // DELIMITER lines as MariaDB's: the client gets each body with its own one.
        assert!(has_delimiter_lines(my));
        let s = split(
            my,
            "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; END//\nDELIMITER ;\nCALL p();",
        )
        .unwrap();
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(checked(my, "DELIMITER //\nsystem ls //\n", true).is_err());
        assert_eq!(value(my, Some("0x00ff"), true).unwrap(), "X'00ff'");
    }

    #[test]
    fn values_are_quoted() {
        assert_eq!(literal(M, "a'b\\c\nd\0").unwrap(), r"'a\'b\\c\nd\0'");
        assert_eq!(literal(P, "a'b\\c\nd").unwrap(), "E'a''b\\\\c\nd'");
        assert!(literal(P, "a\0").is_err());
        assert_eq!(literal(M, "NULL").unwrap(), "'NULL'");
        assert_eq!(value(M, None, false).unwrap(), "NULL");
        assert_eq!(value(M, Some("0x00fF"), true).unwrap(), "X'00fF'");
        assert!(value(M, Some("abc"), true).is_err());
        assert!(value(M, Some("0x0"), true).is_err());
        assert_eq!(value(P, Some("\\x00ff"), true).unwrap(), "E'\\\\x00ff'");
        assert_eq!(ident(M, "a`b"), "`a``b`");
        assert_eq!(table(P, None, "a\"b"), "\"public\".\"a\"\"b\"");
        assert_eq!(table(P, Some("s"), "t"), "\"s\".\"t\"");
        assert_eq!(table(M, Some("s"), "t"), "`t`");
        assert_eq!(like_escaped("50%_\\"), "50\\%\\_\\\\");
    }
}

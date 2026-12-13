//! MariaDB's, MySQL's and PostgreSQL's tables: listed, their structure, a page of rows, one row
//! changed, added or deleted by its primary key, and the SQL editor. All as the
//! database's own user (or its read-only user), read-only unless it's a change.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use super::output::{self, RawSet};
use super::run::{self, SHORT, Target};
use super::sql;
use super::stream::{Keep, PageAt};
use crate::databases::{DbEngine, engines, host};
use crate::protocol::{
    DbColumn, DbFilterOp, DbIndex, DbQueryOutcome, DbQueryResult, DbRowFilter, DbRows,
    DbRunningQuery, DbTable, DbTableKind, DbTableStructure,
};
use crate::server::Inner;
use crate::{Error, Result};

/// Rows per page, by default and at most.
pub const PAGE: u32 = 100;
pub const PAGE_MAX: u32 = 500;

fn sql_engine(t: &Target) -> Result<DbEngine> {
    match t.host.engine {
        DbEngine::Valkey => Err(Error::InvalidState(
            "Valkey has keys, not tables: browse its keys instead.".into(),
        )),
        DbEngine::Mongodb => Err(Error::InvalidState(
            "MongoDB has collections of documents, not tables: browse its documents instead."
                .into(),
        )),
        e => Ok(e),
    }
}

/// The most rows Raptr's own statements read (a table's columns, a page of its rows).
const OWN_ROWS: usize = 100_000;

/// Runs Raptr's own read-only statements; each one's first result set.
async fn read(inner: &Inner, t: &Target, statements: &[String]) -> Result<Vec<RawSet>> {
    let ran = run::sql(inner, t, statements, false, SHORT, Keep::rows(OWN_ROWS)).await?;
    if let Some(e) = ran.error {
        return Err(Error::Other(e));
    }
    Ok(ran
        .statements
        .into_iter()
        .map(|s| s.sets.into_iter().next().unwrap_or_default())
        .collect())
}

/// Raptr's own changes; each statement's row count.
async fn write(inner: &Inner, t: &Target, statements: &[String]) -> Result<Vec<RawSet>> {
    let ran = run::sql(inner, t, statements, true, SHORT, Keep::rows(OWN_ROWS)).await?;
    if let Some(e) = ran.error {
        return Err(Error::Other(e));
    }
    Ok(ran
        .statements
        .into_iter()
        .map(|s| s.sets.into_iter().next().unwrap_or_default())
        .collect())
}

/// A value of a result set as text.
fn text(set: &RawSet, row: usize, column: usize) -> Option<String> {
    set.rows
        .get(row)?
        .get(column)?
        .as_ref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
}

fn yes(value: Option<String>) -> bool {
    matches!(value.as_deref(), Some("1" | "t" | "true" | "YES"))
}

fn number(value: Option<String>) -> Option<u64> {
    value?.trim().parse().ok()
}

pub(crate) async fn tables(inner: &Arc<Inner>, t: &Target) -> Result<Vec<DbTable>> {
    if super::documents::is_mongo(t) {
        return super::documents::collections(inner, t).await;
    }
    let engine = sql_engine(t)?;
    let statement = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            "SELECT TABLE_NAME, TABLE_TYPE, TABLE_ROWS, DATA_LENGTH + INDEX_LENGTH \
             FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() ORDER BY TABLE_NAME"
                .to_string()
        }
        _ => "SELECT n.nspname, c.relname, c.relkind, CASE WHEN c.reltuples < 0 THEN NULL ELSE \
              c.reltuples::bigint END, pg_total_relation_size(c.oid) FROM pg_class c JOIN \
              pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r', 'p', 'v', 'm', \
              'f') AND n.nspname <> 'information_schema' AND n.nspname NOT LIKE 'pg_%' \
              ORDER BY n.nspname <> 'public', n.nspname, c.relname"
            .to_string(),
    };
    let sets = read(inner, t, &[statement]).await?;
    let set = sets.into_iter().next().unwrap_or_default();
    let mut found = Vec::new();
    for r in 0..set.rows.len() {
        let table = match engine {
            DbEngine::Mariadb | DbEngine::Mysql => DbTable {
                name: text(&set, r, 0).unwrap_or_default(),
                schema: None,
                kind: if text(&set, r, 1).is_some_and(|k| k.contains("VIEW")) {
                    DbTableKind::View
                } else {
                    DbTableKind::Table
                },
                rows_estimate: number(text(&set, r, 2)),
                size_bytes: number(text(&set, r, 3)),
            },
            _ => {
                let kind = text(&set, r, 2).unwrap_or_default();
                DbTable {
                    schema: text(&set, r, 0).filter(|s| s != "public"),
                    name: text(&set, r, 1).unwrap_or_default(),
                    kind: if kind == "v" || kind == "m" {
                        DbTableKind::View
                    } else {
                        DbTableKind::Table
                    },
                    rows_estimate: number(text(&set, r, 3)),
                    size_bytes: number(text(&set, r, 4)).filter(|s| *s > 0),
                }
            }
        };
        found.push(table);
    }
    Ok(found)
}

/// The table's oid, in PostgreSQL's SQL.
fn pg_oid(schema: &str, table: &str) -> String {
    format!(
        "(SELECT c.oid FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE \
         n.nspname = {} AND c.relname = {})",
        engines::pg_str(schema),
        engines::pg_str(table)
    )
}

pub(crate) async fn structure(
    inner: &Arc<Inner>,
    t: &Target,
    schema: Option<&str>,
    table: &str,
) -> Result<DbTableStructure> {
    let engine = sql_engine(t)?;
    let statements = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            let name = sql::literal(engine, table).map_err(Error::InvalidState)?;
            vec![
                format!(
                    "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, EXTRA, DATA_TYPE \
                     FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND \
                     TABLE_NAME = {name} ORDER BY ORDINAL_POSITION"
                ),
                format!(
                    "SELECT INDEX_NAME, NON_UNIQUE, COLUMN_NAME FROM information_schema.STATISTICS \
                     WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = {name} ORDER BY \
                     INDEX_NAME <> 'PRIMARY', INDEX_NAME, SEQ_IN_INDEX"
                ),
                format!(
                    "SELECT TABLE_TYPE FROM information_schema.TABLES WHERE TABLE_SCHEMA = \
                     DATABASE() AND TABLE_NAME = {name}"
                ),
            ]
        }
        _ => {
            let oid = pg_oid(schema.unwrap_or("public"), table);
            vec![
                format!(
                    "SELECT a.attname, format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, \
                     pg_get_expr(d.adbin, d.adrelid), a.attidentity <> '' OR a.attgenerated <> '' \
                     OR COALESCE(pg_get_expr(d.adbin, d.adrelid) LIKE 'nextval(%', false), \
                     a.atttypid = 'bytea'::regtype FROM pg_attribute a LEFT JOIN pg_attrdef d ON \
                     d.adrelid = a.attrelid AND d.adnum = a.attnum WHERE a.attrelid = {oid} AND \
                     a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum"
                ),
                format!(
                    "SELECT i.relname, ix.indisunique, ix.indisprimary, COALESCE(a.attname, \
                     '(expression)') FROM pg_index ix JOIN pg_class i ON i.oid = ix.indexrelid \
                     CROSS JOIN LATERAL unnest(ix.indkey::int2[]) WITH ORDINALITY AS k(attnum, n) \
                     LEFT JOIN pg_attribute a ON a.attrelid = ix.indrelid AND a.attnum = k.attnum \
                     WHERE ix.indrelid = {oid} ORDER BY NOT ix.indisprimary, i.relname, k.n"
                ),
                format!("SELECT relkind FROM pg_class WHERE oid = {oid}"),
            ]
        }
    };
    let sets = read(inner, t, &statements).await?;
    let (cols, idx, kind) = (&sets[0], &sets[1], &sets[2]);
    if cols.rows.is_empty() {
        return Err(Error::InvalidState(format!(
            "There's no table {table} in {} (or {} can't see it).",
            t.database.name, t.user
        )));
    }
    let mut columns = Vec::new();
    for r in 0..cols.rows.len() {
        let column = match engine {
            DbEngine::Mariadb | DbEngine::Mysql => {
                let extra = text(cols, r, 4).unwrap_or_default().to_lowercase();
                let data_type = text(cols, r, 5).unwrap_or_default().to_lowercase();
                DbColumn {
                    name: text(cols, r, 0).unwrap_or_default(),
                    data_type: text(cols, r, 1).unwrap_or_default(),
                    nullable: text(cols, r, 2).as_deref() == Some("YES"),
                    default: text(cols, r, 3).filter(|d| d != "NULL"),
                    // MySQL marks a column with an expression for its default
                    // DEFAULT_GENERATED: that one can still be set.
                    auto: extra.contains("auto_increment")
                        || (extra.contains("generated") && !extra.contains("default_generated")),
                    binary: data_type.contains("binary")
                        || data_type.contains("blob")
                        || data_type == "bit",
                }
            }
            _ => DbColumn {
                name: text(cols, r, 0).unwrap_or_default(),
                data_type: text(cols, r, 1).unwrap_or_default(),
                nullable: yes(text(cols, r, 2)),
                default: text(cols, r, 3),
                auto: yes(text(cols, r, 4)),
                binary: yes(text(cols, r, 5)),
            },
        };
        columns.push(column);
    }
    let mut indexes: Vec<DbIndex> = Vec::new();
    for r in 0..idx.rows.len() {
        let name = text(idx, r, 0).unwrap_or_default();
        let column = match engine {
            DbEngine::Mariadb | DbEngine::Mysql => text(idx, r, 2),
            _ => text(idx, r, 3),
        }
        .unwrap_or_default();
        if let Some(index) = indexes.iter_mut().find(|i| i.name == name) {
            index.columns.push(column);
            continue;
        }
        let (unique, primary) = match engine {
            DbEngine::Mariadb | DbEngine::Mysql => {
                (text(idx, r, 1).as_deref() == Some("0"), name == "PRIMARY")
            }
            _ => (yes(text(idx, r, 1)), yes(text(idx, r, 2))),
        };
        indexes.push(DbIndex {
            name,
            columns: vec![column],
            unique,
            primary,
        });
    }
    let primary_key = indexes
        .iter()
        .find(|i| i.primary)
        .map(|i| i.columns.clone())
        .unwrap_or_default();
    let kind = text(kind, 0, 0).unwrap_or_default();
    Ok(DbTableStructure {
        name: table.to_string(),
        schema: schema.filter(|s| *s != "public").map(str::to_string),
        kind: if kind.contains("VIEW") || kind == "v" || kind == "m" {
            DbTableKind::View
        } else {
            DbTableKind::Table
        },
        columns,
        primary_key,
        indexes,
    })
}

/// A column of the table, or an error naming it.
fn column<'a>(s: &'a DbTableStructure, name: &str) -> Result<&'a DbColumn> {
    s.columns
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| Error::InvalidState(format!("{} has no column {name}.", s.name)))
}

fn condition(engine: DbEngine, s: &DbTableStructure, f: &DbRowFilter) -> Result<String> {
    let col = column(s, &f.column)?;
    let name = sql::ident(engine, &col.name);
    let as_text = match engine {
        DbEngine::Postgres => format!("CAST({name} AS text)"),
        _ => name.clone(),
    };
    let like = match engine {
        DbEngine::Postgres => "ILIKE",
        _ => "LIKE",
    };
    let value = || {
        f.value
            .as_deref()
            .ok_or_else(|| Error::InvalidState(format!("Say what to compare {} with.", col.name)))
    };
    let lit = |v: &str| sql::value(engine, Some(v), col.binary).map_err(Error::InvalidState);
    let pattern = |p: String| sql::literal(engine, &p).map_err(Error::InvalidState);
    Ok(match f.op {
        DbFilterOp::IsNull => format!("{name} IS NULL"),
        DbFilterOp::NotNull => format!("{name} IS NOT NULL"),
        DbFilterOp::Equals => format!("{name} = {}", lit(value()?)?),
        DbFilterOp::NotEquals => format!("{name} <> {}", lit(value()?)?),
        DbFilterOp::Greater => format!("{name} > {}", lit(value()?)?),
        DbFilterOp::Less => format!("{name} < {}", lit(value()?)?),
        DbFilterOp::Contains => format!(
            "{as_text} {like} {}",
            pattern(format!("%{}%", sql::like_escaped(value()?)))?
        ),
        DbFilterOp::StartsWith => format!(
            "{as_text} {like} {}",
            pattern(format!("{}%", sql::like_escaped(value()?)))?
        ),
    })
}

/// The page's `SELECT`.
pub(crate) fn rows_sql(
    engine: DbEngine,
    s: &DbTableStructure,
    offset: u64,
    limit: u32,
    sort: Option<&str>,
    descending: bool,
    filter: Option<&DbRowFilter>,
) -> Result<String> {
    let mut sql = format!(
        "SELECT * FROM {}",
        sql::table(engine, s.schema.as_deref(), &s.name)
    );
    if let Some(f) = filter {
        sql.push_str(" WHERE ");
        sql.push_str(&condition(engine, s, f)?);
    }
    let order: Vec<String> = match sort {
        Some(c) => vec![column(s, c)?.name.clone()],
        None => s.primary_key.clone(),
    };
    if !order.is_empty() {
        let way = if descending { "DESC" } else { "ASC" };
        let order: Vec<String> = order
            .iter()
            .map(|c| format!("{} {way}", sql::ident(engine, c)))
            .collect();
        sql.push_str(&format!(" ORDER BY {}", order.join(", ")));
    }
    // One more than asked, to tell whether there are more.
    sql.push_str(&format!(" LIMIT {} OFFSET {offset}", u64::from(limit) + 1));
    Ok(sql)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn rows(
    inner: &Arc<Inner>,
    t: &Target,
    schema: Option<&str>,
    table: &str,
    offset: u64,
    limit: u32,
    sort: Option<&str>,
    descending: bool,
    filter: Option<&DbRowFilter>,
) -> Result<DbRows> {
    let engine = sql_engine(t)?;
    let s = structure(inner, t, schema, table).await?;
    let statement = rows_sql(engine, &s, offset, limit, sort, descending, filter)?;
    let set = read(inner, t, &[statement])
        .await?
        .into_iter()
        .next()
        .unwrap_or_default();
    let binary: Vec<usize> = s
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.binary)
        .map(|(i, _)| i)
        .collect();
    let (rows, cells, more) = output::rows_of(&set, limit as usize, &binary);
    Ok(DbRows {
        columns: s.columns.iter().map(|c| c.name.clone()).collect(),
        rows,
        cells,
        primary_key: s.primary_key,
        offset,
        more,
    })
}

/// `pk = value AND …` for a row, by every column of the primary key.
fn row_where(
    engine: DbEngine,
    s: &DbTableStructure,
    key: &BTreeMap<String, String>,
) -> Result<String> {
    if s.primary_key.is_empty() {
        return Err(Error::InvalidState(format!(
            "{} has no primary key, so its rows can't be changed here. Use SQL instead.",
            s.name
        )));
    }
    let mut parts = Vec::new();
    for pk in &s.primary_key {
        let value = key.get(pk).ok_or_else(|| {
            Error::InvalidState(format!("Give the row's {pk} (its primary key)."))
        })?;
        let col = column(s, pk)?;
        let value = sql::value(engine, Some(value), col.binary).map_err(Error::InvalidState)?;
        parts.push(format!("{} = {value}", sql::ident(engine, pk)));
    }
    if let Some(extra) = key.keys().find(|k| !s.primary_key.contains(k)) {
        return Err(Error::InvalidState(format!(
            "{extra} isn't part of {}'s primary key.",
            s.name
        )));
    }
    Ok(parts.join(" AND "))
}

/// The statements that change (with `key`) or add a row: a count of the row first (to
/// tell it's there), then the change.
pub(crate) fn save_sql(
    engine: DbEngine,
    s: &DbTableStructure,
    key: Option<&BTreeMap<String, String>>,
    values: &BTreeMap<String, Option<String>>,
) -> Result<Vec<String>> {
    if s.kind == DbTableKind::View {
        return Err(Error::InvalidState(format!(
            "{} is a view: change the tables it shows instead.",
            s.name
        )));
    }
    let table = sql::table(engine, s.schema.as_deref(), &s.name);
    let mut set = Vec::new();
    for (name, v) in values {
        let col = column(s, name)?;
        let v = sql::value(engine, v.as_deref(), col.binary).map_err(Error::InvalidState)?;
        set.push((sql::ident(engine, name), v));
    }
    match key {
        Some(key) => {
            let at = row_where(engine, s, key)?;
            if set.is_empty() {
                return Err(Error::InvalidState("Nothing to change.".into()));
            }
            let assign: Vec<String> = set.iter().map(|(c, v)| format!("{c} = {v}")).collect();
            Ok(vec![
                format!("SELECT COUNT(*) FROM {table} WHERE {at}"),
                format!("UPDATE {table} SET {} WHERE {at}", assign.join(", ")),
            ])
        }
        None => {
            if s.primary_key.is_empty() {
                return Err(Error::InvalidState(format!(
                    "{} has no primary key, so rows can't be added here. Use SQL instead.",
                    s.name
                )));
            }
            if set.is_empty() {
                return Ok(vec![match engine {
                    DbEngine::Postgres => format!("INSERT INTO {table} DEFAULT VALUES"),
                    _ => format!("INSERT INTO {table} () VALUES ()"),
                }]);
            }
            let (cols, vals): (Vec<String>, Vec<String>) = set.into_iter().unzip();
            Ok(vec![format!(
                "INSERT INTO {table} ({}) VALUES ({})",
                cols.join(", "),
                vals.join(", ")
            )])
        }
    }
}

pub(crate) fn delete_sql(
    engine: DbEngine,
    s: &DbTableStructure,
    key: &BTreeMap<String, String>,
) -> Result<Vec<String>> {
    if s.kind == DbTableKind::View {
        return Err(Error::InvalidState(format!(
            "{} is a view: change the tables it shows instead.",
            s.name
        )));
    }
    let table = sql::table(engine, s.schema.as_deref(), &s.name);
    let at = row_where(engine, s, key)?;
    Ok(vec![
        format!("SELECT COUNT(*) FROM {table} WHERE {at}"),
        format!("DELETE FROM {table} WHERE {at}"),
    ])
}

fn gone(sets: &[RawSet], key: bool) -> Result<()> {
    if key && text(&sets[0], 0, 0).as_deref() != Some("1") {
        return Err(Error::InvalidState(
            "That row isn't there any more (it was changed or deleted). Load the rows again."
                .into(),
        ));
    }
    Ok(())
}

pub(crate) async fn save(
    inner: &Arc<Inner>,
    t: &Target,
    schema: Option<&str>,
    table: &str,
    key: Option<&BTreeMap<String, String>>,
    values: &BTreeMap<String, Option<String>>,
) -> Result<()> {
    let engine = sql_engine(t)?;
    let s = structure(inner, t, schema, table).await?;
    let statements = save_sql(engine, &s, key, values)?;
    if key.is_some() {
        // Looked for first, so a row that's gone isn't reported as saved.
        let found = read(inner, t, &statements[..1]).await?;
        gone(&found, true)?;
        write(inner, t, &statements[1..]).await?;
    } else {
        write(inner, t, &statements).await?;
    }
    Ok(())
}

pub(crate) async fn delete(
    inner: &Arc<Inner>,
    t: &Target,
    schema: Option<&str>,
    table: &str,
    key: &BTreeMap<String, String>,
) -> Result<()> {
    let engine = sql_engine(t)?;
    let s = structure(inner, t, schema, table).await?;
    let statements = delete_sql(engine, &s, key)?;
    let found = read(inner, t, &statements[..1]).await?;
    gone(&found, true)?;
    write(inner, t, &statements[1..]).await?;
    Ok(())
}

/// A later page of one result of the SQL editor's statements: the statement and its
/// result (from 1), and the rows shown already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryPage {
    pub statement: u32,
    pub result: u32,
    pub offset: u64,
}

/// The SQL editor: the statements in `text`, checked, then run, their output read as it
/// comes with `max_rows` of each result kept. With `page`, read-only SQL runs again up
/// to that statement, for that result's rows from `offset` alone.
pub(crate) async fn query(
    inner: &Arc<Inner>,
    t: &Target,
    text: &str,
    write: bool,
    timeout: Duration,
    max_rows: usize,
    page: Option<QueryPage>,
) -> Result<DbQueryOutcome> {
    let engine = sql_engine(t)?;
    let statements = sql::split(engine, text).map_err(Error::InvalidState)?;
    if statements.is_empty() {
        return Err(Error::InvalidState("There's no SQL to run.".into()));
    }
    sql::check(engine, &statements, write).map_err(Error::InvalidState)?;
    let mut texts: Vec<String> = statements.into_iter().map(|s| s.text).collect();
    let count = texts.len();
    let at = match page {
        None => None,
        Some(_) if write => {
            return Err(Error::InvalidState(
                "Only read-only SQL is shown a page at a time: it runs again for each page.".into(),
            ));
        }
        Some(p) => {
            let statement = usize::try_from(p.statement).unwrap_or(usize::MAX);
            if statement == 0 || statement > count || p.result == 0 {
                return Err(Error::InvalidState(format!(
                    "There's no result {} of statement {} to show more of.",
                    p.result, p.statement
                )));
            }
            // The statements after it aren't needed.
            texts.truncate(statement);
            Some(PageAt {
                statement: statement - 1,
                set: usize::try_from(p.result - 1).unwrap_or(usize::MAX),
                offset: p.offset,
            })
        }
    };
    let keep = Keep {
        rows: max_rows,
        page: at,
    };
    let started = std::time::Instant::now();
    let ran = run::sql(inner, t, &texts, write, timeout, keep).await?;
    if let Some(e) = ran.error {
        return Err(Error::Other(e));
    }
    let ran_all = ran.stop.is_none();
    let mut results = Vec::new();
    for (n, s) in ran.statements.into_iter().enumerate() {
        let statement = u32::try_from(n + 1).unwrap_or(u32::MAX);
        if at.is_some_and(|p| p.statement != n) {
            continue;
        }
        if s.sets.is_empty() && at.is_none() {
            results.push(DbQueryResult {
                statement,
                result: 1,
                columns: Vec::new(),
                rows: Vec::new(),
                cells: Vec::new(),
                affected: s.rows.and_then(|r| u64::try_from(r).ok()),
                more: false,
                offset: 0,
                total: None,
            });
        }
        for (k, (set, seen)) in s.sets.into_iter().zip(s.seen).enumerate() {
            if at.is_some_and(|p| p.set != k) {
                continue;
            }
            let (rows, cells, _) = output::rows_of(&set, max_rows, &[]);
            let shown = rows.len() as u64;
            let complete = seen.complete || ran_all;
            results.push(DbQueryResult {
                statement,
                result: u32::try_from(k + 1).unwrap_or(u32::MAX),
                columns: set.columns,
                rows,
                cells,
                affected: None,
                more: seen.rows > seen.skipped + shown || !complete,
                offset: seen.skipped,
                total: complete.then_some(seen.rows),
            });
        }
    }
    if at.is_some() && results.is_empty() {
        let p = page.unwrap_or(QueryPage {
            statement: 0,
            result: 0,
            offset: 0,
        });
        return Err(Error::InvalidState(format!(
            "Statement {} has no result {} any more (its rows may have changed). Run it \
             again.",
            p.statement, p.result
        )));
    }
    Ok(DbQueryOutcome {
        results,
        statements: u32::try_from(count).unwrap_or(u32::MAX),
        user: t.user.clone(),
        read_only: !write,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

// Running queries (the admin's view, of this database's users only) ------------------

/// The users whose connections are shown: the database's own and its read-only one.
fn users_of(inner: &Inner, t: &Target) -> Vec<String> {
    let mut users = vec![t.database.user.clone()];
    if let Some(r) = inner.dbs.snapshot().reader(&t.database.id)
        && !r.removed
    {
        users.push(r.user.clone());
    }
    users
}

fn user_list(engine: DbEngine, users: &[String]) -> String {
    users
        .iter()
        .map(|u| match engine {
            DbEngine::Postgres => engines::pg_str(u),
            _ => engines::quote_str(u),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) async fn running(inner: &Arc<Inner>, t: &Target) -> Result<Vec<DbRunningQuery>> {
    let engine = sql_engine(t)?;
    let users = user_list(engine, &users_of(inner, t));
    // Tab-separated, the SQL as base64: it may hold tabs and line breaks.
    let statement = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => format!(
            "SELECT ID, USER, COMMAND, TIME, REPLACE(COALESCE(TO_BASE64(LEFT(INFO, 1000)), ''), \
             '\\n', '') FROM information_schema.PROCESSLIST WHERE USER IN ({users}) ORDER BY \
             TIME DESC;\n"
        ),
        _ => format!(
            "SELECT pid || E'\\t' || usename || E'\\t' || COALESCE(state, '') || E'\\t' || \
             COALESCE(EXTRACT(EPOCH FROM now() - COALESCE(query_start, backend_start))::bigint, \
             0) || E'\\t' || COALESCE(translate(encode(convert_to(left(query, 1000), 'UTF8'), \
             'base64'), E'\\n', ''), '') FROM pg_stat_activity WHERE usename IN ({users}) AND \
             datname = {} ORDER BY query_start;\n",
            engines::pg_str(&t.database.name)
        ),
    };
    let out = host::admin_sql(inner, &t.host, &statement, &[]).await?;
    Ok(parse_running(&out))
}

pub(crate) fn parse_running(out: &str) -> Vec<DbRunningQuery> {
    use base64::Engine as _;
    out.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 5 {
                return None;
            }
            let query = base64::engine::general_purpose::STANDARD
                .decode(f[4].trim())
                .ok()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .filter(|q| !q.is_empty());
            Some(DbRunningQuery {
                process: f[0].to_string(),
                user: f[1].to_string(),
                state: f[2].to_string(),
                seconds: f[3].trim().parse().unwrap_or(0),
                query,
            })
        })
        .collect()
}

/// Stops one running query of the database's users (its connection stays).
pub(crate) async fn kill(inner: &Arc<Inner>, t: &Target, process: &str) -> Result<()> {
    let engine = sql_engine(t)?;
    let id: u64 = process
        .trim()
        .parse()
        .map_err(|_| Error::InvalidState(format!("\"{process}\" isn't a connection.")))?;
    let users = user_list(engine, &users_of(inner, t));
    let gone = || Error::InvalidState("That query isn't running any more.".into());
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            let theirs = host::admin_sql(
                inner,
                &t.host,
                &format!(
                    "SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE ID = {id} AND \
                     USER IN ({users});\n"
                ),
                &[],
            )
            .await?;
            if theirs.trim() != "1" {
                return Err(gone());
            }
            host::admin_sql(inner, &t.host, &format!("KILL QUERY {id};\n"), &[])
                .await
                .map_err(|_| gone())?;
        }
        _ => {
            let out = host::admin_sql(
                inner,
                &t.host,
                &format!(
                    "SELECT pg_cancel_backend(pid) FROM pg_stat_activity WHERE pid = {id} AND \
                     usename IN ({users}) AND datname = {};\n",
                    engines::pg_str(&t.database.name)
                ),
                &[],
            )
            .await?;
            if out.trim() != "t" {
                return Err(gone());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::DbFilterOp;

    fn structure(pk: &[&str]) -> DbTableStructure {
        let col = |name: &str, binary: bool| DbColumn {
            name: name.into(),
            data_type: "x".into(),
            nullable: true,
            default: None,
            auto: false,
            binary,
        };
        DbTableStructure {
            name: "players".into(),
            schema: None,
            kind: DbTableKind::Table,
            columns: vec![col("uuid", false), col("name", false), col("skin", true)],
            primary_key: pk.iter().map(|s| s.to_string()).collect(),
            indexes: Vec::new(),
        }
    }

    #[test]
    fn pages_are_sorted_and_filtered() {
        let s = structure(&["uuid"]);
        let f = DbRowFilter {
            column: "name".into(),
            op: DbFilterOp::Contains,
            value: Some("50%_o'k".into()),
        };
        assert_eq!(
            rows_sql(DbEngine::Mariadb, &s, 100, 50, None, false, Some(&f)).unwrap(),
            "SELECT * FROM `players` WHERE `name` LIKE '%50\\\\%\\\\_o\\'k%' ORDER BY `uuid` ASC LIMIT 51 OFFSET 100"
        );
        assert_eq!(
            rows_sql(DbEngine::Postgres, &s, 0, 10, Some("name"), true, Some(&f)).unwrap(),
            "SELECT * FROM \"public\".\"players\" WHERE CAST(\"name\" AS text) ILIKE E'%50\\\\%\\\\_o''k%' ORDER BY \"name\" DESC LIMIT 11 OFFSET 0"
        );
        let null = DbRowFilter {
            column: "skin".into(),
            op: DbFilterOp::IsNull,
            value: None,
        };
        assert!(
            rows_sql(DbEngine::Mariadb, &s, 0, 1, None, false, Some(&null))
                .unwrap()
                .contains("WHERE `skin` IS NULL")
        );
        let eq = DbRowFilter {
            column: "skin".into(),
            op: DbFilterOp::Equals,
            value: Some("0x00ff".into()),
        };
        assert!(
            rows_sql(DbEngine::Mariadb, &s, 0, 1, None, false, Some(&eq))
                .unwrap()
                .contains("`skin` = X'00ff'")
        );
        // Only the table's own columns.
        assert!(rows_sql(DbEngine::Mariadb, &s, 0, 1, Some("x`y"), false, None).is_err());
        let none = DbRowFilter {
            column: "name".into(),
            op: DbFilterOp::Equals,
            value: None,
        };
        assert!(rows_sql(DbEngine::Mariadb, &s, 0, 1, None, false, Some(&none)).is_err());
    }

    #[test]
    fn rows_change_by_their_primary_key_only() {
        let s = structure(&["uuid"]);
        let key = BTreeMap::from([("uuid".to_string(), "a'1".to_string())]);
        let values = BTreeMap::from([
            ("name".to_string(), Some("Alex\nB".to_string())),
            ("skin".to_string(), None),
        ]);
        let sql = save_sql(DbEngine::Mariadb, &s, Some(&key), &values).unwrap();
        assert_eq!(
            sql[0],
            "SELECT COUNT(*) FROM `players` WHERE `uuid` = 'a\\'1'"
        );
        assert_eq!(
            sql[1],
            "UPDATE `players` SET `name` = 'Alex\\nB', `skin` = NULL WHERE `uuid` = 'a\\'1'"
        );
        let sql = save_sql(DbEngine::Postgres, &s, None, &values).unwrap();
        assert_eq!(
            sql,
            ["INSERT INTO \"public\".\"players\" (\"name\", \"skin\") VALUES (E'Alex\nB', NULL)"]
        );
        assert_eq!(
            save_sql(DbEngine::Postgres, &s, None, &BTreeMap::new()).unwrap(),
            ["INSERT INTO \"public\".\"players\" DEFAULT VALUES"]
        );
        assert_eq!(
            delete_sql(DbEngine::Postgres, &s, &key).unwrap()[1],
            "DELETE FROM \"public\".\"players\" WHERE \"uuid\" = E'a''1'"
        );
        // Every key column, and nothing else.
        let two = structure(&["uuid", "name"]);
        assert!(delete_sql(DbEngine::Mariadb, &two, &key).is_err());
        let extra = BTreeMap::from([
            ("uuid".to_string(), "a".to_string()),
            ("name".to_string(), "b".to_string()),
        ]);
        assert!(delete_sql(DbEngine::Mariadb, &s, &extra).is_err());
        // No primary key: refused.
        let none = structure(&[]);
        let e = delete_sql(DbEngine::Mariadb, &none, &key)
            .unwrap_err()
            .to_string();
        assert!(e.contains("no primary key"), "{e}");
        assert!(save_sql(DbEngine::Mariadb, &none, None, &values).is_err());
        // Unknown columns are refused, not quoted into SQL.
        let bad = BTreeMap::from([("nope".to_string(), Some("x".to_string()))]);
        assert!(save_sql(DbEngine::Mariadb, &s, Some(&key), &bad).is_err());
        let view = DbTableStructure {
            kind: DbTableKind::View,
            ..structure(&["uuid"])
        };
        assert!(save_sql(DbEngine::Mariadb, &view, Some(&key), &values).is_err());
    }

    #[test]
    fn running_queries_are_read() {
        let out = "12\tsmp\tQuery\t3\tU0VMRUNUIFNMRUVQKDEwKQ==\n13\tsmp_ro\tSleep\t0\t\nbad line\n";
        let found = parse_running(out);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].process, "12");
        assert_eq!(found[0].query.as_deref(), Some("SELECT SLEEP(10)"));
        assert_eq!(found[0].seconds, 3);
        assert_eq!(found[1].query, None);
    }
}

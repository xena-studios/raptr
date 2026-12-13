//! The database browser (decision 0010, stage 3): tables, rows and structure, the SQL
//! editor and running queries for MariaDB, MySQL and PostgreSQL, keys for Valkey,
//! collections, documents and finds for MongoDB, and each database's read-only user.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseTablesQuery {
    /// The database's id (`<host>/<name>`), from databases_list.
    pub id: String,
    /// Run as the database's read-only user (database_reader_add) instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbTableKind {
    Table,
    View,
}

/// A table or view in a database.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbTable {
    pub name: String,
    /// Its schema (PostgreSQL), when not `public`.
    pub schema: Option<String>,
    pub kind: DbTableKind,
    /// The engine's estimate of its rows (not an exact count).
    pub rows_estimate: Option<u64>,
    /// Bytes on disk, with its indexes.
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseTableQuery {
    /// The database's id, from databases_list.
    pub id: String,
    /// The table's name, from database_tables.
    pub table: String,
    /// Its schema, from database_tables (PostgreSQL; empty: `public`).
    #[serde(default)]
    pub schema: Option<String>,
    /// Run as the database's read-only user instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
}

/// A column of a table.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbColumn {
    pub name: String,
    /// Its type as the engine says it: `varchar(36)`, `bigint`.
    pub data_type: String,
    pub nullable: bool,
    /// Its default, as SQL.
    pub default: Option<String>,
    /// Filled in by the engine (auto increment, identity, generated).
    pub auto: bool,
    /// Holds bytes, not text: shown as hex (`0x…` for MariaDB and MySQL, `\x…` for PostgreSQL).
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbIndex {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
}

/// A table's structure.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbTableStructure {
    pub name: String,
    pub schema: Option<String>,
    pub kind: DbTableKind,
    pub columns: Vec<DbColumn>,
    /// Its primary key's columns; empty when it has none (then its rows can't be edited
    /// here).
    pub primary_key: Vec<String>,
    pub indexes: Vec<DbIndex>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbFilterOp {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    Greater,
    Less,
    IsNull,
    NotNull,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbRowFilter {
    /// The column to filter on.
    pub column: String,
    /// equals, not_equals, contains, starts_with, greater, less, is_null or not_null.
    pub op: DbFilterOp,
    /// What to compare with (not for is_null and not_null).
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseRowsQuery {
    /// The database's id, from databases_list.
    pub id: String,
    /// The table's name, from database_tables.
    pub table: String,
    /// Its schema (PostgreSQL; empty: `public`).
    #[serde(default)]
    pub schema: Option<String>,
    /// Rows to skip (default 0).
    #[serde(default)]
    pub offset: Option<u64>,
    /// How many rows (default 100, at most 500).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Sort by this column (default: the primary key).
    #[serde(default)]
    pub sort: Option<String>,
    /// Sort from the largest down.
    #[serde(default)]
    pub descending: bool,
    /// Only the rows that match.
    #[serde(default)]
    pub filter: Option<DbRowFilter>,
    /// Run as the database's read-only user instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
}

/// A cell that isn't plain text, or was cut short.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbCellNote {
    pub row: u32,
    pub column: u32,
    /// Bytes, not text (shown as hex, or as text with the bytes that aren't replaced).
    pub binary: bool,
    /// Cut short: too long to show whole (and so not editable here).
    pub cut: bool,
}

/// A page of a table's rows.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbRows {
    pub columns: Vec<String>,
    /// Each row's values, in `columns`' order; null is SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Cells that are bytes or cut short.
    pub cells: Vec<DbCellNote>,
    /// Its primary key's columns; empty when it has none (then rows can't be edited).
    pub primary_key: Vec<String>,
    pub offset: u64,
    /// There are more rows after these.
    pub more: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseRowSave {
    /// The database's id, from databases_list.
    pub id: String,
    /// The table's name, from database_tables. It needs a primary key.
    pub table: String,
    /// Its schema (PostgreSQL; empty: `public`).
    #[serde(default)]
    pub schema: Option<String>,
    /// The row to change, by its primary key's values (every primary key column); empty
    /// to add a new row.
    #[serde(default)]
    pub key: Option<BTreeMap<String, String>>,
    /// The columns to set and their values (null for SQL NULL). Columns left out keep
    /// their value (or get their default, for a new row).
    pub values: BTreeMap<String, Option<String>>,
    /// Must be true when an AI tool calls this: it changes data. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseRowDelete {
    /// The database's id, from databases_list.
    pub id: String,
    /// The table's name, from database_tables. It needs a primary key.
    pub table: String,
    /// Its schema (PostgreSQL; empty: `public`).
    #[serde(default)]
    pub schema: Option<String>,
    /// The row, by its primary key's values (every primary key column).
    pub key: BTreeMap<String, String>,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseQuery {
    /// The database's id, from databases_list (MariaDB, MySQL or PostgreSQL).
    pub id: String,
    /// SQL: one or more statements, separated by `;`.
    pub sql: String,
    /// Allow changes. Without it the SQL runs in a read-only transaction and anything
    /// that would change data is refused.
    #[serde(default)]
    pub write: bool,
    /// Run as the database's read-only user (database_reader_add) instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
    /// Stop it after this many seconds (default 30, at most 300).
    #[serde(default)]
    pub timeout_secs: Option<u32>,
    /// The most rows to return from each result (default 500, at most 5000).
    #[serde(default)]
    pub max_rows: Option<u32>,
    /// Only the next rows of one result that had more: the same SQL runs again
    /// (read-only only), up to that statement, and returns that result's rows from
    /// `offset`.
    #[serde(default)]
    pub page: Option<DbQueryPage>,
    /// Must be true when an AI tool runs it with write: it can change data. Ask the user
    /// first.
    #[serde(default)]
    pub confirm: bool,
}

/// Which rows of a query's result to return.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbQueryPage {
    /// The result's statement, from 1.
    pub statement: u32,
    /// Which of the statement's results, from 1.
    pub result: u32,
    /// Rows to skip: how many of the result were returned already.
    pub offset: u64,
}

/// What one statement returned (one result of it: a procedure can return several).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbQueryResult {
    /// Which statement it is, from 1.
    pub statement: u32,
    /// Which of the statement's results, from 1.
    pub result: u32,
    /// Its columns; empty when it returned no rows (or none came back to name them).
    pub columns: Vec<String>,
    /// Each row's values; null is SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Cells that are bytes or cut short.
    pub cells: Vec<DbCellNote>,
    /// Rows it changed, for statements that change rows.
    pub affected: Option<u64>,
    /// There are more rows after these: ask for them with page.
    pub more: bool,
    /// Where these rows start in the whole result (0 for the first page).
    pub offset: u64,
    /// How many rows the result has in all, when every one was read.
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbQueryOutcome {
    /// One per result, in order: a statement that changed rows has affected, one that
    /// returned rows has them.
    pub results: Vec<DbQueryResult>,
    /// How many statements ran.
    pub statements: u32,
    /// The user it ran as.
    pub user: String,
    /// It ran read-only (without write).
    pub read_only: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseQueriesQuery {
    /// The database's id, from databases_list (MariaDB, MySQL or PostgreSQL).
    pub id: String,
}

/// A connection of the database's users, and what it's running.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbRunningQuery {
    /// Pass it to database_query_kill.
    pub process: String,
    pub user: String,
    /// What it's doing: "Query", "Sleep", "active", "idle".
    pub state: String,
    /// For how long, in seconds.
    pub seconds: u64,
    /// The SQL it's running (the first 1000 characters).
    pub query: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseQueryKill {
    /// The database's id, from databases_list.
    pub id: String,
    /// The connection, from database_queries.
    pub process: String,
    /// Must be true when an AI tool calls this: a server's plugin may be waiting on it.
    /// Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseKeysQuery {
    /// The database's id, from databases_list (Valkey).
    pub id: String,
    /// Only keys matching this pattern (`*` any characters, `?` one; default `*`).
    #[serde(default)]
    pub pattern: Option<String>,
    /// Where to go on from: the cursor of the previous page (default: the start).
    #[serde(default)]
    pub cursor: Option<String>,
    /// About how many keys (default 100, at most 1000).
    #[serde(default)]
    pub count: Option<u32>,
    /// Run as the database's read-only user instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbKeyType {
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
    /// Another type (a module's), or gone meanwhile.
    Other,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbKey {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: DbKeyType,
    /// Milliseconds until it expires; empty when it doesn't.
    pub ttl_ms: Option<u64>,
    /// Its name has bytes that aren't text (shown replaced; it can't be changed here).
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbKeys {
    pub keys: Vec<DbKey>,
    /// Pass it back as cursor for the next page.
    pub cursor: String,
    /// Every key has been seen.
    pub done: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseKeyQuery {
    /// The database's id, from databases_list (Valkey).
    pub id: String,
    /// The key, from database_keys.
    pub key: String,
    /// Where to go on from, for hashes, lists, sets, sorted sets and streams: the next
    /// of the previous page (default: the start).
    #[serde(default)]
    pub cursor: Option<String>,
    /// About how many items (default 100, at most 1000).
    #[serde(default)]
    pub count: Option<u32>,
    /// Run as the database's read-only user instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
}

/// An item of a hash (field and value), list or set (value), sorted set (value and
/// score) or stream (entry id as field, its fields as value).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbKeyItem {
    pub field: Option<String>,
    pub value: String,
    pub score: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbKeyValue {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: DbKeyType,
    pub ttl_ms: Option<u64>,
    /// Its length: bytes of a string, items of the others.
    pub length: Option<u64>,
    /// A string's value.
    pub text: Option<String>,
    /// A page of the other types' items.
    pub items: Vec<DbKeyItem>,
    /// Pass it back as cursor for the next page; empty at the end.
    pub next: Option<String>,
    /// The string was cut short (it's longer than shown).
    pub cut: bool,
    /// The value has bytes that aren't text (shown replaced).
    pub binary: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseKeySet {
    /// The database's id, from databases_list (Valkey).
    pub id: String,
    /// The key: new, or one holding a string.
    pub key: String,
    /// Its new value (a string).
    pub value: String,
    /// Expire it after this many seconds; empty: never.
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    /// Must be true when an AI tool calls this: it changes data. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseKeyDelete {
    /// The database's id, from databases_list (Valkey).
    pub id: String,
    /// The key, from database_keys.
    pub key: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseDocumentsQuery {
    /// The database's id, from databases_list (MongoDB).
    pub id: String,
    /// The collection's name, from database_tables.
    pub collection: String,
    /// Only the documents that match this filter: a JSON object in MongoDB's extended
    /// JSON (`{"name": "Steve"}`, `{"age": {"$gt": 18}}`). Empty: all of them.
    #[serde(default)]
    pub filter: Option<String>,
    /// Sort by this JSON object (`{"_id": -1}`). Empty: by `_id`.
    #[serde(default)]
    pub sort: Option<String>,
    /// Documents to skip (default 0).
    #[serde(default)]
    pub offset: Option<u64>,
    /// How many documents (default 50, at most 500).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Run as the database's read-only user instead of its own user.
    #[serde(default)]
    pub as_reader: bool,
}

/// A MongoDB document, as extended JSON.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbDocument {
    /// Its `_id` in canonical extended JSON (`{"$oid": "…"}`, `{"$numberInt": "1"}`):
    /// pass it back as document_id to change or delete it. Empty when it has none (an
    /// aggregation's result).
    pub id: Option<String>,
    /// The document in relaxed extended JSON, indented, for reading.
    pub json: String,
    /// The document in canonical extended JSON (every type kept exactly), for editing:
    /// send it back changed to database_document_save. Empty when cut.
    pub canonical: Option<String>,
    /// Too big to show whole (cut short, and not editable here).
    pub cut: bool,
}

/// A page of a collection's documents.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbDocuments {
    pub documents: Vec<DbDocument>,
    pub offset: u64,
    /// There are more documents after these.
    pub more: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseDocumentSave {
    /// The database's id, from databases_list (MongoDB).
    pub id: String,
    /// The collection's name, from database_tables (a new one is made for a new
    /// document).
    pub collection: String,
    /// The document to replace, by its `_id` in canonical extended JSON (a document's id
    /// from database_documents); empty to add a new document.
    #[serde(default)]
    pub document_id: Option<String>,
    /// The whole document as an extended JSON object. Replacing, its `_id` (if given)
    /// must be the same; adding, MongoDB makes one when it has none.
    pub document: String,
    /// Must be true when an AI tool calls this: it changes data. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DbDocumentSaved {
    /// What happened: "Saved.", "Added."
    pub message: String,
    /// The document's `_id` in canonical extended JSON.
    pub document_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseDocumentDelete {
    /// The database's id, from databases_list (MongoDB).
    pub id: String,
    /// The collection's name, from database_tables.
    pub collection: String,
    /// The document's `_id` in canonical extended JSON, from database_documents.
    pub document_id: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseFind {
    /// The database's id, from databases_list (MongoDB).
    pub id: String,
    /// The collection to look in, from database_tables.
    pub collection: String,
    /// A find's filter: a JSON object in extended JSON (`{"age": {"$gt": 18}}`).
    #[serde(default)]
    pub filter: Option<String>,
    /// A find's projection: which fields to return (`{"name": 1, "_id": 0}`).
    #[serde(default)]
    pub projection: Option<String>,
    /// A find's sort (`{"age": -1}`).
    #[serde(default)]
    pub sort: Option<String>,
    /// An aggregation pipeline instead of a find: a JSON array of stages
    /// (`[{"$group": {"_id": "$type", "n": {"$sum": 1}}}]`). Stages that write ($out,
    /// $merge) are refused: finds are read-only.
    #[serde(default)]
    pub pipeline: Option<String>,
    /// The most documents to return (default 500, at most 5000).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Documents to skip: how many were returned already, for the next page of a find
    /// (or pipeline) that had more (default 0).
    #[serde(default)]
    pub offset: Option<u64>,
    /// Run as the database's read-only user that was added (database_reader_add); it
    /// runs read-only either way.
    #[serde(default)]
    pub as_reader: bool,
    /// Stop it after this many seconds (default 30, at most 300).
    #[serde(default)]
    pub timeout_secs: Option<u32>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbFindOutcome {
    pub documents: Vec<DbDocument>,
    /// There are more after these: ask for them with offset.
    pub more: bool,
    /// Where these start among all it found (0 for the first page).
    pub offset: u64,
    /// The user it ran as (a read-only one: finds can't change anything).
    pub user: String,
    pub elapsed_ms: u64,
}

/// A database's read-only user and how to reach the database as it from this computer,
/// without its password (database_reader_password has it).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabaseReader {
    pub user: String,
    pub host: String,
    pub port: u16,
    pub database: String,
    /// `mysql://user@host:port/database` (`postgres://…`, `redis://user@host:port`,
    /// `mongodb://…`), without the password.
    pub url: String,
    /// RFC 3339.
    pub created: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseReaderPasswordQuery {
    /// The database's id, from databases_list.
    pub id: String,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseReaderRotate {
    /// The database's id, from databases_list.
    pub id: String,
    /// Must be true when an AI tool calls this. Ask the user first: whatever signs in
    /// with the old password stops working.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseReaderRemove {
    /// The database's id, from databases_list.
    pub id: String,
    /// Must be true. Ask the user first: whatever signs in as it stops working.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

//! The database browser (decision 0010, stage 3): a database's tables, rows and
//! structure, the SQL editor and running queries (MariaDB, MySQL, PostgreSQL), its keys
//! (Valkey), its collections, documents and finds (MongoDB), and its read-only user.
//!
//! Everything runs as the database's own user or its read-only user, never the admin
//! (except listing and stopping the queries of those two users), by a client that runs
//! as `nobody` in the host's container: see `run`.
//!
//! - `sql`: statements split and checked, values and names quoted.
//! - `output`: the clients' output read exactly (NULL, bytes, line breaks).
//! - `stream`: the SQL clients' output read as it comes, a page of each result kept.
//! - `run`: signing in and running, with a time limit and an output cap.
//! - `tables`: tables, rows, row changes by primary key, the SQL editor, running queries.
//! - `keys`: Valkey's keys.
//! - `documents`: MongoDB's collections and documents, and finds.
//! - `readers`: read-only users.

pub mod documents;
pub mod keys;
pub mod output;
pub mod readers;
pub mod run;
pub mod sql;
pub mod stream;
pub mod tables;

use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

pub use documents::{DocumentPage, FindOptions};

use crate::protocol::{
    DatabaseReader, DbDocuments, DbFindOutcome, DbKeyValue, DbKeys, DbQueryOutcome, DbRowFilter,
    DbRows, DbRunningQuery, DbTable, DbTableStructure,
};
use crate::{Core, Result};

/// The SQL editor's time limit, by default and at most, in seconds.
pub const QUERY_TIMEOUT: u32 = 30;
pub const QUERY_TIMEOUT_MAX: u32 = 300;
/// Rows of each result shown at a time, by default and at most.
pub const QUERY_ROWS: u32 = 500;
pub const QUERY_ROWS_MAX: u32 = 5000;

/// What the browser needs to say where to look in a database.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub offset: u64,
    pub limit: Option<u32>,
    pub sort: Option<String>,
    pub descending: bool,
    pub filter: Option<DbRowFilter>,
}

/// How a query runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct QueryOptions {
    pub write: bool,
    pub as_reader: bool,
    pub timeout_secs: Option<u32>,
    pub max_rows: Option<u32>,
    /// A later page of one result (read-only only).
    pub page: Option<tables::QueryPage>,
}

impl Core {
    /// Runs `work` on the database `id` (its host started if it isn't running, and kept
    /// running meanwhile), signed in as `who`, then lets the host go.
    fn browse<T: Send + 'static, F>(
        &self,
        id: &str,
        who: impl Into<run::As>,
        work: impl FnOnce(std::sync::Arc<crate::server::Inner>, run::Target) -> F + Send + 'static,
    ) -> impl Future<Output = Result<T>> + 'static
    where
        F: Future<Output = Result<T>> + Send,
    {
        let (inner, id, who) = (self.inner.clone(), id.to_string(), who.into());
        self.spawn(async move {
            let t = run::target(&inner, &id, who).await?;
            let host = t.host.id.clone();
            // The target (and its hold on the host) is gone when the work is.
            let result = work(inner.clone(), t).await;
            crate::databases::host::release(&inner, &host);
            result
        })
    }

    /// The tables and views of a MariaDB, MySQL or PostgreSQL database.
    pub fn database_tables(
        &self,
        id: &str,
        as_reader: bool,
    ) -> impl Future<Output = Result<Vec<DbTable>>> + 'static {
        self.browse(id, as_reader, |inner, t| async move {
            tables::tables(&inner, &t).await
        })
    }

    /// A table's columns, primary key and indexes.
    pub fn database_table(
        &self,
        id: &str,
        schema: Option<String>,
        table: &str,
        as_reader: bool,
    ) -> impl Future<Output = Result<DbTableStructure>> + 'static {
        let table = table.to_string();
        self.browse(id, as_reader, move |inner, t| async move {
            tables::structure(&inner, &t, schema.as_deref(), &table).await
        })
    }

    /// A page of a table's rows, read-only.
    pub fn database_rows(
        &self,
        id: &str,
        schema: Option<String>,
        table: &str,
        page: Page,
        as_reader: bool,
    ) -> impl Future<Output = Result<DbRows>> + 'static {
        let table = table.to_string();
        self.browse(id, as_reader, move |inner, t| async move {
            let limit = page
                .limit
                .unwrap_or(tables::PAGE)
                .clamp(1, tables::PAGE_MAX);
            tables::rows(
                &inner,
                &t,
                schema.as_deref(),
                &table,
                page.offset,
                limit,
                page.sort.as_deref(),
                page.descending,
                page.filter.as_ref(),
            )
            .await
        })
    }

    /// Changes one row by its primary key (`key`), or adds one (no key).
    pub fn save_database_row(
        &self,
        id: &str,
        schema: Option<String>,
        table: &str,
        key: Option<BTreeMap<String, String>>,
        values: BTreeMap<String, Option<String>>,
    ) -> impl Future<Output = Result<()>> + 'static {
        let table = table.to_string();
        self.browse(id, false, move |inner, t| async move {
            tables::save(&inner, &t, schema.as_deref(), &table, key.as_ref(), &values).await
        })
    }

    /// Deletes one row by its primary key.
    pub fn delete_database_row(
        &self,
        id: &str,
        schema: Option<String>,
        table: &str,
        key: BTreeMap<String, String>,
    ) -> impl Future<Output = Result<()>> + 'static {
        let table = table.to_string();
        self.browse(id, false, move |inner, t| async move {
            tables::delete(&inner, &t, schema.as_deref(), &table, &key).await
        })
    }

    /// Runs SQL as the database's user (or its read-only user), read-only unless
    /// `write`, with a time limit, its output read as it comes and a page of each result
    /// kept (later pages with `page`). Read-only, it runs as the read-only user (made,
    /// not shown, when there's none).
    pub fn query_database(
        &self,
        id: &str,
        sql: &str,
        options: QueryOptions,
    ) -> impl Future<Output = Result<DbQueryOutcome>> + 'static {
        let text = sql.to_string();
        // Read-only SQL runs with read-only rights: whatever it says, it can't change
        // anything.
        let who = match (options.as_reader, options.write) {
            (true, _) => run::As::Reader,
            (false, false) => run::As::ReadOnly,
            (false, true) => run::As::Owner,
        };
        self.browse(id, who, move |inner, t| async move {
            let timeout = options
                .timeout_secs
                .unwrap_or(QUERY_TIMEOUT)
                .clamp(1, QUERY_TIMEOUT_MAX);
            let max_rows = options
                .max_rows
                .unwrap_or(QUERY_ROWS)
                .clamp(1, QUERY_ROWS_MAX);
            tables::query(
                &inner,
                &t,
                &text,
                options.write,
                Duration::from_secs(u64::from(timeout)),
                max_rows as usize,
                options.page,
            )
            .await
        })
    }

    /// The connections of the database's users (its own and its read-only one).
    pub fn database_queries(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Vec<DbRunningQuery>>> + 'static {
        self.browse(id, false, |inner, t| async move {
            if documents::is_mongo(&t) {
                return documents::running(&inner, &t).await;
            }
            tables::running(&inner, &t).await
        })
    }

    /// Stops a query of the database's users.
    pub fn kill_database_query(
        &self,
        id: &str,
        process: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let process = process.to_string();
        self.browse(id, false, move |inner, t| async move {
            if documents::is_mongo(&t) {
                return documents::kill(&inner, &t, &process).await;
            }
            tables::kill(&inner, &t, &process).await
        })
    }

    /// A page of a Valkey database's keys.
    pub fn database_keys(
        &self,
        id: &str,
        pattern: Option<String>,
        cursor: Option<String>,
        count: Option<u32>,
        as_reader: bool,
    ) -> impl Future<Output = Result<DbKeys>> + 'static {
        self.browse(id, as_reader, move |_, t| async move {
            let count = count.unwrap_or(keys::COUNT).clamp(1, keys::COUNT_MAX);
            keys::keys(&t, pattern.as_deref(), cursor.as_deref(), count).await
        })
    }

    /// A Valkey key's value, a page at a time.
    pub fn database_key(
        &self,
        id: &str,
        key: &str,
        cursor: Option<String>,
        count: Option<u32>,
        as_reader: bool,
    ) -> impl Future<Output = Result<DbKeyValue>> + 'static {
        let key = key.to_string();
        self.browse(id, as_reader, move |_, t| async move {
            let count = count.unwrap_or(keys::COUNT).clamp(1, keys::COUNT_MAX);
            keys::key(&t, &key, cursor.as_deref(), count).await
        })
    }

    pub fn set_database_key(
        &self,
        id: &str,
        key: &str,
        value: &str,
        ttl_secs: Option<u64>,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (key, value) = (key.to_string(), value.to_string());
        self.browse(id, false, move |_, t| async move {
            keys::set(&t, &key, &value, ttl_secs).await
        })
    }

    pub fn delete_database_key(
        &self,
        id: &str,
        key: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let key = key.to_string();
        self.browse(id, false, move |_, t| async move {
            keys::delete(&t, &key).await
        })
    }

    /// A page of a MongoDB collection's documents, read-only.
    pub fn database_documents(
        &self,
        id: &str,
        collection: &str,
        page: DocumentPage,
        as_reader: bool,
    ) -> impl Future<Output = Result<DbDocuments>> + 'static {
        let collection = collection.to_string();
        self.browse(id, as_reader, move |inner, t| async move {
            documents::documents(&inner, &t, &collection, &page).await
        })
    }

    /// Replaces one MongoDB document by its `_id` (canonical extended JSON), or adds one
    /// (no `_id`); the document's `_id`.
    pub fn save_database_document(
        &self,
        id: &str,
        collection: &str,
        document_id: Option<String>,
        document: &str,
    ) -> impl Future<Output = Result<String>> + 'static {
        let (collection, document) = (collection.to_string(), document.to_string());
        self.browse(id, false, move |inner, t| async move {
            documents::save(&inner, &t, &collection, document_id.as_deref(), &document).await
        })
    }

    /// Deletes one MongoDB document by its `_id`.
    pub fn delete_database_document(
        &self,
        id: &str,
        collection: &str,
        document_id: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (collection, document_id) = (collection.to_string(), document_id.to_string());
        self.browse(id, false, move |inner, t| async move {
            documents::delete(&inner, &t, &collection, &document_id).await
        })
    }

    /// A find or aggregation in a MongoDB collection, always as a read-only user (the one
    /// that was added with `as_reader`, else one made, not shown, for finds), with a time
    /// limit and a cap on the documents.
    pub fn find_database_documents(
        &self,
        id: &str,
        collection: &str,
        options: FindOptions,
    ) -> impl Future<Output = Result<DbFindOutcome>> + 'static {
        let collection = collection.to_string();
        let who = if options.as_reader {
            run::As::Reader
        } else {
            run::As::ReadOnly
        };
        self.browse(id, who, move |inner, t| async move {
            let timeout = options
                .timeout_secs
                .unwrap_or(QUERY_TIMEOUT)
                .clamp(1, QUERY_TIMEOUT_MAX);
            documents::find(
                &inner,
                &t,
                &collection,
                &options,
                Duration::from_secs(u64::from(timeout)),
            )
            .await
        })
    }

    /// The database's read-only user, if it has one.
    pub fn database_reader(&self, id: &str) -> Result<Option<DatabaseReader>> {
        readers::view(&self.inner, id)
    }

    pub fn database_reader_password(&self, id: &str) -> Result<String> {
        readers::password(&self.inner, id)
    }

    /// Gives the database a read-only user.
    pub fn add_database_reader(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<DatabaseReader>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { readers::add(&inner, &id).await })
    }

    pub fn rotate_database_reader(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { readers::rotate(&inner, &id).await })
    }

    pub fn remove_database_reader(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { readers::remove(&inner, &id).await })
    }
}

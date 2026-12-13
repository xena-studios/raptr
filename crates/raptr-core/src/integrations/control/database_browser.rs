//! The database browser's methods (decision 0010, stage 3): tables, rows, SQL, running
//! queries, Valkey keys, MongoDB documents and finds, and read-only users.

use serde_json::Value;

use crate::Core;
use crate::databases::browse::{DocumentPage, FindOptions, Page, QueryOptions};
use crate::protocol as p;

use super::methods::{confirm, confirm_if_ai, parse, reply};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "database_tables",
    "database_table",
    "database_rows",
    "database_row_save",
    "database_row_delete",
    "database_query",
    "database_queries",
    "database_query_kill",
    "database_keys",
    "database_key",
    "database_key_set",
    "database_key_delete",
    "database_documents",
    "database_document_save",
    "database_document_delete",
    "database_find",
    "database_reader",
    "database_reader_add",
    "database_reader_password",
    "database_reader_rotate",
    "database_reader_remove",
];

fn done(message: impl Into<String>) -> RpcResult {
    reply(p::Done {
        message: message.into(),
    })
}

/// `public` is PostgreSQL's schema when none is given.
fn schema(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "database_tables" => {
            let q: p::DatabaseTablesQuery = parse(params)?;
            reply(core.database_tables(&q.id, q.as_reader).await?)
        }
        "database_table" => {
            let q: p::DatabaseTableQuery = parse(params)?;
            reply(
                core.database_table(&q.id, schema(q.schema), &q.table, q.as_reader)
                    .await?,
            )
        }
        "database_rows" => {
            let q: p::DatabaseRowsQuery = parse(params)?;
            let page = Page {
                offset: q.offset.unwrap_or(0),
                limit: q.limit,
                sort: q.sort.filter(|s| !s.is_empty()),
                descending: q.descending,
                filter: q.filter,
            };
            reply(
                core.database_rows(&q.id, schema(q.schema), &q.table, page, q.as_reader)
                    .await?,
            )
        }
        "database_row_save" => {
            let q: p::DatabaseRowSave = parse(params)?;
            let what = if q.key.is_some() {
                format!(
                    "This changes a row of {} in the database {}.",
                    q.table, q.id
                )
            } else {
                format!("This adds a row to {} in the database {}.", q.table, q.id)
            };
            confirm_if_ai(q.confirm, &what)?;
            let added = q.key.is_none();
            core.save_database_row(&q.id, schema(q.schema), &q.table, q.key, q.values)
                .await?;
            done(if added { "Added." } else { "Saved." })
        }
        "database_row_delete" => {
            let q: p::DatabaseRowDelete = parse(params)?;
            confirm(
                q.confirm,
                &format!(
                    "This deletes a row of {} in the database {}.",
                    q.table, q.id
                ),
            )?;
            core.delete_database_row(&q.id, schema(q.schema), &q.table, q.key)
                .await?;
            done("Deleted.")
        }
        "database_query" => {
            let q: p::DatabaseQuery = parse(params)?;
            if q.write {
                confirm_if_ai(
                    q.confirm,
                    &format!(
                        "This runs SQL that can change data in the database {}.",
                        q.id
                    ),
                )?;
            }
            let options = QueryOptions {
                write: q.write,
                as_reader: q.as_reader,
                timeout_secs: q.timeout_secs,
                max_rows: q.max_rows,
                page: q.page.map(|p| crate::databases::browse::tables::QueryPage {
                    statement: p.statement,
                    result: p.result,
                    offset: p.offset,
                }),
            };
            reply(core.query_database(&q.id, &q.sql, options).await?)
        }
        "database_queries" => {
            let q: p::DatabaseQueriesQuery = parse(params)?;
            reply(core.database_queries(&q.id).await?)
        }
        "database_query_kill" => {
            let q: p::DatabaseQueryKill = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!("This stops a query running in the database {}.", q.id),
            )?;
            core.kill_database_query(&q.id, &q.process).await?;
            done("Stopped.")
        }
        "database_keys" => {
            let q: p::DatabaseKeysQuery = parse(params)?;
            reply(
                core.database_keys(&q.id, q.pattern, q.cursor, q.count, q.as_reader)
                    .await?,
            )
        }
        "database_key" => {
            let q: p::DatabaseKeyQuery = parse(params)?;
            reply(
                core.database_key(&q.id, &q.key, q.cursor, q.count, q.as_reader)
                    .await?,
            )
        }
        "database_key_set" => {
            let q: p::DatabaseKeySet = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!("This sets the key {} in the database {}.", q.key, q.id),
            )?;
            core.set_database_key(&q.id, &q.key, &q.value, q.ttl_secs)
                .await?;
            done("Saved.")
        }
        "database_key_delete" => {
            let q: p::DatabaseKeyDelete = parse(params)?;
            confirm(
                q.confirm,
                &format!("This deletes the key {} in the database {}.", q.key, q.id),
            )?;
            core.delete_database_key(&q.id, &q.key).await?;
            done("Deleted.")
        }
        "database_documents" => {
            let q: p::DatabaseDocumentsQuery = parse(params)?;
            let page = DocumentPage {
                filter: q.filter.filter(|s| !s.trim().is_empty()),
                sort: q.sort.filter(|s| !s.trim().is_empty()),
                offset: q.offset.unwrap_or(0),
                limit: q.limit,
            };
            reply(
                core.database_documents(&q.id, &q.collection, page, q.as_reader)
                    .await?,
            )
        }
        "database_document_save" => {
            let q: p::DatabaseDocumentSave = parse(params)?;
            let what = if q.document_id.is_some() {
                format!(
                    "This changes a document of {} in the database {}.",
                    q.collection, q.id
                )
            } else {
                format!(
                    "This adds a document to {} in the database {}.",
                    q.collection, q.id
                )
            };
            confirm_if_ai(q.confirm, &what)?;
            let added = q.document_id.is_none();
            let document_id = core
                .save_database_document(&q.id, &q.collection, q.document_id, &q.document)
                .await?;
            reply(p::DbDocumentSaved {
                message: if added { "Added." } else { "Saved." }.into(),
                document_id,
            })
        }
        "database_document_delete" => {
            let q: p::DatabaseDocumentDelete = parse(params)?;
            confirm(
                q.confirm,
                &format!(
                    "This deletes a document of {} in the database {}.",
                    q.collection, q.id
                ),
            )?;
            core.delete_database_document(&q.id, &q.collection, &q.document_id)
                .await?;
            done("Deleted.")
        }
        "database_find" => {
            let q: p::DatabaseFind = parse(params)?;
            let options = FindOptions {
                filter: q.filter.filter(|s| !s.trim().is_empty()),
                projection: q.projection.filter(|s| !s.trim().is_empty()),
                sort: q.sort.filter(|s| !s.trim().is_empty()),
                pipeline: q.pipeline.filter(|s| !s.trim().is_empty()),
                limit: q.limit,
                offset: q.offset.unwrap_or(0),
                as_reader: q.as_reader,
                timeout_secs: q.timeout_secs,
            };
            reply(
                core.find_database_documents(&q.id, &q.collection, options)
                    .await?,
            )
        }
        "database_reader" => {
            let q: p::DatabaseId = parse(params)?;
            reply(core.database_reader(&q.id)?)
        }
        "database_reader_add" => {
            let q: p::DatabaseId = parse(params)?;
            reply(core.add_database_reader(&q.id).await?)
        }
        "database_reader_password" => {
            let q: p::DatabaseReaderPasswordQuery = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This shows the password of the read-only user of the database {}.",
                    q.id
                ),
            )?;
            reply(p::DatabasePassword {
                password: core.database_reader_password(&q.id)?,
            })
        }
        "database_reader_rotate" => {
            let q: p::DatabaseReaderRotate = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This gives the read-only user of the database {} a new password: whatever \
                     signs in with the old one stops working.",
                    q.id
                ),
            )?;
            core.rotate_database_reader(&q.id).await?;
            done("New password set for the read-only user.")
        }
        "database_reader_remove" => {
            let q: p::DatabaseReaderRemove = parse(params)?;
            confirm(
                q.confirm,
                &format!(
                    "This removes the read-only user of the database {}: whatever signs in as \
                     it stops working.",
                    q.id
                ),
            )?;
            core.remove_database_reader(&q.id).await?;
            done("Removed.")
        }
        _ => Err(RpcError::new(RpcError::NO_METHOD, "no such method")),
    }
}

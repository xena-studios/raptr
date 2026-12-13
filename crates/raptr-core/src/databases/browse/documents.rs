//! MongoDB's collections and documents: listed, a page of documents, one document
//! replaced, added or deleted by its `_id`, and finds (a filter, projection, sort and
//! limit, or an aggregation pipeline). Everything as the database's own user, or its
//! read-only user: finds always run as the read-only one, so whatever they say they
//! can't change anything; changes go only through saving or deleting one document.
//!
//! The scripts `mongosh` runs are Raptr's own. What the person typed (a collection's
//! name, a filter, a document) goes in only as a JSON string literal, which
//! `EJSON.parse` reads as data: no text of theirs is ever JavaScript. Filters and
//! documents are checked as JSON here first, for a clear message.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::run::{self, Answer, SHORT, Target, mongo_print};
use crate::databases::{DbEngine, engines, host};
use crate::protocol::{
    DbDocument, DbDocuments, DbFindOutcome, DbRunningQuery, DbTable, DbTableKind,
};
use crate::server::Inner;
use crate::{Error, Result};

/// Documents per page, by default and at most.
pub const PAGE: u32 = 50;
pub const PAGE_MAX: u32 = 500;
/// A find's documents, by default and at most.
pub const FIND: u32 = 500;
pub const FIND_MAX: u32 = 5000;
/// The most of a document that's shown (its canonical form): bigger ones are cut, and
/// can't be edited here.
pub const DOCUMENT_MAX: usize = 256 * 1024;
/// The longest a collection's name may be.
const NAME_MAX: usize = 255;

pub(crate) fn is_mongo(t: &Target) -> bool {
    t.host.engine == DbEngine::Mongodb
}

fn mongo_only(t: &Target) -> Result<()> {
    if is_mongo(t) {
        Ok(())
    } else {
        Err(Error::InvalidState(
            "Only MongoDB databases have documents: browse its tables instead.".into(),
        ))
    }
}

/// A collection's name, as MongoDB takes it.
pub(crate) fn checked_collection(name: &str) -> Result<String> {
    let name = name.trim();
    let bad = |why: &str| {
        Err(Error::InvalidState(format!(
            "\"{name}\" won't do as a collection: {why}."
        )))
    };
    if name.is_empty() {
        return bad("give it a name");
    }
    if name.len() > NAME_MAX {
        return bad("it's too long");
    }
    if name.contains('\0') || name.contains('$') {
        return bad("it can't hold $ or a NUL character");
    }
    if name.starts_with("system.") {
        return bad("system. collections are MongoDB's own");
    }
    Ok(name.to_string())
}

/// What the person typed as `what`, which must be a JSON value of `kind`: the same text,
/// checked (MongoDB's extended JSON is JSON).
fn json_text(text: &str, what: &str, array: bool) -> Result<String> {
    let value: Value = serde_json::from_str(text).map_err(|e| {
        Error::InvalidState(format!(
            "The {what} isn't JSON ({e}). Write it as extended JSON: names and text in \
             double quotes, like {}.",
            if array {
                "[{\"$match\": {\"name\": \"Steve\"}}]"
            } else {
                "{\"name\": \"Steve\"}"
            }
        ))
    })?;
    let fits = if array {
        value.is_array()
    } else {
        value.is_object()
    };
    if let Some(key) = server_javascript(&value) {
        return Err(no_javascript(what, key));
    }
    if !fits {
        return Err(Error::InvalidState(format!(
            "The {what} must be {}.",
            if array {
                "a JSON array of stages: [ … ]"
            } else {
                "a JSON object: { … }"
            }
        )));
    }
    Ok(text.to_string())
}

/// What runs JavaScript in the server: refused here (and turned off in the engine,
/// `--noscripting`), so nothing typed into the browser runs code or eats the host's memory.
const SERVER_JAVASCRIPT: [&str; 4] = ["$where", "$function", "$accumulator", "$code"];

/// The first key anywhere in `value` that would run JavaScript in the server.
fn server_javascript(value: &Value) -> Option<&'static str> {
    match value {
        Value::Object(map) => map.iter().find_map(|(k, v)| {
            SERVER_JAVASCRIPT
                .iter()
                .find(|j| **j == k)
                .copied()
                .or_else(|| server_javascript(v))
        }),
        Value::Array(items) => items.iter().find_map(server_javascript),
        _ => None,
    }
}

fn no_javascript(what: &str, key: &str) -> Error {
    Error::InvalidState(format!(
        "The {what} uses {key}, which runs JavaScript in the database: Raptr doesn't run that. Use the query operators instead ($expr, $regex, $gt…)."
    ))
}

/// `text` (checked JSON) as JavaScript that makes it a value: `EJSON.parse("…")`, the
/// text a JSON string literal, so it's data whatever it holds.
pub(crate) fn ejson(text: &str) -> String {
    format!(
        "EJSON.parse({}, {{ relaxed: false }})",
        engines::js_str(text)
    )
}

/// The JavaScript that turns a document into what the app shows ([`DbDocument`]).
fn to_document_js() -> String {
    format!(
        "function raptrDoc(doc) {{\n\
         \x20 const canonical = EJSON.stringify(doc, {{ relaxed: false }});\n\
         \x20 const cut = canonical.length > {DOCUMENT_MAX};\n\
         \x20 let json = EJSON.stringify(doc, null, 2, {{ relaxed: true }});\n\
         \x20 if (cut) {{ json = json.slice(0, {DOCUMENT_MAX}); }}\n\
         \x20 const id = doc !== null && typeof doc === \"object\" && doc._id !== undefined\n\
         \x20   ? EJSON.stringify(doc._id, {{ relaxed: false }}) : null;\n\
         \x20 return {{ id: id, json: json, canonical: cut ? null : canonical, cut: cut }};\n\
         }}\n"
    )
}

fn documents_of(value: &Value) -> Vec<DbDocument> {
    value
        .as_array()
        .map(|docs| {
            docs.iter()
                .map(|d| DbDocument {
                    id: d["id"].as_str().map(str::to_string),
                    json: d["json"].as_str().unwrap_or_default().to_string(),
                    canonical: d["canonical"].as_str().map(str::to_string),
                    cut: d["cut"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Runs `body` as the target's user; its answer, or MongoDB's refusal as an error.
async fn run(inner: &Inner, t: &Target, body: &str, mark: &str, limit: Duration) -> Result<Value> {
    match run::mongo(inner, t, body, mark, limit).await? {
        Answer::Value(v) => Ok(v),
        Answer::Refused(why) => Err(Error::Other(why)),
    }
}

/// The database, as the script calls it.
fn database_js(t: &Target) -> String {
    format!(
        "const d = db.getSiblingDB({});\n",
        engines::js_str(&t.database.name)
    )
}

pub(crate) fn collections_js(t: &Target, mark: &str) -> String {
    let mut js = database_js(t);
    js.push_str(
        "const out = d.getCollectionInfos({}).filter(function (c) {\n\
         \x20 return !c.name.startsWith(\"system.\");\n\
         }).map(function (c) {\n\
         \x20 let count = null, size = null;\n\
         \x20 if (c.type !== \"view\") {\n\
         \x20   try { count = d.getCollection(c.name).estimatedDocumentCount(); } catch (e) { count = null; }\n\
         \x20   try {\n\
         \x20     const s = d.getCollection(c.name).aggregate([{ $collStats: { storageStats: {} } }]).toArray()[0].storageStats;\n\
         \x20     size = (s.storageSize || 0) + (s.totalIndexSize || 0);\n\
         \x20   } catch (e) { size = null; }\n\
         \x20 }\n\
         \x20 return { name: c.name, view: c.type === \"view\", count: count, size: size };\n\
         }).sort(function (a, b) { return a.name < b.name ? -1 : a.name > b.name ? 1 : 0; });\n",
    );
    js.push_str(&mongo_print(mark, "out"));
    js
}

/// The collections (and views) of the database.
pub(crate) async fn collections(inner: &Arc<Inner>, t: &Target) -> Result<Vec<DbTable>> {
    mongo_only(t)?;
    let mark = run::token();
    let value = run(inner, t, &collections_js(t, &mark), &mark, SHORT).await?;
    let number = |v: &Value| v.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64);
    Ok(value
        .as_array()
        .map(|list| {
            list.iter()
                .map(|c| DbTable {
                    name: c["name"].as_str().unwrap_or_default().to_string(),
                    schema: None,
                    kind: if c["view"].as_bool().unwrap_or(false) {
                        DbTableKind::View
                    } else {
                        DbTableKind::Table
                    },
                    rows_estimate: number(&c["count"]),
                    size_bytes: number(&c["size"]),
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Where to look in a collection.
#[derive(Debug, Clone, Default)]
pub struct DocumentPage {
    /// A filter, as extended JSON.
    pub filter: Option<String>,
    /// A sort, as extended JSON (default `{"_id": 1}`).
    pub sort: Option<String>,
    pub offset: u64,
    pub limit: Option<u32>,
}

pub(crate) fn documents_js(
    t: &Target,
    collection: &str,
    page: &DocumentPage,
    mark: &str,
) -> Result<String> {
    let collection = checked_collection(collection)?;
    let filter = match &page.filter {
        Some(f) => ejson(&json_text(f, "filter", false)?),
        None => "{}".into(),
    };
    let sort = match &page.sort {
        Some(s) => ejson(&json_text(s, "sort", false)?),
        None => "{ _id: 1 }".into(),
    };
    let limit = page.limit.unwrap_or(PAGE).clamp(1, PAGE_MAX);
    let mut js = database_js(t);
    js.push_str(&to_document_js());
    js.push_str(&format!(
        "const docs = d.getCollection({}).find({filter}).sort({sort}).skip({}).limit({})\
         .maxTimeMS({}).toArray();\n",
        engines::js_str(&collection),
        page.offset,
        u64::from(limit) + 1,
        SHORT.as_millis(),
    ));
    js.push_str(&mongo_print(
        mark,
        &format!("{{ more: docs.length > {limit}, docs: docs.slice(0, {limit}).map(raptrDoc) }}"),
    ));
    Ok(js)
}

/// A page of a collection's documents.
pub(crate) async fn documents(
    inner: &Arc<Inner>,
    t: &Target,
    collection: &str,
    page: &DocumentPage,
) -> Result<DbDocuments> {
    mongo_only(t)?;
    let mark = run::token();
    let js = documents_js(t, collection, page, &mark)?;
    let value = run(inner, t, &js, &mark, SHORT).await?;
    Ok(DbDocuments {
        documents: documents_of(&value["docs"]),
        offset: page.offset,
        more: value["more"].as_bool().unwrap_or(false),
    })
}

pub(crate) fn save_js(
    t: &Target,
    collection: &str,
    document_id: Option<&str>,
    document: &str,
    mark: &str,
) -> Result<String> {
    let collection = checked_collection(collection)?;
    let document = json_text(document, "document", false)?;
    let mut js = database_js(t);
    js.push_str(&format!(
        "const c = d.getCollection({});\nconst doc = {};\n",
        engines::js_str(&collection),
        ejson(&document)
    ));
    match document_id {
        Some(id) => {
            let id = json_text_any(id)?;
            js.push_str(&format!(
                "const id = {};\n\
                 if (doc._id !== undefined && EJSON.stringify(doc._id, {{ relaxed: false }}) !== \
                 EJSON.stringify(id, {{ relaxed: false }})) {{\n\
                 \x20 throw new Error(\"A document's _id can't be changed: add it as a new document instead.\");\n\
                 }}\n\
                 doc._id = id;\n\
                 const r = c.replaceOne({{ _id: {{ $eq: id }} }}, doc);\n\
                 if (r.matchedCount === 0) {{ throw new Error(\"That document isn't there any more.\"); }}\n",
                ejson(&id)
            ));
            js.push_str(&mongo_print(
                mark,
                "EJSON.stringify(id, { relaxed: false })",
            ));
        }
        None => {
            js.push_str("const r = c.insertOne(doc);\n");
            js.push_str(&mongo_print(
                mark,
                "EJSON.stringify(r.insertedId, { relaxed: false })",
            ));
        }
    }
    Ok(js)
}

/// An `_id` as given back: any JSON value (an object like `{"$oid": …}`, a string, a
/// number).
fn json_text_any(text: &str) -> Result<String> {
    let value = serde_json::from_str::<Value>(text)
        .map_err(|_| Error::InvalidState("That document's _id isn't extended JSON.".into()))?;
    if let Some(key) = server_javascript(&value) {
        return Err(no_javascript("_id", key));
    }
    Ok(text.to_string())
}

/// Replaces one document by its `_id` (canonical extended JSON), or adds one; its `_id`.
pub(crate) async fn save(
    inner: &Arc<Inner>,
    t: &Target,
    collection: &str,
    document_id: Option<&str>,
    document: &str,
) -> Result<String> {
    mongo_only(t)?;
    let mark = run::token();
    let js = save_js(t, collection, document_id, document, &mark)?;
    let value = run(inner, t, &js, &mark, SHORT).await?;
    Ok(value.as_str().unwrap_or_default().to_string())
}

pub(crate) fn delete_js(
    t: &Target,
    collection: &str,
    document_id: &str,
    mark: &str,
) -> Result<String> {
    let collection = checked_collection(collection)?;
    let id = json_text_any(document_id)?;
    let mut js = database_js(t);
    js.push_str(&format!(
        "const r = d.getCollection({}).deleteOne({{ _id: {{ $eq: {} }} }});\n\
         if (r.deletedCount === 0) {{ throw new Error(\"That document isn't there any more.\"); }}\n",
        engines::js_str(&collection),
        ejson(&id)
    ));
    js.push_str(&mongo_print(mark, "r.deletedCount"));
    Ok(js)
}

pub(crate) async fn delete(
    inner: &Arc<Inner>,
    t: &Target,
    collection: &str,
    document_id: &str,
) -> Result<()> {
    mongo_only(t)?;
    let mark = run::token();
    let js = delete_js(t, collection, document_id, &mark)?;
    run(inner, t, &js, &mark, SHORT).await.map(|_| ())
}

/// A find, or an aggregation.
#[derive(Debug, Clone, Default)]
pub struct FindOptions {
    pub filter: Option<String>,
    pub projection: Option<String>,
    pub sort: Option<String>,
    pub pipeline: Option<String>,
    pub limit: Option<u32>,
    /// Documents to skip (a page after the first).
    pub offset: u64,
    pub as_reader: bool,
    pub timeout_secs: Option<u32>,
}

/// Stages that write (refused here, and by the read-only user's rights anyway).
fn writes(pipeline: &Value) -> bool {
    pipeline.as_array().is_some_and(|stages| {
        stages.iter().any(|s| {
            s.as_object()
                .is_some_and(|o| o.contains_key("$out") || o.contains_key("$merge"))
        })
    })
}

pub(crate) fn find_js(
    t: &Target,
    collection: &str,
    options: &FindOptions,
    timeout: Duration,
    mark: &str,
) -> Result<String> {
    let collection = checked_collection(collection)?;
    let limit = options.limit.unwrap_or(FIND).clamp(1, FIND_MAX);
    let ms = timeout.as_millis();
    let c = format!("d.getCollection({})", engines::js_str(&collection));
    let mut js = database_js(t);
    js.push_str(&to_document_js());
    match &options.pipeline {
        Some(p) => {
            let p = json_text(p, "pipeline", true)?;
            let parsed: Value = serde_json::from_str(&p).unwrap_or_default();
            if writes(&parsed) {
                return Err(Error::InvalidState(
                    "Finds are read-only: $out and $merge would write. Change documents one at a \
                     time instead."
                        .into(),
                ));
            }
            if options.filter.is_some() || options.projection.is_some() || options.sort.is_some() {
                return Err(Error::InvalidState(
                    "Give a pipeline, or a filter, projection and sort: not both.".into(),
                ));
            }
            js.push_str(&format!(
                "const docs = {c}.aggregate({}.concat([{{ $skip: {} }}, {{ $limit: {} }}]), {{ maxTimeMS: {ms}, comment: {} }}).toArray();\n",
                ejson(&p),
                options.offset,
                u64::from(limit) + 1,
                engines::js_str(mark),
            ));
        }
        None => {
            let part = |text: &Option<String>, what: &str| -> Result<String> {
                Ok(match text {
                    Some(t) => ejson(&json_text(t, what, false)?),
                    None => "{}".into(),
                })
            };
            js.push_str(&format!(
                "const docs = {c}.find({}, {}).sort({}).skip({}).limit({}).maxTimeMS({ms}).comment({}).toArray();\n",
                part(&options.filter, "filter")?,
                part(&options.projection, "projection")?,
                part(&options.sort, "sort")?,
                options.offset,
                u64::from(limit) + 1,
                engines::js_str(mark),
            ));
        }
    }
    js.push_str(&mongo_print(
        mark,
        &format!("{{ more: docs.length > {limit}, docs: docs.slice(0, {limit}).map(raptrDoc) }}"),
    ));
    Ok(js)
}

/// A find or aggregation, read-only: the target is a read-only user.
pub(crate) async fn find(
    inner: &Arc<Inner>,
    t: &Target,
    collection: &str,
    options: &FindOptions,
    timeout: Duration,
) -> Result<DbFindOutcome> {
    mongo_only(t)?;
    let mark = run::token();
    let js = find_js(t, collection, options, timeout, &mark)?;
    let started = std::time::Instant::now();
    let value = run(inner, t, &js, &mark, timeout).await.map_err(|e| {
        let text = e.to_string();
        if text.contains("not authorized") || text.contains("Unauthorized") {
            Error::Other(format!(
                "{}. Finds are read-only: change documents one at a time instead.",
                text.trim_end_matches('.')
            ))
        } else if text.contains("MaxTimeMSExpired") || text.contains("time limit") {
            Error::Other(format!(
                "It ran longer than {} seconds, so it was stopped.",
                timeout.as_secs()
            ))
        } else {
            e
        }
    })?;
    Ok(DbFindOutcome {
        documents: documents_of(&value["docs"]),
        more: value["more"].as_bool().unwrap_or(false),
        offset: options.offset,
        user: t.user.clone(),
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

// Running operations (the admin's view, of this database's users only) ---------------

fn users_js(inner: &Inner, t: &Target) -> String {
    let mut users = vec![t.database.user.clone()];
    if let Some(r) = inner.dbs.snapshot().reader(&t.database.id)
        && !r.removed
    {
        users.push(r.user.clone());
    }
    serde_json::to_string(&users).expect("strings are JSON")
}

/// The operations of the database's users: `opid<TAB>user<TAB>op<TAB>seconds<TAB>base64`
/// lines, as [`super::tables::parse_running`] reads them.
pub(crate) async fn running(inner: &Arc<Inner>, t: &Target) -> Result<Vec<DbRunningQuery>> {
    mongo_only(t)?;
    let js = format!(
        "db.getSiblingDB(\"admin\").aggregate([{{ $currentOp: {{ allUsers: true }} }}, {{ $match: {{\n\
         \x20 \"effectiveUsers.user\": {{ $in: {users} }}, \"effectiveUsers.db\": {db} }} }}]).forEach(function (op) {{\n\
         \x20 const what = JSON.stringify(op.command || {{}}).slice(0, 1000);\n\
         \x20 print([op.opid, op.effectiveUsers[0].user, op.op || \"\", op.secs_running || 0,\n\
         \x20   Buffer.from(what).toString(\"base64\")].join(\"\\t\"));\n\
         }});\n",
        users = users_js(inner, t),
        db = engines::js_str(&t.database.name),
    );
    let out = host::admin_sql(inner, &t.host, &js, &[]).await?;
    Ok(super::tables::parse_running(&out))
}

/// Stops one operation of the database's users.
pub(crate) async fn kill(inner: &Arc<Inner>, t: &Target, process: &str) -> Result<()> {
    mongo_only(t)?;
    let id: i64 = process
        .trim()
        .parse()
        .map_err(|_| Error::InvalidState(format!("\"{process}\" isn't an operation.")))?;
    let js = format!(
        "const ops = db.getSiblingDB(\"admin\").aggregate([{{ $currentOp: {{ allUsers: true }} }}, {{ $match: {{\n\
         \x20 opid: {id}, \"effectiveUsers.user\": {{ $in: {users} }}, \"effectiveUsers.db\": {db} }} }}]).toArray();\n\
         if (ops.length === 1) {{ db.killOp({id}); }}\n\
         print(ops.length);\n",
        users = users_js(inner, t),
        db = engines::js_str(&t.database.name),
    );
    let out = host::admin_sql(inner, &t.host, &js, &[]).await?;
    if out.trim().lines().last() != Some("1") {
        return Err(Error::InvalidState(
            "That operation isn't running any more.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::databases::{Database, DbHost};

    fn target() -> Target {
        Target {
            host: DbHost {
                id: "mongodb".into(),
                name: "MongoDB".into(),
                engine: DbEngine::Mongodb,
                version: "8.0".into(),
                port: 19017,
                ..DbHost::test()
            },
            database: Database {
                id: "mongodb/shop".into(),
                host: "mongodb".into(),
                name: "shop".into(),
                user: "shop".into(),
                created: String::new(),
            },
            user: "shop_ro".into(),
            password: "Secret123".into(),
            container: "c".into(),
            _busy: None,
        }
    }

    /// Every string literal in `js` (JSON-escaped, as Raptr writes them), so a test can
    /// tell text that's only data from code.
    fn literals(js: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = js.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'"' {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] != b'"' {
                    if bytes[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                let lit = &js[i..=j.min(js.len() - 1)];
                out.push(serde_json::from_str::<String>(lit).unwrap_or_default());
                i = j + 1;
            } else {
                i += 1;
            }
        }
        out
    }

    /// `js` with its string literals blanked: what's left is all the code there is.
    fn code_of(js: &str) -> String {
        let mut out = String::new();
        let mut chars = js.chars();
        while let Some(c) = chars.next() {
            if c == '"' {
                out.push_str("\"\"");
                while let Some(n) = chars.next() {
                    if n == '\\' {
                        chars.next();
                    } else if n == '"' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    const ATTACKS: &[&str] = &[
        "\"); db.dropDatabase(); (\"",
        "'); db.dropDatabase(); ('",
        "`${db.dropDatabase()}`",
        "\\\"); db.dropDatabase(); //",
        "\u{2028}db.dropDatabase()\u{2029}",
        "</script>db.dropDatabase()",
    ];

    #[test]
    fn what_people_type_is_only_ever_a_json_string() {
        let t = target();
        let clean = code_of(&documents_js(&t, "items", &DocumentPage::default(), "m").unwrap());
        for attack in ATTACKS {
            // As a collection's name (refused when MongoDB wouldn't take it).
            if let Ok(js) = documents_js(&t, attack, &DocumentPage::default(), "m") {
                assert!(!code_of(&js).contains("dropDatabase"), "{js}");
                assert!(literals(&js).contains(&attack.trim().to_string()), "{js}");
                assert_eq!(code_of(&js), clean);
            } else {
                assert!(attack.contains('$'), "{attack}");
            }
            // Inside a filter's text, a document's and an _id's.
            let filter = serde_json::json!({ "name": attack }).to_string();
            let page = DocumentPage {
                filter: Some(filter.clone()),
                ..Default::default()
            };
            let js = documents_js(&t, "items", &page, "m").unwrap();
            assert!(!code_of(&js).contains("dropDatabase"), "{js}");
            assert!(literals(&js).contains(&filter));
            let js = save_js(
                &t,
                "items",
                Some(&serde_json::json!(attack).to_string()),
                &filter,
                "m",
            )
            .unwrap();
            assert!(!code_of(&js).contains("dropDatabase"), "{js}");
            let js = delete_js(&t, "items", &serde_json::json!(attack).to_string(), "m").unwrap();
            assert!(!code_of(&js).contains("dropDatabase"), "{js}");
            let options = FindOptions {
                filter: Some(filter.clone()),
                projection: Some(filter.clone()),
                sort: Some(filter.clone()),
                ..Default::default()
            };
            let js = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap();
            assert!(!code_of(&js).contains("dropDatabase"), "{js}");
            let pipeline = serde_json::json!([{ "$match": { "x": attack } }]).to_string();
            let options = FindOptions {
                pipeline: Some(pipeline),
                ..Default::default()
            };
            let js = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap();
            assert!(!code_of(&js).contains("dropDatabase"), "{js}");
        }
    }

    #[test]
    fn javascript_is_refused_where_json_is_wanted() {
        let t = target();
        for not_json in [
            "{ name: \"Steve\" }",
            "db.dropDatabase()",
            "{\"a\": 1}); db.dropDatabase(); ({",
            "function () { return 1; }",
            "{\"a\": ObjectId(\"5f1d7f\")}",
        ] {
            let page = DocumentPage {
                filter: Some(not_json.into()),
                ..Default::default()
            };
            assert!(documents_js(&t, "items", &page, "m").is_err(), "{not_json}");
            assert!(
                save_js(&t, "items", None, not_json, "m").is_err(),
                "{not_json}"
            );
        }
        // The wrong kind of JSON.
        assert!(save_js(&t, "items", None, "[1, 2]", "m").is_err());
        let options = FindOptions {
            pipeline: Some("{\"$match\": {}}".into()),
            ..Default::default()
        };
        assert!(find_js(&t, "items", &options, Duration::from_secs(5), "m").is_err());
    }

    #[test]
    fn server_javascript_is_refused_everywhere() {
        let t = target();
        let filters = [
            "{\"$where\": \"sleep(100000)\"}",
            "{\"$expr\": {\"$function\": {\"body\": \"function(){}\", \"args\": [], \"lang\": \"js\"}}}",
            "{\"a\": {\"\\u0024where\": \"1\"}}",
            "{\"code\": {\"$code\": \"while(true){}\"}}",
        ];
        for f in filters {
            let page = DocumentPage {
                filter: Some(f.into()),
                ..Default::default()
            };
            let e = documents_js(&t, "items", &page, "m")
                .unwrap_err()
                .to_string();
            assert!(e.contains("runs JavaScript"), "{f}: {e}");
            let options = FindOptions {
                filter: Some(f.into()),
                ..Default::default()
            };
            assert!(find_js(&t, "items", &options, Duration::from_secs(5), "m").is_err());
            assert!(save_js(&t, "items", None, f, "m").is_err(), "{f}");
            assert!(delete_js(&t, "items", f, "m").is_err(), "{f}");
        }
        let pipeline = "[{\"$group\": {\"_id\": null, \"x\": {\"$accumulator\": {\"init\": \"function(){}\"}}}}]";
        let options = FindOptions {
            pipeline: Some(pipeline.into()),
            ..Default::default()
        };
        let e = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap_err();
        assert!(e.to_string().contains("$accumulator"), "{e}");
        // The names as plain text are fine.
        let page = DocumentPage {
            filter: Some("{\"note\": \"$where\"}".into()),
            ..Default::default()
        };
        assert!(documents_js(&t, "items", &page, "m").is_ok());
    }

    #[test]
    fn finds_never_write() {
        let t = target();
        for stage in ["$out", "$merge"] {
            let options = FindOptions {
                pipeline: Some(format!("[{{\"{stage}\": \"other\"}}]")),
                ..Default::default()
            };
            let e = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap_err();
            assert!(e.to_string().contains("read-only"), "{e}");
        }
        let options = FindOptions {
            pipeline: Some("[{\"$group\": {\"_id\": \"$type\"}}]".into()),
            ..Default::default()
        };
        let js = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap();
        assert!(js.contains(".aggregate(EJSON.parse("), "{js}");
        assert!(js.contains("maxTimeMS: 5000"), "{js}");
        assert!(js.contains("{ $skip: 0 }, { $limit: 501 }"), "{js}");
        let options = FindOptions {
            filter: Some("{\"a\": {\"$gt\": 1}}".into()),
            limit: Some(10),
            ..Default::default()
        };
        let js = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap();
        assert!(
            js.contains(".find(EJSON.parse(\"{\\\"a\\\": {\\\"$gt\\\": 1}}\""),
            "{js}"
        );
        assert!(
            js.contains(".skip(0).limit(11).maxTimeMS(5000).comment(\"m\")"),
            "{js}"
        );
        // The next page.
        let options = FindOptions {
            offset: 10,
            limit: Some(10),
            ..Default::default()
        };
        let js = find_js(&t, "items", &options, Duration::from_secs(5), "m").unwrap();
        assert!(js.contains(".skip(10).limit(11)"), "{js}");
    }

    #[test]
    fn collection_names_are_checked() {
        assert_eq!(checked_collection(" items ").unwrap(), "items");
        assert!(checked_collection("").is_err());
        assert!(checked_collection("system.users").is_err());
        assert!(checked_collection("a$b").is_err());
        assert!(checked_collection("a\0b").is_err());
        assert!(checked_collection(&"x".repeat(256)).is_err());
        // Anything else is MongoDB's to take, as text.
        assert!(checked_collection("player data.v2").is_ok());
    }

    #[test]
    fn replacing_keeps_the_id() {
        let t = target();
        let js = save_js(
            &t,
            "items",
            Some("{\"$oid\": \"5f1d7f2a9b1e8a3c4d5e6f70\"}"),
            "{\"n\": 1}",
            "m",
        )
        .unwrap();
        // An _id is compared as a value, never read as an operator ({"$ne": null}).
        assert!(js.contains("replaceOne({ _id: { $eq: id } }, doc)"), "{js}");
        let del = delete_js(&t, "items", "{\"$ne\": null}", "m").unwrap();
        assert!(
            del.contains("deleteOne({ _id: { $eq: EJSON.parse("),
            "{del}"
        );
        assert!(js.contains("can't be changed"));
        let js = save_js(&t, "items", None, "{\"n\": 1}", "m").unwrap();
        assert!(js.contains("insertOne(doc)"));
    }
}

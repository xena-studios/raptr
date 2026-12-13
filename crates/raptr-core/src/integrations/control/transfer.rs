//! Chunked file transfer: uploads into a server's folder or the staging folder, and
//! downloads a piece at a time (see [`crate::storage::files::upload`]).

use base64::Engine as _;
use serde_json::Value;

use crate::protocol as p;
use crate::storage::files::upload;

use super::methods::{parse, reply, server};
use super::{Ctx, RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "file_upload_begin",
    "staging_upload_begin",
    "file_upload_chunk",
    "file_upload_end",
    "file_upload_abort",
    "file_download",
];

fn failed(e: impl std::fmt::Display) -> RpcError {
    RpcError::new(RpcError::FAILED, e.to_string())
}

/// Runs blocking file work off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> crate::Result<T> + Send + 'static,
) -> Result<T, RpcError> {
    Ok(tokio::task::spawn_blocking(work).await.map_err(failed)??)
}

/// Uploads belong to the caller who began them (and, through its target, to that
/// server): another caller's chunk, end or abort finds no such upload.
pub(super) async fn dispatch(
    ctx: &Ctx,
    caller: &super::Caller,
    method: &str,
    params: &Value,
) -> RpcResult {
    let core = &ctx.core;
    let paths = core.paths();
    let owner = caller.key();
    let (uploads, paths_owned) = (ctx.uploads.clone(), paths.clone());
    match method {
        "file_upload_begin" => {
            let q: p::FileUploadBegin = parse(params)?;
            server(core, &q.id)?;
            let (id, path, size, overwrite) = (q.id, q.path.clone(), q.size, q.overwrite);
            let upload =
                blocking(move || uploads.begin(&paths_owned, &owner, &id, &path, size, overwrite))
                    .await?;
            reply(p::UploadStarted {
                upload,
                chunk_size: p::CHUNK_BYTES,
                path: q.path,
            })
        }
        "staging_upload_begin" => {
            let q: p::StagingUploadBegin = parse(params)?;
            let (upload, path) =
                blocking(move || uploads.begin_staged(&paths_owned, &owner, &q.name, q.size))
                    .await?;
            reply(p::UploadStarted {
                upload,
                chunk_size: p::CHUNK_BYTES,
                path: path.display().to_string(),
            })
        }
        "file_upload_chunk" => {
            let q: p::FileUploadChunk = parse(params)?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(q.data.as_bytes())
                .map_err(|_| RpcError::params("\"data\" isn't base64"))?;
            let received =
                blocking(move || uploads.chunk(&owner, &q.upload, q.offset, &bytes)).await?;
            reply(p::UploadProgress { received })
        }
        "file_upload_end" => {
            let q: p::FileUploadEnd = parse(params)?;
            // Hashing a big file takes a moment: off the async threads.
            let path =
                blocking(move || uploads.end(&paths_owned, &owner, &q.upload, &q.sha256)).await?;
            reply(p::UploadDone { path })
        }
        "file_upload_abort" => {
            let q: p::UploadRef = parse(params)?;
            reply(p::UploadAborted {
                aborted: ctx.uploads.abort(&owner, &q.upload),
            })
        }
        "file_download" => {
            let q: p::FileDownload = parse(params)?;
            server(core, &q.id)?;
            let piece = upload::download(paths, &q.id, &q.path, q.offset, q.length)?;
            reply(p::FileChunk {
                data: base64::engine::general_purpose::STANDARD.encode(&piece.bytes),
                size: piece.size,
                eof: piece.eof,
            })
        }
        _ => unreachable!("only METHODS come here"),
    }
}

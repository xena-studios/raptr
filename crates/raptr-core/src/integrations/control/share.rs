//! Servers coming and going as files: a server from a Modrinth modpack (or a `.mrpack`
//! file), a server exported as a `.zip` to import elsewhere, and its log shared on
//! mclo.gs.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::Value;

use crate::minecraft::modpack::{ModpackPlan, Sort};
use crate::protocol as p;
use crate::server::tools::SHARE_LINES;
use crate::storage::files::upload;
use crate::{Core, NewServer};

use super::methods::{confirm_if_ai, is_ai, parse, reply, server};
use super::{CONSOLE_KEEP, Ctx, RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "modpacks_search",
    "modpack_versions",
    "modpack_plan",
    "modpack_create",
    "server_export",
    "export_download",
    "share_log_preview",
    "share_log",
];

/// A pack file can carry mods of its own (in its overrides), which run on the machine.
const PACK_FILE_RUNS: &str =
    "This modpack file can carry mods of its own, which run on this computer.";

async fn plan_of(
    core: &Core,
    version: Option<&str>,
    path: Option<&str>,
) -> Result<ModpackPlan, RpcError> {
    match (version, path) {
        (Some(version), None) => Ok(core.modpack_plan(version).await?),
        (None, Some(path)) => Ok(core.modpack_plan_file(Path::new(path)).await?),
        _ => Err(RpcError::params(
            "pass a modpack version (from modpack_versions) or a .mrpack path, not both",
        )),
    }
}

fn plan_view(plan: &ModpackPlan) -> p::ModpackPlan {
    p::ModpackPlan {
        title: plan.modpack.title.clone(),
        version_number: plan.modpack.version_number.clone(),
        loader: plan.loader.label().to_string(),
        loader_version: plan.loader_version.clone(),
        minecraft: plan.minecraft.clone(),
        memory: plan.memory,
        server_files: plan.server_files as u64,
        client_only: plan.client_only as u64,
    }
}

fn labels(loaders: Vec<crate::minecraft::modpack::Loader>) -> Vec<String> {
    loaders.iter().map(|l| l.label().to_string()).collect()
}

pub(super) async fn dispatch(
    ctx: &Ctx,
    caller: &super::Caller,
    method: &str,
    params: &Value,
) -> RpcResult {
    let core = &ctx.core;
    match method {
        "modpacks_search" => {
            let q: p::ModpacksSearch = parse(params)?;
            let sort = match q.sort {
                None | Some(p::ModpackSort::Relevance) => Sort::Relevance,
                Some(p::ModpackSort::Downloads) => Sort::Downloads,
                Some(p::ModpackSort::Newest) => Sort::Newest,
            };
            let hits = core.search_modpacks(q.query.trim(), sort).await?;
            reply(
                hits.into_iter()
                    .map(|h| p::ModpackHit {
                        loaders: labels(h.loaders()),
                        project_id: h.project_id,
                        slug: h.slug,
                        title: h.title,
                        description: h.description,
                        author: h.author,
                        downloads: h.downloads,
                        icon_url: h.icon_url,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "modpack_versions" => {
            let q: p::ModpackVersionsQuery = parse(params)?;
            let versions = core.modpack_versions(&q.project).await?;
            reply(
                versions
                    .into_iter()
                    .map(|v| p::ModpackVersion {
                        loaders: labels(v.supported_loaders()),
                        id: v.id,
                        name: v.name,
                        version_number: v.version_number,
                        game_versions: v.game_versions,
                        version_type: v.version_type,
                        date_published: v.date_published,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "modpack_plan" => {
            let q: p::ModpackSource = parse(params)?;
            let plan = plan_of(core, q.version.as_deref(), q.path.as_deref()).await?;
            reply(plan_view(&plan))
        }
        "modpack_create" => {
            let q: p::ModpackCreate = parse(params)?;
            if q.name.trim().is_empty() {
                return Err(RpcError::params("give the server a name"));
            }
            if q.path.is_some() {
                confirm_if_ai(q.confirm, PACK_FILE_RUNS)?;
            }
            let plan = plan_of(core, q.version.as_deref(), q.path.as_deref()).await?;
            let memory = q.memory.unwrap_or(plan.memory);
            let id = core.create(NewServer {
                name: q.name.trim().to_string(),
                recipe: plan.recipe.clone(),
                version: plan.minecraft.clone(),
                values: [("MEMORY".to_string(), memory.to_string())].into(),
                eula_accepted: q.accept_eula,
                backend: None,
                modpack: Some(plan.modpack.clone()),
                loader_version: Some(plan.loader_version.clone()),
                trust_native: false,
            })?;
            // An uploaded pack has been copied into the cache: its upload is done with.
            if let Some(path) = &q.path {
                upload::remove_staged(core.paths(), Path::new(path));
            }
            reply(p::Created {
                id,
                version: plan.minecraft,
                state: p::State::Installing,
                next: format!(
                    "It's installing {} with {} {} and the pack's {} files. Poll server_status \
                     until state is \"stopped\" (installed) or \"install_failed\", and read \
                     console_tail for progress; then call start.",
                    plan.modpack.title,
                    plan.loader.label(),
                    plan.loader_version,
                    plan.server_files
                ),
            })
        }
        "server_export" => {
            let q: p::ServerExport = parse(params)?;
            let info = server(core, &q.id)?;
            let job = match q.path {
                Some(path) => {
                    // A path on the machine is its own user's to write.
                    if !caller.is_owner() {
                        return Err(RpcError::new(
                            RpcError::FORBIDDEN,
                            "only the machine's own user can save an export to a path on it: \
                             leave path out, then download it with export_download",
                        ));
                    }
                    let dest = PathBuf::from(&path);
                    if !dest.is_absolute() {
                        return Err(RpcError::params("path must be absolute"));
                    }
                    if dest.is_dir() {
                        return Err(RpcError::params(
                            "that's a folder: pass the .zip's whole path",
                        ));
                    }
                    // The app's save dialog asked before replacing a file; an AI tool
                    // never replaces one.
                    if is_ai() && dest.exists() {
                        return Err(RpcError::new(
                            RpcError::FAILED,
                            "there's already a file there: pick another name",
                        ));
                    }
                    core.start_export(&q.id, dest, path, false)?
                }
                None => {
                    let name = crate::server::export::file_name(&info.config.name);
                    let (dest, reference) = upload::new_staged(core.paths(), &name)?;
                    match core.start_export(&q.id, dest.clone(), reference, true) {
                        Ok(job) => job,
                        Err(e) => {
                            if let Some(folder) = dest.parent() {
                                let _ = std::fs::remove_dir_all(folder);
                            }
                            return Err(e.into());
                        }
                    }
                }
            };
            reply(p::JobStarted { job })
        }
        "export_download" => {
            let q: p::ExportDownload = parse(params)?;
            server(core, &q.id)?;
            let (paths, export) = (core.paths().clone(), q.export);
            let piece = tokio::task::spawn_blocking(move || {
                upload::download_staged(&paths, &export, q.offset, q.length)
            })
            .await
            .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))??;
            reply(p::FileChunk {
                data: base64::engine::general_purpose::STANDARD.encode(&piece.bytes),
                size: piece.size,
                eof: piece.eof,
            })
        }
        "share_log_preview" => {
            let q: p::ShareLogPreview = parse(params)?;
            server(core, &q.id)?;
            let lines = q.lines.map_or(SHARE_LINES, |n| n as usize);
            // What the console showed, for a game that writes no log file.
            let console: Vec<String> = ctx
                .consoles
                .tail(core.paths(), &q.id, CONSOLE_KEEP, None)
                .lines
                .into_iter()
                .map(|l| l.text)
                .collect();
            let preview = core.share_log_preview(&q.id, lines, console).await?;
            reply(p::LogPreview {
                preview: preview.preview,
                text: preview.text,
                lines: preview.lines as u64,
                source: preview.source,
                cut: preview.cut,
            })
        }
        "share_log" => {
            let q: p::ShareLog = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                "This uploads the log to mclo.gs, where anyone with the link can read it.",
            )?;
            let url = core.share_log(&q.id, &q.preview).await?;
            reply(p::LogShared { url })
        }
        _ => unreachable!("only METHODS come here"),
    }
}

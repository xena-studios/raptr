//! The API's methods: each reads its parameters as the type in [`crate::protocol`] and
//! returns that method's result type, so the wire always matches the contract.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::catalog::recipe::AddonKind;
use crate::minecraft::modrinth;
use crate::protocol as p;
use crate::{Core, NewServer, ServerInfo, ServerState};

use super::{CONSOLE_KEEP, Ctx, RpcError, RpcResult};
use crate::storage::activity::with_reason;

/// Every method's name, for `hello`.
pub fn method_names() -> Vec<String> {
    p::METHODS.iter().map(|m| m.name.to_string()).collect()
}

/// The parameters as `P`; missing parameters read as `{}`.
pub(super) fn parse<P: DeserializeOwned>(params: &Value) -> Result<P, RpcError> {
    let params = if params.is_null() {
        Value::Object(Default::default())
    } else {
        params.clone()
    };
    serde_path_to_error::deserialize(params).map_err(|e| {
        let path = e.path().to_string();
        RpcError::params(if path == "." {
            e.into_inner().to_string()
        } else {
            format!("\"{path}\": {}", e.into_inner())
        })
    })
}

pub(super) fn reply<R: Serialize>(result: R) -> RpcResult {
    Ok(serde_json::to_value(result).expect("results serialize"))
}

/// The server, checked to exist.
pub(super) fn server(core: &Core, id: &str) -> Result<ServerInfo, RpcError> {
    core.server(id).ok_or_else(|| {
        RpcError::new(
            RpcError::NOT_FOUND,
            format!("no server with id {id:?}; call list_servers to see them"),
        )
    })
}

pub(super) fn confirm(confirmed: bool, what: &str) -> Result<(), RpcError> {
    if confirmed {
        Ok(())
    } else {
        Err(RpcError::new(
            RpcError::NEEDS_CONFIRM,
            format!("{what} Ask the user, then call again with \"confirm\": true."),
        ))
    }
}

/// Whether an AI tool made this call.
pub(super) fn is_ai() -> bool {
    use crate::storage::activity::{Actor, current_actor};
    current_actor() == Some(Actor::Ai)
}

/// [`confirm`] for methods AI tools must ask about first (see
/// [`p::Method::ask_first`]); the app and the `raptr` command needn't.
pub(super) fn confirm_if_ai(confirmed: bool, what: &str) -> Result<(), RpcError> {
    if is_ai() {
        confirm(confirmed, what)
    } else {
        Ok(())
    }
}

/// Console commands that hand out powers: AI tools ask first (see `send_command`).
pub(super) fn privilege_command(command: &str) -> bool {
    let command = command.trim().trim_start_matches('/');
    let first = command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    // `minecraft:op`, `bukkit:op`, …
    let word = first.rsplit(':').next().unwrap_or("");
    matches!(
        word,
        "op" | "deop"
            | "lp"
            | "luckperms"
            | "perm"
            | "perms"
            | "permission"
            | "permissions"
            | "pex"
            | "manuadd"
            | "mangaddp"
            | "manuaddp"
            | "sudo"
    )
}

/// Files that run, or change how the server starts: AI tools ask before writing them
/// (see `write_file`).
pub(super) fn runs_code(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ' '])
        .to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    (name.contains("args") && ext == "txt")
        || name == "user_jvm_args.txt"
        || matches!(
            ext,
            "sh" | "bash"
                | "bat"
                | "cmd"
                | "ps1"
                | "command"
                | "exe"
                | "com"
                | "jar"
                | "so"
                | "dylib"
                | "dll"
                | "app"
                | "appimage"
                | "x86_64"
        )
        || !name.contains('.') && !name.is_empty() && looks_like_program(&name)
}

/// Files without an extension that are usually programs (a Linux server binary).
fn looks_like_program(name: &str) -> bool {
    ["server", "srcds", "start", "run"]
        .iter()
        .any(|p| name == *p || name.ends_with(&format!("_{p}")))
}

/// The add-on kind to use: the one asked for, or the server's only one.
pub(super) fn addon_kind(
    core: &Core,
    id: &str,
    wanted: Option<AddonKind>,
) -> Result<AddonKind, RpcError> {
    let kinds = core.addon_kinds(id);
    let names: Vec<&str> = kinds.iter().map(|k| k.singular()).collect();
    match wanted {
        Some(kind) if kinds.contains(&kind) => Ok(kind),
        Some(_) => Err(RpcError::params(if names.is_empty() {
            "this server doesn't take add-ons".to_string()
        } else {
            format!("this server takes: {}", names.join(", "))
        })),
        None => match kinds.as_slice() {
            [one] => Ok(*one),
            [] => Err(RpcError::params("this server doesn't take add-ons")),
            _ => Err(RpcError::params(format!(
                "say which \"kind\": {}",
                names.join(", ")
            ))),
        },
    }
}

pub(super) async fn dispatch(
    ctx: &Ctx,
    caller: &super::Caller,
    method: &str,
    params: &Value,
) -> RpcResult {
    let core = &ctx.core;
    if matches!(
        method,
        "import_server" | "egg_import" | "modpack_plan" | "modpack_create"
    ) && let Some(path) = params.get("path").and_then(Value::as_str)
    {
        staged_only(core, caller, path)?;
    }
    scoped_checks(ctx, caller, method, params).await?;
    match method {
        "hello" => {
            parse::<p::NoParams>(params)?;
            reply(p::Hello {
                app: "raptr".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                protocol: p::VERSION,
                // The desktop app has a window; `raptr serve` and `raptr run` don't.
                window: ctx.on_show.is_some(),
                guest: ctx.guest.as_ref().map(|g| g.name.clone()),
                pid: std::process::id(),
                // Where the data folder is says who the computer's user is: not for
                // Raptr Cloud callers.
                data_dir: if caller.is_local() {
                    core.paths().root().display().to_string()
                } else {
                    String::new()
                },
                methods: method_names(),
                machine: crate::integrations::machines::this_machine(),
                link_machine_id: crate::integrations::link::file::load(core.paths())
                    .ok()
                    .flatten()
                    .map(|f| f.machine_id),
                caller: caller.info(),
            })
        }
        "show_window" => {
            parse::<p::NoParams>(params)?;
            match &ctx.on_show {
                Some(show) => {
                    show();
                    reply(p::Shown { shown: true })
                }
                None => Err(RpcError::new(
                    RpcError::FAILED,
                    "this Raptr has no window (it's `raptr serve` or `raptr run`)",
                )),
            }
        }
        "handoff" => {
            parse::<p::NoParams>(params)?;
            handoff(ctx, caller).await
        }
        "list_servers" => {
            parse::<p::NoParams>(params)?;
            reply(
                core.servers()
                    .iter()
                    .filter(|s| caller.allows_on(core, p::Permission::Status, &s.config.id))
                    .map(|s| summary(core, s))
                    .collect::<Vec<_>>(),
            )
        }
        "server_status" => {
            let q: p::ServerId = parse(params)?;
            reply(details(core, &server(core, &q.id)?))
        }
        "create_server" => create_server(core, parse(params)?).await,
        "import_server" => {
            let q: p::ImportServer = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This brings in the server at {}; its files can run on this computer.",
                    q.path
                ),
            )?;
            let path = std::path::Path::new(&q.path);
            let (id, plan) = core
                .import_path(path, q.name, q.version, q.accept_eula)
                .await?;
            // An archive uploaded for this has served its purpose (it's been unpacked).
            crate::storage::files::upload::remove_staged(core.paths(), path);
            reply(p::ImportStarted {
                id,
                detected: if plan.raptr_export {
                    "a server exported from Raptr".to_string()
                } else {
                    plan.summary()
                },
                recipe: plan.new.recipe,
                notes: plan.detected.notes,
                state: p::State::Installing,
                next: "Its files are being copied in (the original is left alone), then it \
                       installs. Poll server_status until state is \"stopped\", then call start."
                    .into(),
            })
        }
        "delete_server" => {
            let q: p::Confirmed = parse(params)?;
            server(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This deletes the server {} and its whole folder, worlds included (backups \
                     stay).",
                    q.id
                ),
            )?;
            core.delete(&q.id).await?;
            reply(p::Deleted { deleted: q.id })
        }
        "start" | "start_without_databases" => {
            let q: p::StartServer = parse(params)?;
            server(core, &q.id)?;
            // A server that came from a file: everyone says yes once, the app too.
            if core
                .server(&q.id)
                .is_some_and(|s| s.config.ask_before_start)
            {
                confirm(q.confirm, crate::server::FROM_A_FILE)?;
                core.allow_start(&q.id)?;
            }
            let reason = super::reason_of(q.reason.as_deref())?;
            with_reason(reason.as_deref(), || match method {
                "start" => core.start(&q.id),
                _ => core.start_without_databases(&q.id),
            })?;
            reply(summary(core, &server(core, &q.id)?))
        }
        "stop" | "restart" | "kill" => {
            let q: p::PowerParams = parse(params)?;
            server(core, &q.id)?;
            let reason = super::reason_of(q.reason.as_deref())?;
            with_reason(reason.as_deref(), || match method {
                "stop" => core.stop(&q.id),
                "restart" => core.restart(&q.id),
                _ => core.kill(&q.id),
            })?;
            reply(summary(core, &server(core, &q.id)?))
        }
        "activity_export" => {
            let q: p::ActivityExport = parse(params)?;
            if let Some(id) = &q.id {
                server(core, id)?;
            }
            super::manage::activity_export(core, q, |id| {
                caller.allows_on(core, p::Permission::Status, id)
            })
        }
        "send_command" => {
            let q: p::SendCommand = parse(params)?;
            server(core, &q.id)?;
            if q.command.contains(['\n', '\r']) {
                return Err(RpcError::params("send one command at a time (no newlines)"));
            }
            if privilege_command(&q.command) {
                confirm_if_ai(
                    q.confirm,
                    &format!("\"{}\" changes who controls the server.", q.command.trim()),
                )?;
            }
            // Read first, so the reply's lines (and the echo) all come after it.
            let cursor = ctx.consoles.cursor(&q.id);
            core.send_command(&q.id, &q.command)?;
            reply(p::Sent {
                sent: q.command,
                cursor,
            })
        }
        "console_tail" => {
            let q: p::ConsoleTail = parse(params)?;
            server(core, &q.id)?;
            let lines = q.lines.unwrap_or(100).clamp(1, CONSOLE_KEEP as u64) as usize;
            reply(ctx.consoles.tail(core.paths(), &q.id, lines, q.since))
        }
        "list_files" => {
            let q: p::ListFiles = parse(params)?;
            server(core, &q.id)?;
            let entries = core.list_files(&q.id, q.path.as_deref().unwrap_or(""))?;
            reply(
                entries
                    .into_iter()
                    .map(|e| p::FileEntry {
                        name: e.name,
                        path: e.path,
                        is_dir: e.is_dir,
                        size: e.size,
                        modified: e.modified.map(|m| m.to_rfc3339()),
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "read_file" => {
            let q: p::ReadFile = parse(params)?;
            server(core, &q.id)?;
            let mut read = core.read_file(&q.id, &q.path, q.as_base64)?;
            if is_ai() {
                read = core.hide_database_passwords(&q.id, read)?;
            }
            reply(p::FileText {
                path: q.path,
                content: read.content,
                encoding: if read.base64 {
                    p::Encoding::Base64
                } else {
                    p::Encoding::Text
                },
                size: read.size,
                modified: read.modified.map(|m| m.to_rfc3339()),
                binary: read.binary,
            })
        }
        "write_file" => {
            let q: p::WriteFile = parse(params)?;
            server(core, &q.id)?;
            if runs_code(&q.path) {
                confirm_if_ai(
                    q.confirm,
                    &format!(
                        "{} runs on this computer or changes how the server starts.",
                        q.path
                    ),
                )?;
            }
            let content = if is_ai() {
                core.restore_database_passwords(&q.id, &q.path, &q.content)?
            } else {
                q.content.clone()
            };
            let modified =
                core.write_file(&q.id, &q.path, &content, q.expected_modified.as_deref())?;
            reply(p::Written {
                bytes: q.content.len(),
                path: q.path,
                modified: modified.map(|m| m.to_rfc3339()),
            })
        }
        "delete_file" => {
            let q: p::DeleteFile = parse(params)?;
            server(core, &q.id)?;
            if q.path.trim_matches(['/', '.', ' ']).is_empty() {
                return Err(RpcError::params("say which file or folder"));
            }
            confirm(
                q.confirm,
                &format!(
                    "This moves {} to the server's trash (restorable for 7 days).",
                    q.path
                ),
            )?;
            core.trash_files(&q.id, std::slice::from_ref(&q.path))?;
            reply(p::Trashed { trashed: q.path })
        }
        "addons_search" => {
            let q: p::AddonsSearch = parse(params)?;
            server(core, &q.id)?;
            let kind = addon_kind(core, &q.id, q.kind)?;
            let sort = match q.sort {
                p::AddonSort::Relevance => modrinth::Sort::Relevance,
                p::AddonSort::Downloads => modrinth::Sort::Downloads,
                p::AddonSort::Follows => modrinth::Sort::Follows,
                p::AddonSort::Newest => modrinth::Sort::Newest,
                p::AddonSort::Updated => modrinth::Sort::Updated,
            };
            let search = modrinth::Search {
                query: q.query.unwrap_or_default(),
                sort,
                categories: q.categories,
                offset: q.offset,
            };
            reply(core.search_addons(&q.id, kind, search).await?)
        }
        "addon_categories" => {
            let q: p::AddonCategoriesQuery = parse(params)?;
            server(core, &q.id)?;
            let kind = addon_kind(core, &q.id, q.kind)?;
            reply(core.addon_categories(&q.id, kind).await?)
        }
        "addon_project" => {
            let q: p::AddonProjectQuery = parse(params)?;
            server(core, &q.id)?;
            let kind = addon_kind(core, &q.id, q.kind)?;
            reply(core.addon_project(&q.id, kind, &q.project).await?)
        }
        "addons_install" => {
            let q: p::AddonsInstall = parse(params)?;
            server(core, &q.id)?;
            let kind = addon_kind(core, &q.id, q.kind)?;
            let files = core
                .install_addon(&q.id, kind, &q.project, q.version.as_deref())
                .await?;
            reply(p::AddonsInstalled {
                installed: files,
                note: "Add-ons load the next time the server starts.".into(),
            })
        }
        "game_mods_search" => {
            let q: p::GameModsSearch = parse(params)?;
            server(core, &q.id)?;
            let hits = core.search_game_mods(&q.id, &q.query).await?;
            reply(
                hits.into_iter()
                    .map(|h| p::GameModHit {
                        id: h.id,
                        name: h.name,
                        author: h.author,
                        description: h.description,
                        icon: h.icon,
                        downloads: h.downloads,
                        version: h.version,
                        url: h.url,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "game_mods_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(
                core.installed_game_mods(&q.id)?
                    .into_iter()
                    .map(|m| p::InstalledGameMod {
                        id: m.id,
                        name: m.name,
                        version: m.version,
                        path: m.path,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "game_mods_install" => {
            let q: p::GameModRef = parse(params)?;
            server(core, &q.id)?;
            let installed = core.install_game_mod(&q.id, &q.mod_id).await?;
            reply(p::GameModsInstalled {
                installed,
                note: "Mods load the next time the server starts.".into(),
            })
        }
        "game_mods_remove" => {
            let q: p::GameModRemove = parse(params)?;
            server(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This moves {} to the server's trash (restorable for 7 days).",
                    q.mod_id
                ),
            )?;
            core.remove_game_mod(&q.id, &q.mod_id)?;
            reply(p::Done {
                message: "Removed. It's gone from the next start.".into(),
            })
        }
        "game_worlds_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            let list = core.game_worlds(&q.id)?;
            reply(p::GameWorldsList {
                worlds: list
                    .worlds
                    .into_iter()
                    .map(|w| p::GameWorldView {
                        name: w.name,
                        files: w.files,
                        size: w.size,
                        modified: w.modified,
                        active: w.active,
                    })
                    .collect(),
                setting: list.setting,
                active: list.active,
            })
        }
        "game_world_switch" => {
            let q: p::GameWorldSwitch = parse(params)?;
            server(core, &q.id)?;
            core.switch_game_world(&q.id, &q.name)?;
            reply(p::Done {
                message: format!("It plays {} from its next start.", q.name.trim()),
            })
        }
        "game_world_delete" => {
            let q: p::GameWorldDelete = parse(params)?;
            server(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This moves the world {} to the server's trash (restorable for 7 days).",
                    q.name
                ),
            )?;
            core.delete_game_world(&q.id, &q.name)?;
            reply(p::Done {
                message: format!("Deleted {}. It's in the server's trash for 7 days.", q.name),
            })
        }
        "workshop_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            let (workshop, items) = core.workshop_items(&q.id).await?;
            reply(p::WorkshopList {
                items: items
                    .into_iter()
                    .map(|i| p::WorkshopItemView {
                        id: i.id,
                        title: i.title,
                        preview: i.preview,
                        other_game: i.other_game,
                    })
                    .collect(),
                collection: workshop.collection,
                apply: workshop.apply,
            })
        }
        "workshop_set" => {
            let q: p::WorkshopSet = parse(params)?;
            server(core, &q.id)?;
            let items = core.set_workshop_items(&q.id, &q.items)?;
            let apply = core
                .workshop_of(&q.id)
                .map(|w| w.0.apply)
                .unwrap_or_default();
            reply(p::WorkshopSaved {
                items,
                note: if apply == "reinstall" {
                    "Saved. Reinstall the server (it keeps its saves) to download them.".into()
                } else {
                    "Saved. They're downloaded at the next start.".into()
                },
            })
        }
        "addons_list" => {
            let q: p::AddonsList = parse(params)?;
            server(core, &q.id)?;
            let kind = addon_kind(core, &q.id, q.kind)?;
            let items = core.installed_addons(&q.id, kind, q.check_updates).await?;
            reply(
                items
                    .into_iter()
                    .map(p::InstalledAddon::from)
                    .collect::<Vec<_>>(),
            )
        }
        "update_check" => {
            let q: p::UpdateCheck = parse(params)?;
            server(core, &q.id)?;
            let update = core.check_server_update(&q.id, q.force).await?;
            let steam = core
                .server(&q.id)
                .and_then(|s| {
                    core.recipe(&s.config.recipe)
                        .map(|r| r.steam_app(&s.config.values).is_some())
                })
                .unwrap_or(false);
            let next = if update.new_build.is_some() {
                "Call update_server to install the new build safely (it backs up first and \
                 rolls back if it doesn't run). A newer game version is never installed by \
                 update_server."
            } else {
                "No newer build of this version. A newer game version, if listed, is a version \
                 change the user makes in Settings."
            };
            reply(p::UpdateCheckResult {
                id: q.id,
                build: update.build,
                new_build: update.new_build,
                new_version: update.new_version,
                steam,
                next: next.into(),
            })
        }
        // Not destructive: it backs up first and rolls back by itself, so no confirm.
        "update_server" => {
            let q: p::ServerId = parse(params)?;
            let info = server(core, &q.id)?;
            let update = core.check_server_update(&q.id, false).await?;
            let Some(to) = update.new_build.clone() else {
                return reply(p::UpdateStarted {
                    id: q.id,
                    updating: false,
                    from: None,
                    to: None,
                    message: Some("It's up to date.".into()),
                    next: None,
                });
            };
            if let Some(busy) = info.busy {
                return Err(RpcError::new(
                    RpcError::FAILED,
                    format!("wait until it's done: {busy}"),
                ));
            }
            drop(core.safe_update(&q.id));
            reply(p::UpdateStarted {
                id: q.id,
                updating: true,
                from: update.build,
                to: Some(to),
                message: None,
                next: Some(
                    "It's updating now: it stops the server (warning players), backs up, \
                     installs, starts it and watches it for a minute, rolling back if it fails. \
                     Read console_tail for progress; it's done when server_status shows no busy \
                     job."
                        .into(),
                ),
            })
        }
        "settings_get" => {
            parse::<p::NoParams>(params)?;
            reply(super::app::settings_view(core))
        }
        "subscribe" | "unsubscribe" => Err(RpcError::new(
            RpcError::FAILED,
            "subscribe works on a connection (the control socket); in this process, use \
             Server::events",
        )),
        m if super::game::METHODS.contains(&m) => super::game::dispatch(core, m, params).await,
        m if super::eggs::METHODS.contains(&m) => {
            let result = super::eggs::dispatch(core, m, params).await;
            if m == "egg_import"
                && result.is_ok()
                && let Some(path) = params.get("path").and_then(Value::as_str)
            {
                crate::storage::files::upload::remove_staged(
                    core.paths(),
                    std::path::Path::new(path),
                );
            }
            result
        }
        m if super::manage::METHODS.contains(&m) => {
            super::manage::dispatch(core, caller, m, params).await
        }
        m if super::databases::METHODS.contains(&m) => {
            core.databases_available()?;
            // save_to writes a file on this computer: only for someone at it.
            if m == "db_host_ca"
                && !caller.is_local()
                && params.get("save_to").is_some_and(|v| !v.is_null())
            {
                return Err(RpcError::new(
                    RpcError::FORBIDDEN,
                    "save_to works only at the computer itself, not through Raptr Cloud",
                ));
            }
            super::databases::dispatch(core, m, params).await
        }
        m if super::db_health::METHODS.contains(&m) => {
            core.databases_available()?;
            super::db_health::dispatch(core, m, params).await
        }
        m if super::database_browser::METHODS.contains(&m) => {
            core.databases_available()?;
            super::database_browser::dispatch(core, m, params).await
        }
        m if super::backups::METHODS.contains(&m) => {
            super::backups::dispatch(core, m, params).await
        }
        "settings_set" => {
            // Whether this machine is reachable through Raptr Cloud, and how, is decided
            // at this computer only.
            if !caller.is_local()
                && ["cloud_link", "cloud_allow_unencrypted"]
                    .iter()
                    .any(|f| params.get(f).is_some_and(|v| !v.is_null()))
            {
                return Err(RpcError::new(
                    RpcError::FORBIDDEN,
                    "Raptr Cloud's settings can only be changed at the computer itself",
                ));
            }
            let result = super::app::dispatch(core, method, params).await;
            if result.is_ok() {
                ctx.link.refresh();
            }
            result
        }
        m if super::app::METHODS.contains(&m) => super::app::dispatch(core, m, params).await,
        "blueprint_network" => {
            // Only the servers of the network this caller may see.
            let mut peers = super::blueprints::dispatch(core, method, params).await?;
            if let Some(list) = peers.as_array_mut() {
                list.retain(|peer| {
                    peer["id"]
                        .as_str()
                        .is_some_and(|id| caller.allows_on(core, p::Permission::Status, id))
                });
            }
            Ok(peers)
        }
        // A blueprint that's trusted syncs into a server on this computer by itself:
        // trusting one is for callers trusted with what runs here.
        "blueprint_link" => {
            super::blueprints::dispatch(core, method, &untrusted_unless_admin(caller, params)).await
        }
        m if super::blueprints::METHODS.contains(&m) => {
            super::blueprints::dispatch(core, m, params).await
        }
        m if super::github::METHODS.contains(&m) => super::github::dispatch(core, m, params).await,
        m if super::transfer::METHODS.contains(&m) => {
            super::transfer::dispatch(ctx, caller, m, params).await
        }
        m if super::machines::METHODS.contains(&m) => {
            super::machines::dispatch(ctx, m, params).await
        }
        m if super::link::METHODS.contains(&m) => super::link::dispatch(ctx, m, params).await,
        m if super::uninstall::METHODS.contains(&m) => {
            super::uninstall::dispatch(ctx, m, params).await
        }
        m if super::share::METHODS.contains(&m) => {
            super::share::dispatch(ctx, caller, m, params).await
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!(
                "no method {method:?}; methods: {}",
                method_names().join(", ")
            ),
        )),
    }
}

/// What [`super::authorize`]'s rule (one server, by `id`) doesn't cover, for callers who
/// aren't the owner: the other servers a method touches, and the settings that change
/// who may do what.
async fn scoped_checks(
    ctx: &Ctx,
    caller: &super::Caller,
    method: &str,
    params: &Value,
) -> Result<(), RpcError> {
    let Some(perms) = caller.perms() else {
        return Ok(());
    };
    let core = &ctx.core;
    let forbidden = |message: &str| Err(RpcError::new(RpcError::FORBIDDEN, message));
    // A blueprint from Raptr Cloud comes from a Git address: a folder (or a file://
    // address) would read this computer's files.
    if matches!(
        method,
        "blueprint_servers" | "blueprint_link" | "blueprint_create"
    ) && !caller.is_local()
    {
        let repo = params.get("repo").and_then(Value::as_str).unwrap_or("");
        if !crate::server::blueprint::is_remote_repo(repo) {
            return forbidden(
                "Through Raptr Cloud, a blueprint comes from a Git address (https://… or \
                 git@…), not a folder on the computer.",
            );
        }
    }
    // This machine's sign-ins read repos the caller may not: without machine-wide
    // `admin`, only a repo anyone can read, or one a server they see already follows.
    if matches!(method, "blueprint_servers" | "blueprint_link") && !caller.is_machine_admin() {
        use crate::server::blueprint::same_repo;
        let repo = params.get("repo").and_then(Value::as_str).unwrap_or("");
        let followed = core.servers().iter().any(|s| {
            s.config
                .blueprint
                .as_ref()
                .is_some_and(|l| same_repo(&l.repo, repo))
                && caller.allows_on(core, p::Permission::Status, &s.config.id)
        });
        if !followed && !core.repo_is_public(repo).await? {
            return forbidden(
                "Raptr couldn't read this repo without the machine's own sign-in. If it's \
                 private, ask someone with the admin permission to link a server to it first.",
            );
        }
    }
    match method {
        // Protecting a server, and its group (which group grants follow), decide who may
        // do what to it.
        "server_settings_set"
            if ["protected", "group"]
                .iter()
                .any(|f| params.get(f).is_some_and(|v| !v.is_null()))
                && !perms.machine.contains(&p::Permission::Admin) =>
        {
            forbidden(
                "changing whether a server is protected, or its group, needs the admin permission",
            )
        }
        // A schedule runs its steps later as the server's own job, so whoever saves,
        // runs or turns one on needs each step's own permission now.
        "schedule_save" => {
            let q: p::ScheduleSave = parse(params)?;
            let steps = super::manage::steps_of(&q.schedule.steps);
            schedule_steps(core, caller, &q.id, &steps)
        }
        "schedule_run" | "schedule_set_enabled" => {
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let wanted = params.get("schedule").and_then(Value::as_str).unwrap_or("");
            if method == "schedule_set_enabled"
                && params.get("enabled").and_then(Value::as_bool) != Some(true)
            {
                return Ok(());
            }
            let Some(schedule) = core
                .schedules(id)
                .ok()
                .and_then(|list| list.into_iter().find(|s| s.id == wanted))
            else {
                return Ok(());
            };
            schedule_steps(core, caller, id, &schedule.steps)
        }
        // Applying a diagnosis' fix that restores a backup is a restore.
        "apply_fix" => {
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let restores = core.server(id).is_some_and(|s| {
                s.diagnosis
                    .as_ref()
                    .and_then(|d| d.fix.as_ref())
                    .is_some_and(|f| {
                        matches!(f, crate::server::diagnose::Fix::RestoreBackup { .. })
                    })
            });
            if !restores {
                return Ok(());
            }
            super::authorize(
                caller,
                "backup_restore",
                &serde_json::json!({ "id": id }),
                &|s| core.access_of(s),
            )
        }
        "blueprint_promote" => {
            let from = params.get("from").and_then(Value::as_str).unwrap_or("");
            if from.is_empty() || caller.allows_on(core, p::Permission::Status, from) {
                Ok(())
            } else {
                forbidden("you aren't allowed to see the server to promote from")
            }
        }
        // Every server of the network, one after another: the caller needs power (and
        // for a sync, settings) on each, and protected ones are powered one at a time.
        "blueprint_network_power" => {
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            if core.server(id).is_none() {
                return Ok(());
            }
            let sync = params.get("action").and_then(Value::as_str) == Some("sync");
            for (peer, _) in core.blueprint_network(id).await? {
                let allowed = caller.allows_on(core, p::Permission::Power, &peer)
                    && (!sync || caller.allows_on(core, p::Permission::Settings, &peer));
                if !allowed {
                    return forbidden(&format!(
                        "you aren't allowed to power every server of this network ({peer})"
                    ));
                }
                let access = core.access_of(&peer).unwrap_or_default();
                if access.protected {
                    return forbidden(&format!(
                        "{peer} is protected: start, stop or restart its servers one at a time"
                    ));
                }
                if sync && access.native && !caller.is_machine_admin() {
                    return forbidden(super::NATIVE_REFUSED);
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `blueprint_link`'s params, with `trusted` off for callers without machine-wide
/// `admin`: a trusted blueprint syncs new commits into a server by itself.
pub(super) fn untrusted_unless_admin(caller: &super::Caller, params: &Value) -> Value {
    let mut params = params.clone();
    if !caller.is_machine_admin()
        && let Some(fields) = params.as_object_mut()
    {
        fields.insert("trusted".into(), Value::Bool(false));
    }
    params
}

/// Refuses a schedule's steps on server `id` that `caller` couldn't do now themselves:
/// commands and messages need `console.send`, power steps `power`, backups `backups`, an
/// update `settings`. On a protected server, power and update steps need `protected`
/// (owners and admins): nobody is there to give a reason when it runs. An update on a
/// server that runs on the computer itself needs machine-wide `admin` (as
/// `update_server` does).
fn schedule_steps(
    core: &Core,
    caller: &super::Caller,
    id: &str,
    steps: &[crate::schedules::Step],
) -> Result<(), RpcError> {
    use crate::schedules::Step;
    let Some(perms) = caller.perms() else {
        return Ok(());
    };
    let access = core.access_of(id).unwrap_or_default();
    for step in steps {
        let needed = match step {
            Step::Command { .. } | Step::Say { .. } | Step::Warn { .. } => {
                p::Permission::ConsoleSend
            }
            Step::Restart | Step::Stop | Step::Start => p::Permission::Power,
            Step::Backup => p::Permission::Backups,
            Step::UpdateServer => p::Permission::Settings,
            Step::Wait { .. } | Step::WaitForEmpty { .. } => continue,
        };
        if !caller.allows_on(core, needed, id) {
            return Err(RpcError::new(
                RpcError::FORBIDDEN,
                format!(
                    "you aren't allowed to schedule that (a {} step needs the {} permission)",
                    step.label().to_lowercase(),
                    needed.name()
                ),
            ));
        }
        let powers = matches!(
            step,
            Step::Restart | Step::Stop | Step::Start | Step::UpdateServer
        );
        if powers && access.protected && !perms.protected {
            return Err(RpcError::new(
                RpcError::FORBIDDEN,
                "This server is protected: only owners and admins can schedule starts, stops, \
                 restarts and updates.",
            ));
        }
        if matches!(step, Step::UpdateServer) && access.native && !caller.is_machine_admin() {
            return Err(RpcError::new(RpcError::FORBIDDEN, super::NATIVE_REFUSED));
        }
    }
    Ok(())
}

/// A path to import from, for a caller who isn't the machine's own user: only a file
/// they uploaded to the staging folder (staging_upload_begin). The owner may pass any
/// path on the machine.
fn staged_only(core: &crate::Core, caller: &super::Caller, path: &str) -> Result<(), RpcError> {
    if caller.is_owner()
        || crate::storage::files::upload::is_staged(core.paths(), std::path::Path::new(path))
    {
        Ok(())
    } else {
        Err(RpcError::new(
            RpcError::FORBIDDEN,
            "only a file uploaded with staging_upload_begin can be imported",
        ))
    }
}

/// The state as a lowercase word: `running`, `stopped`, `install_failed`…
pub fn state_word(state: ServerState) -> &'static str {
    match p::State::from(state) {
        p::State::Installing => "installing",
        p::State::InstallFailed => "install_failed",
        p::State::Stopped => "stopped",
        p::State::Starting => "starting",
        p::State::Running => "running",
        p::State::Stopping => "stopping",
        p::State::Crashed => "crashed",
    }
}

/// A server, briefly.
pub fn summary(core: &Core, s: &ServerInfo) -> p::ServerSummary {
    let recipe = core.recipe(&s.config.recipe);
    p::ServerSummary {
        id: s.config.id.clone(),
        name: s.config.name.clone(),
        game: recipe.as_ref().map(|r| r.game.clone()),
        recipe: s.config.recipe.clone(),
        version: s.config.version.clone(),
        state: s.state.into(),
        port: recipe.as_ref().and_then(|r| r.main_port(&s.config.values)),
        players: s.players.as_ref().map(|pl| p::PlayerCount {
            online: pl.online,
            max: pl.max,
            names: None,
        }),
        group: s.config.group.clone(),
        protected: s.config.protected,
        native: s.config.backend == crate::BackendKind::Native,
    }
}

/// A server in detail: address, stats, errors and the diagnosis.
pub fn details(core: &Core, s: &ServerInfo) -> p::ServerDetails {
    let recipe = core.recipe(&s.config.recipe);
    let mut summary = summary(core, s);
    summary.players = s.players.as_ref().map(|pl| p::PlayerCount {
        online: pl.online,
        max: pl.max,
        names: Some(pl.names.clone()),
    });
    let address = summary
        .port
        .map(|port| match crate::integrations::network::lan_ip() {
            Some(ip) => format!("{ip}:{port}"),
            None => format!("127.0.0.1:{port}"),
        });
    p::ServerDetails {
        summary,
        recipe_name: recipe.as_ref().map(|r| r.name.clone()),
        runtime: s.config.backend.into(),
        last_error: s.last_error.clone(),
        busy: s.busy.clone(),
        address,
        memory_mb: s.stats.map(|st| st.memory_bytes / (1024 * 1024)),
        cpu_percent: s
            .stats
            .map(|st| (f64::from(st.cpu_percent) * 10.0).round() / 10.0),
        folder: core.paths().server(&s.config.id).display().to_string(),
        auto_restart: s.config.auto_restart,
        autostart: s.config.autostart,
        addon_kinds: core.addon_kinds(&s.config.id),
        takes_commands: recipe.as_ref().is_none_or(|r| r.takes_commands()),
        config_files: recipe.as_ref().map(config_files).unwrap_or_default(),
        backup_skip: recipe
            .as_ref()
            .map(|r| r.backup_skip.clone())
            .unwrap_or_default(),
        mods: core
            .inner
            .mods_for(&s.config.id)
            .map(|(recipe, m)| p::ModsInfo {
                source: match m.mods.source {
                    crate::catalog::recipe::ModSource::Thunderstore => "thunderstore",
                    crate::catalog::recipe::ModSource::Umod => "umod",
                }
                .into(),
                site: match m.mods.source {
                    crate::catalog::recipe::ModSource::Thunderstore => "Thunderstore",
                    crate::catalog::recipe::ModSource::Umod => "uMod",
                }
                .into(),
                ready: m.dir.is_some(),
                note: m.off_reason(&recipe),
            }),
        game_worlds: core.has_game_worlds(&s.config.id),
        workshop: core
            .workshop_of(&s.config.id)
            .map(|(w, _)| p::WorkshopInfo {
                collection: w.collection,
                apply: w.apply,
            }),
        features: recipe.as_ref().map(features).unwrap_or_default(),
        java_needed: s.java_hint,
        diagnosis: s.diagnosis.as_deref().map(diagnosis_view),
        modpack: s
            .config
            .modpack
            .as_ref()
            .filter(|m| m.file.is_none())
            .map(|m| p::ServerModpack {
                project_id: m.project_id.clone(),
                version_id: m.version_id.clone(),
                title: m.title.clone(),
                version_number: m.version_number.clone(),
            }),
    }
}

/// What a server of this recipe has besides the basics: what its egg lists, or for an
/// egg that lists none (one from Pterodactyl) what its game has; either way only what
/// Raptr can do for the game. Players and worlds need Minecraft Java or Bedrock (a proxy
/// has neither), the optimizer Java.
pub fn features(recipe: &crate::catalog::recipe::Recipe) -> Vec<p::Feature> {
    use crate::minecraft::players::Edition;
    use p::Feature::{Players, Properties, Tuning, Worlds};
    let edition = Edition::of(recipe);
    let can = |f: p::Feature| match f {
        Players | Worlds => edition.is_some(),
        Properties => true,
        Tuning => edition == Some(Edition::Java),
    };
    let wanted = if recipe.features.is_empty() {
        match edition {
            Some(_) => p::Feature::ALL.to_vec(),
            None => Vec::new(),
        }
    } else {
        recipe.features.clone()
    };
    wanted.into_iter().filter(|f| can(*f)).collect()
}

/// The config files a server's egg names, and which setting fills each key.
pub fn config_files(recipe: &crate::catalog::recipe::Recipe) -> Vec<p::ConfigFileView> {
    recipe
        .config_files
        .iter()
        .map(|f| p::ConfigFileView {
            path: f.path.clone(),
            format: f.format.name().into(),
            managed: f
                .set
                .iter()
                .map(|(key, value)| p::ManagedKey {
                    key: key.trim().to_string(),
                    setting: recipe
                        .variables
                        .iter()
                        .find(|v| !v.hidden && value.contains(&format!("{{{{{}}}}}", v.key)))
                        .map(|v| v.label.clone()),
                })
                .collect(),
        })
        .collect()
}

/// A diagnosis as the protocol shows it.
pub(super) fn diagnosis_view(d: &crate::server::diagnose::Diagnosis) -> p::DiagnosisView {
    p::DiagnosisView {
        title: d.title.clone(),
        explanation: d.explanation.clone(),
        fix_label: d.fix.as_ref().map(|f| f.label()),
        fix: d.fix.clone(),
        details: d.details.clone(),
    }
}

/// A server as JSON, for the CLI's `--json` output.
pub fn server_json(core: &Core, s: &ServerInfo, detailed: bool) -> Value {
    if detailed {
        serde_json::to_value(details(core, s))
    } else {
        serde_json::to_value(summary(core, s))
    }
    .expect("servers serialize")
}

/// A recipe's settings, as the control API shows them.
pub(super) fn settings_of(r: &crate::Recipe) -> Vec<p::Setting> {
    r.variables
        .iter()
        .filter(|v| !v.hidden)
        .map(|v| p::Setting {
            key: v.key.clone(),
            label: v.label.clone(),
            default: v.default.clone(),
            help: v.help.clone(),
            options: v.options.clone(),
            required: v.required,
            kind: match v.kind {
                crate::catalog::recipe::VariableKind::String => "text",
                crate::catalog::recipe::VariableKind::Int => "number",
                crate::catalog::recipe::VariableKind::Port => "port",
            }
            .into(),
            advanced: v.advanced,
            min: v.min,
            max: v.max,
        })
        .collect()
}

/// create_server's `whitelist` and `operators`, checked: names a Minecraft server takes,
/// for a server made from a preset.
fn first_players(
    recipe: &crate::Recipe,
    preset: bool,
    allow: Vec<String>,
    operators: Vec<String>,
) -> Result<crate::server::FirstPlayers, RpcError> {
    let names = |list: Vec<String>| -> Vec<String> {
        list.into_iter()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect()
    };
    let players = crate::server::FirstPlayers {
        allow: names(allow),
        operators: names(operators),
    };
    if players.is_empty() {
        return Ok(players);
    }
    let Some(edition) = crate::minecraft::players::Edition::of(recipe) else {
        return Err(RpcError::params(
            "\"whitelist\" and \"operators\" are for Minecraft servers",
        ));
    };
    if !preset {
        return Err(RpcError::params(
            "\"whitelist\" and \"operators\" come with a preset; for an egg, add players \
             with player_action once it's installed",
        ));
    }
    if players.allow.len() + players.operators.len() > 100 {
        return Err(RpcError::params(
            "that's a lot of players: add up to 100 at once",
        ));
    }
    for name in players.allow.iter().chain(&players.operators) {
        crate::minecraft::players::check_name(edition, name)?;
    }
    Ok(players)
}

/// How long `handoff` gives the servers to save and stop.
const HANDOFF_STOP: Duration = Duration::from_secs(30);

/// A guest engine's servers stop (so they save), are noted to start again with the next
/// owner (the app's [`Core::start_autostart_servers`] reads the note), and the guest is
/// told to let go of the folder. Only on this computer, and only a guest: an engine the
/// person runs themselves (`raptr serve`, often a service) never steps aside.
async fn handoff(ctx: &Ctx, caller: &super::Caller) -> RpcResult {
    let Some(guest) = ctx.guest.clone() else {
        return Err(RpcError::new(
            RpcError::FAILED,
            "this Raptr isn't a guest engine: it doesn't hand its servers over",
        ));
    };
    if !caller.is_local() {
        return Err(RpcError::new(
            RpcError::FAILED,
            "only a program on this computer can take the servers over",
        ));
    }
    let core = ctx.core.clone();
    let resume = tokio::task::spawn_blocking(move || -> crate::Result<Vec<String>> {
        let running: Vec<String> = core
            .servers()
            .into_iter()
            .filter(|s| s.state.can_stop())
            .map(|s| s.config.id)
            .collect();
        crate::integrations::updates::remember_running(core.paths(), &running)?;
        core.shutdown(HANDOFF_STOP);
        Ok(running)
    })
    .await
    .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))??;
    // After this reply is on its way: the guest drops its socket and lock, then exits.
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        (guest.on_handoff)();
    });
    reply(p::HandedOff { resume })
}

async fn create_server(core: &Core, q: p::CreateServer) -> RpcResult {
    let runtime = q.runtime.map(crate::BackendKind::from);
    // An egg (from eggs_search), or a preset (its egg, with its settings).
    let preset = match &q.preset {
        Some(id) => Some(crate::catalog::presets::get(id).ok_or_else(|| {
            RpcError::params(format!("no preset {id:?}; see eggs_search's \"presets\""))
        })?),
        None => None,
    };
    let egg = match (&q.egg, &preset) {
        (Some(egg), _) => egg.clone(),
        (None, Some(preset)) => preset.egg.clone(),
        (None, None) => return Err(RpcError::params("pass \"egg\" or \"preset\"")),
    };
    let recipe = core
        .egg_recipe(&egg, runtime)
        .map_err(|e| RpcError::params(format!("{e} (call eggs_search)")))?;
    // An imported egg's `native:` block runs its own commands as the user: everyone
    // sees what they are and says yes, the app too.
    let trust_native = match core.native_egg_warning(&recipe) {
        Some(warning) => {
            confirm(q.confirm, &warning)?;
            true
        }
        None => false,
    };
    let version = match q.version {
        Some(v) => v,
        None if recipe.provider.has_versions() => core
            .versions(&recipe.id)
            .await?
            .into_iter()
            .find(|v| v.stable)
            .map(|v| v.id)
            .ok_or_else(|| {
                RpcError::new(
                    RpcError::FAILED,
                    "no stable version found; pass \"version\"",
                )
            })?,
        None => String::new(),
    };
    let new = NewServer {
        name: q.name,
        recipe: recipe.id.clone(),
        version: version.clone(),
        values: q.values,
        eula_accepted: q.accept_eula,
        backend: runtime,
        modpack: None,
        loader_version: None,
        trust_native,
    };
    let players = first_players(&recipe, preset.is_some(), q.whitelist, q.operators)?;
    let id = match &preset {
        Some(preset) => core.create_from_preset_with(&preset.id, new, players)?,
        None => core.create_from_egg(&egg, new)?,
    };
    reply(p::Created {
        id,
        version,
        state: p::State::Installing,
        next: "It's installing now. Poll server_status until state is \"stopped\" (installed) or \
               \"install_failed\", and read console_tail for progress; then call start."
            .into(),
    })
}

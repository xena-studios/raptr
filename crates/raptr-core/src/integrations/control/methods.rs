//! The API's methods: parameter helpers, `dispatch`, and the JSON shapes they return.

use serde_json::{Value, json};

use crate::catalog::recipe::AddonKind;
use crate::minecraft::modrinth;
use crate::{Core, NewServer, ServerInfo, ServerState};

use super::{CONSOLE_KEEP, Ctx, MAX_READ, RpcError, RpcResult};

pub(super) fn opt_str<'a>(p: &'a Value, key: &str) -> Result<Option<&'a str>, RpcError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(RpcError::params(format!("\"{key}\" must be a string"))),
    }
}

pub(super) fn req_str<'a>(p: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    opt_str(p, key)?.ok_or_else(|| RpcError::params(format!("missing \"{key}\"")))
}

pub(super) fn opt_u64(p: &Value, key: &str) -> Result<Option<u64>, RpcError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| RpcError::params(format!("\"{key}\" must be a whole number"))),
    }
}

pub(super) fn opt_bool(p: &Value, key: &str) -> Result<bool, RpcError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(RpcError::params(format!("\"{key}\" must be true or false"))),
    }
}

/// The server id, checked to exist.
fn server_id<'a>(ctx: &Ctx, p: &'a Value) -> Result<&'a str, RpcError> {
    let id = req_str(p, "id")?;
    if ctx.core.server(id).is_none() {
        return Err(RpcError::new(
            RpcError::FAILED,
            format!("no server with id {id:?}; call list_servers to see them"),
        ));
    }
    Ok(id)
}

pub(super) fn confirm(p: &Value, what: &str) -> Result<(), RpcError> {
    if p.get("confirm") == Some(&Value::Bool(true)) {
        Ok(())
    } else {
        Err(RpcError::new(
            RpcError::NEEDS_CONFIRM,
            format!("{what} Ask the user, then call again with \"confirm\": true."),
        ))
    }
}

fn addon_kind(ctx: &Ctx, id: &str, p: &Value) -> Result<AddonKind, RpcError> {
    let kinds = ctx.core.addon_kinds(id);
    let names: Vec<&str> = kinds.iter().map(|k| k.singular()).collect();
    match opt_str(p, "kind")? {
        Some(word) => kinds
            .iter()
            .copied()
            .find(|k| k.singular() == word.trim_end_matches('s'))
            .ok_or_else(|| {
                RpcError::params(if names.is_empty() {
                    "this server doesn't take add-ons".to_string()
                } else {
                    format!("this server takes: {}", names.join(", "))
                })
            }),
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

// Methods ------------------------------------------------------------------------

/// Every method, for `hello` and the docs.
pub const METHODS: &[&str] = &[
    "hello",
    "show_window",
    "list_servers",
    "server_status",
    // Eggs (eggs.rs).
    "eggs_search",
    "versions",
    "egg_import",
    "egg_export",
    "create_server",
    "import_server",
    "delete_server",
    "start",
    "stop",
    "restart",
    "kill",
    "send_command",
    "console_tail",
    "list_files",
    "read_file",
    "write_file",
    "delete_file",
    "addons_search",
    "addons_install",
    "addons_list",
    "backups_list",
    "backup_create",
    "backup_restore",
    "update_check",
    "update_server",
    "settings_get",
    // Minecraft players and worlds (game.rs).
    "players_list",
    "player_action",
    "worlds_list",
    "world_switch",
    "world_reset",
    "world_seed",
];

pub(super) async fn dispatch(ctx: &Ctx, method: &str, p: &Value) -> RpcResult {
    let core = &ctx.core;
    match method {
        "hello" => Ok(json!({
            "app": "raptr",
            // The desktop app has a window; `raptr serve` and `raptr run` don't.
            "window": ctx.on_show.is_some(),
            "version": env!("CARGO_PKG_VERSION"),
            "pid": std::process::id(),
            "data_dir": core.paths().root(),
            "methods": METHODS,
        })),
        "show_window" => match &ctx.on_show {
            Some(show) => {
                show();
                Ok(json!({ "shown": true }))
            }
            None => Err(RpcError::new(
                RpcError::FAILED,
                "this Raptr has no window (it's `raptr serve` or `raptr run`)",
            )),
        },
        "list_servers" => Ok(Value::Array(
            core.servers()
                .iter()
                .map(|s| server_json(core, s, false))
                .collect(),
        )),
        "server_status" => {
            let id = server_id(ctx, p)?;
            let info = core.server(id).ok_or_else(|| RpcError::params("gone"))?;
            Ok(server_json(core, &info, true))
        }
        "create_server" => create_server(ctx, p).await,
        "import_server" => {
            let path = std::path::PathBuf::from(req_str(p, "path")?);
            let name = opt_str(p, "name")?.map(str::to_string);
            let version = opt_str(p, "version")?.map(str::to_string);
            let (id, plan) = core
                .import_path(&path, name, version, opt_bool(p, "accept_eula")?)
                .await?;
            Ok(json!({
                "id": id,
                "detected": if plan.raptr_export { "a server exported from Raptr".to_string() } else { plan.summary() },
                "recipe": plan.new.recipe,
                "notes": plan.detected.notes,
                "state": "installing",
                "next": "Its files are being copied in (the original is left alone), then it installs. Poll server_status until state is \"stopped\", then call start.",
            }))
        }
        "delete_server" => {
            let id = server_id(ctx, p)?;
            confirm(
                p,
                &format!(
                    "This deletes the server {id} and its whole folder, worlds included (backups stay)."
                ),
            )?;
            core.delete(id).await?;
            Ok(json!({ "deleted": id }))
        }
        "start" | "stop" | "restart" | "kill" => {
            let id = server_id(ctx, p)?;
            match method {
                "start" => core.start(id)?,
                "stop" => core.stop(id)?,
                "restart" => core.restart(id)?,
                _ => core.kill(id)?,
            }
            let info = core.server(id).ok_or_else(|| RpcError::params("gone"))?;
            Ok(server_json(core, &info, false))
        }
        "send_command" => {
            let id = server_id(ctx, p)?;
            let command = req_str(p, "command")?;
            if command.contains('\n') {
                return Err(RpcError::params("send one command at a time (no newlines)"));
            }
            // Read first, so the reply's lines (and the echo) all come after it.
            let cursor = ctx.consoles.cursor(id);
            core.send_command(id, command)?;
            Ok(json!({ "sent": command, "cursor": cursor }))
        }
        "console_tail" => {
            let id = server_id(ctx, p)?;
            let lines = opt_u64(p, "lines")?
                .unwrap_or(100)
                .clamp(1, CONSOLE_KEEP as u64) as usize;
            let since = opt_u64(p, "since")?;
            Ok(ctx.consoles.tail(core.paths(), id, lines, since))
        }
        "list_files" => {
            let id = server_id(ctx, p)?;
            let path = opt_str(p, "path")?.unwrap_or("");
            let entries = core.list_files(id, path)?;
            Ok(Value::Array(
                entries
                    .into_iter()
                    .map(|e| {
                        json!({
                            "name": e.name,
                            "path": e.path,
                            "is_dir": e.is_dir,
                            "size": e.size,
                            "modified": e.modified.map(|m| m.to_rfc3339()),
                        })
                    })
                    .collect(),
            ))
        }
        "read_file" => {
            let id = server_id(ctx, p)?;
            let path = req_str(p, "path")?;
            let full = core.file_path(id, path)?;
            if let Ok(meta) = std::fs::metadata(&full)
                && meta.len() > MAX_READ
            {
                return Err(RpcError::new(
                    RpcError::FAILED,
                    format!(
                        "{path} is {} KB; read_file returns text files up to {} KB",
                        meta.len() / 1024,
                        MAX_READ / 1024
                    ),
                ));
            }
            let content = core.read_file(id, path)?;
            Ok(json!({ "path": path, "content": content }))
        }
        "write_file" => {
            let id = server_id(ctx, p)?;
            let path = req_str(p, "path")?;
            let content = req_str(p, "content")?;
            core.write_file(id, path, content)?;
            Ok(json!({ "path": path, "bytes": content.len() }))
        }
        "delete_file" => {
            let id = server_id(ctx, p)?;
            let path = req_str(p, "path")?;
            if path.trim_matches(['/', '.', ' ']).is_empty() {
                return Err(RpcError::params("say which file or folder"));
            }
            confirm(
                p,
                &format!("This moves {path} to the server's trash (restorable for 7 days)."),
            )?;
            core.trash_files(id, &[path.to_string()])?;
            Ok(json!({ "trashed": path }))
        }
        "addons_search" => {
            let id = server_id(ctx, p)?;
            let kind = addon_kind(ctx, id, p)?;
            let query = opt_str(p, "query")?.unwrap_or("");
            let sort = match opt_str(p, "sort")? {
                None | Some("relevance") => modrinth::Sort::Relevance,
                Some("downloads") => modrinth::Sort::Downloads,
                Some("updated") => modrinth::Sort::Updated,
                Some(other) => {
                    return Err(RpcError::params(format!(
                        "\"sort\" is relevance, downloads or updated, not {other:?}"
                    )));
                }
            };
            let hits = core.search_addons(id, kind, query, sort).await?;
            Ok(Value::Array(
                hits.into_iter()
                    .map(|h| {
                        json!({
                            "project_id": h.project_id,
                            "slug": h.slug,
                            "title": h.title,
                            "description": h.description,
                            "author": h.author,
                            "downloads": h.downloads,
                        })
                    })
                    .collect(),
            ))
        }
        "addons_install" => {
            let id = server_id(ctx, p)?;
            let kind = addon_kind(ctx, id, p)?;
            let project = req_str(p, "project")?;
            let files = core.install_addon(id, kind, project).await?;
            Ok(
                json!({ "installed": files, "note": "Add-ons load the next time the server starts." }),
            )
        }
        "addons_list" => {
            let id = server_id(ctx, p)?;
            let kind = addon_kind(ctx, id, p)?;
            let check = opt_bool(p, "check_updates")?;
            let items = core.installed_addons(id, kind, check).await?;
            Ok(Value::Array(
                items
                    .into_iter()
                    .map(|i| {
                        json!({
                            "file": i.file,
                            "name": i.name(),
                            "enabled": i.enabled,
                            "project_id": i.project_id,
                            "version": i.version,
                            "update": i.update,
                        })
                    })
                    .collect(),
            ))
        }
        "backups_list" => {
            let id = server_id(ctx, p)?;
            Ok(Value::Array(
                core.backups(id).iter().map(backup_json).collect(),
            ))
        }
        "backup_create" => {
            let id = server_id(ctx, p)?;
            let info = core.create_backup(id).await?;
            Ok(backup_json(&info))
        }
        "backup_restore" => {
            let id = server_id(ctx, p)?;
            let name = req_str(p, "name")?;
            if !core.backups(id).iter().any(|b| b.name == name) {
                return Err(RpcError::params(format!(
                    "no backup {name:?}; call backups_list"
                )));
            }
            confirm(
                p,
                &format!(
                    "This replaces all of {id}'s files with the backup {name} (the current files are backed up first; the server must be stopped)."
                ),
            )?;
            core.restore_backup(id, name).await?;
            Ok(json!({ "restored": name }))
        }
        "update_check" => {
            let id = server_id(ctx, p)?;
            let update = core.check_server_update(id, opt_bool(p, "force")?).await?;
            Ok(json!({
                "id": id,
                "build": update.build,
                "new_build": update.new_build,
                "new_version": update.new_version,
                "next": if update.new_build.is_some() {
                    "Call update_server to install the new build safely (it backs up first and rolls back if it doesn't run). A newer game version is never installed by update_server."
                } else {
                    "No newer build of this version. A newer game version, if listed, is a version change the user makes in Settings."
                },
            }))
        }
        // Not destructive: it backs up first and rolls back by itself, so no confirm.
        "update_server" => {
            let id = server_id(ctx, p)?;
            let update = core.check_server_update(id, false).await?;
            let Some(to) = update.new_build.clone() else {
                return Ok(json!({ "id": id, "updating": false, "message": "It's up to date." }));
            };
            if let Some(busy) = core.server(id).and_then(|s| s.busy) {
                return Err(RpcError::new(
                    RpcError::FAILED,
                    format!("wait until it's done: {busy}"),
                ));
            }
            drop(core.safe_update(id));
            Ok(json!({
                "id": id,
                "updating": true,
                "from": update.build,
                "to": to,
                "next": "It's updating now: it stops the server (warning players), backs up, installs, starts it and watches it for a minute, rolling back if it fails. Read console_tail for progress; it's done when server_status shows no busy job.",
            }))
        }
        "settings_get" => {
            let mut settings = serde_json::to_value(core.settings()).unwrap_or(Value::Null);
            if let Some(hook) = settings.get_mut("webhook_url")
                && !hook.is_null()
            {
                *hook = json!("(set)");
            }
            Ok(json!({ "data_dir": core.paths().root(), "settings": settings }))
        }
        m if super::game::METHODS.contains(&m) => super::game::dispatch(core, m, p).await,
        m if super::eggs::METHODS.contains(&m) => super::eggs::dispatch(core, m, p).await,
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}; methods: {}", METHODS.join(", ")),
        )),
    }
}

/// The state as a lowercase word: `running`, `stopped`, `install_failed`…
pub fn state_word(state: ServerState) -> &'static str {
    match state {
        ServerState::Installing => "installing",
        ServerState::InstallFailed => "install_failed",
        ServerState::Offline => "stopped",
        ServerState::Starting => "starting",
        ServerState::Running => "running",
        ServerState::Stopping => "stopping",
        ServerState::Crashed => "crashed",
    }
}

/// A server as the control API describes it (`detailed` adds address, stats, errors…).
pub fn server_json(core: &Core, s: &ServerInfo, detailed: bool) -> Value {
    let recipe = core.recipe(&s.config.recipe);
    let port = recipe.as_ref().and_then(|r| r.main_port(&s.config.values));
    let mut v = json!({
        "id": s.config.id,
        "name": s.config.name,
        "game": recipe.as_ref().map(|r| r.game.clone()),
        "recipe": s.config.recipe,
        "version": s.config.version,
        "state": state_word(s.state),
        "port": port,
        "players": s.players.as_ref().map(|p| json!({ "online": p.online, "max": p.max })),
    });
    if detailed {
        let address = port.map(|port| match crate::integrations::network::lan_ip() {
            Some(ip) => format!("{ip}:{port}"),
            None => format!("127.0.0.1:{port}"),
        });
        let extra = json!({
            "recipe_name": recipe.as_ref().map(|r| r.name.clone()),
            "backend": match s.config.backend {
                crate::BackendKind::Native => "native",
                crate::BackendKind::Docker => "docker",
            },
            "last_error": s.last_error,
            "busy": s.busy,
            "address": address,
            "players": s.players.as_ref().map(|p| json!({
                "online": p.online, "max": p.max, "names": p.names,
            })),
            "memory_mb": s.stats.map(|st| st.memory_bytes / (1024 * 1024)),
            "cpu_percent": s.stats.map(|st| (st.cpu_percent * 10.0).round() / 10.0),
            "folder": core.paths().server(&s.config.id),
            "auto_restart": s.config.auto_restart,
            "autostart": s.config.autostart,
            "addon_kinds": core.addon_kinds(&s.config.id).iter().map(|k| k.singular()).collect::<Vec<_>>(),
            "java_needed": s.java_hint,
            "diagnosis": s.diagnosis.as_deref().map(|d| {
                let mut v = json!(d);
                v["fix_label"] = json!(d.fix.as_ref().map(|f| f.label()));
                v
            }),
        });
        if let (Value::Object(v), Value::Object(extra)) = (&mut v, extra) {
            v.extend(extra);
        }
    }
    v
}

/// A recipe's settings, as the control API shows them.
pub(super) fn variables_json(r: &crate::Recipe) -> Vec<Value> {
    r.variables
        .iter()
        .filter(|v| !v.hidden)
        .map(|v| {
            let mut var =
                json!({ "key": v.key, "label": v.label, "default": v.default, "help": v.help });
            if !v.options.is_empty() {
                var["options"] = json!(v.options);
            }
            if v.required {
                var["required"] = json!(true);
            }
            var
        })
        .collect()
}

pub(super) async fn create_server(ctx: &Ctx, p: &Value) -> RpcResult {
    let core = &ctx.core;
    let name = req_str(p, "name")?;
    // Where it runs: on this computer or in a container; unset picks.
    let backend = match opt_str(p, "backend")? {
        None => None,
        Some("native") => Some(crate::BackendKind::Native),
        Some("docker" | "container") => Some(crate::BackendKind::Docker),
        Some(other) => {
            return Err(RpcError::params(format!(
                "\"backend\" is native or container, not {other:?}"
            )));
        }
    };
    // An egg (from eggs_search), or a preset (its egg, run on this computer).
    let preset = match opt_str(p, "preset")? {
        Some(id) => Some(crate::catalog::presets::get(id).ok_or_else(|| {
            RpcError::params(format!("no preset {id:?}; see eggs_search's \"presets\""))
        })?),
        None => None,
    };
    let egg = match (opt_str(p, "egg")?, &preset) {
        (Some(egg), _) => egg.to_string(),
        (None, Some(preset)) => preset.egg.clone(),
        (None, None) => return Err(RpcError::params("pass \"egg\" or \"preset\"")),
    };
    let recipe = match &preset {
        Some(preset) => core.recipe(&preset.recipe()).ok_or_else(|| {
            RpcError::params(format!("{} doesn't run on this computer", preset.name))
        })?,
        None => core
            .egg_recipe(&egg, backend)
            .map_err(|e| RpcError::params(format!("{e} (call eggs_search)")))?,
    };
    let recipe_id = recipe.id.as_str();
    let version = match opt_str(p, "version")? {
        Some(v) => v.to_string(),
        None if recipe.provider.has_versions() => core
            .versions(recipe_id)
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
    let mut values = std::collections::BTreeMap::new();
    match p.get("values") {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for (k, v) in map {
                let v = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => return Err(RpcError::params(format!("value {k:?} must be a string"))),
                };
                values.insert(k.clone(), v);
            }
        }
        Some(_) => return Err(RpcError::params("\"values\" must be an object of strings")),
    }
    let new = NewServer {
        name: name.to_string(),
        recipe: recipe_id.to_string(),
        version: version.clone(),
        values,
        eula_accepted: opt_bool(p, "accept_eula")?,
        backend,
        modpack: None,
        loader_version: None,
    };
    let id = match &preset {
        Some(preset) => core.create_from_preset(&preset.id, new)?,
        None => core.create_from_egg(&egg, new)?,
    };
    Ok(json!({
        "id": id,
        "version": version,
        "state": "installing",
        "next": "It's installing now. Poll server_status until state is \"stopped\" (installed) or \"install_failed\", and read console_tail for progress; then call start.",
    }))
}

fn backup_json(b: &crate::BackupInfo) -> Value {
    json!({
        "name": b.name,
        "created": b.created.to_rfc3339(),
        "size": b.size,
        "automatic": b.automatic,
    })
}

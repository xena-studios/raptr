//! The app-wide methods: settings, the tools on this computer, AI tools, container
//! engines, the doctor and the playit.gg account.

use serde_json::{Value, json};

use crate::Core;
use crate::integrations::playit::Account;
use crate::integrations::{ai_tools, tools};
use crate::protocol as p;
use crate::server::doctor::Status;
use crate::storage::settings::{self, AppSettings};

use super::methods::{parse, reply};
use super::{RpcError, RpcResult};

static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub const METHODS: &[&str] = &[
    "settings_set",
    "tools_list",
    "ai_tools_list",
    "ai_tool_setup",
    "container_engines",
    "doctor",
    "playit_account",
    "playit_link",
    "playit_cancel_link",
    "playit_unlink",
    "crash_report",
    "crash_dismiss",
    "storage_get",
    "storage_move",
    "storage_open",
];

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "settings_set" => {
            let q: p::SettingsSet = parse(params)?;
            // Read, change and save as one step, so two quick changes can't undo each other.
            let _one_at_a_time = SETTINGS_WRITE.lock().unwrap_or_else(|e| e.into_inner());
            let new = apply(core.settings(), q)?;
            core.set_settings(&new)?;
            reply(settings_view(core))
        }
        "storage_get" => {
            parse::<p::NoParams>(params)?;
            reply(storage_view(core).await)
        }
        "storage_move" => {
            let q: p::StorageMoveParams = parse(params)?;
            let to = some_text(q.to).map(std::path::PathBuf::from);
            let mover = core.clone();
            tokio::task::spawn_blocking(move || mover.move_storage(to))
                .await
                .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))??;
            reply(storage_view(core).await)
        }
        "storage_open" => {
            let q: p::StorageOpen = parse(params)?;
            let folder = match q.folder {
                p::StorageFolder::Data => core.paths().root().to_path_buf(),
                p::StorageFolder::Servers => core.paths().storage_root(),
            };
            tokio::task::spawn_blocking(move || {
                let _ = std::fs::create_dir_all(&folder);
                tools::reveal(&folder)
            })
            .await
            .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))??;
            reply(p::Opened {
                opened: tools::file_manager_name().to_string(),
            })
        }
        "tools_list" => {
            parse::<p::NoParams>(params)?;
            let found = tokio::task::spawn_blocking(tools::redetect)
                .await
                .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))?;
            let listed = |known: Vec<(&str, &str)>, installed: &[tools::Found]| {
                known
                    .into_iter()
                    .map(|(id, name)| p::Tool {
                        id: id.into(),
                        name: name.into(),
                        installed: installed.iter().any(|f| f.id == id),
                    })
                    .collect::<Vec<_>>()
            };
            reply(p::Tools {
                editors: listed(tools::known_editors().collect(), &found.editors),
                terminals: listed(tools::known_terminals().collect(), &found.terminals),
                assistants: tools::ASSISTANTS
                    .iter()
                    .map(|a| p::Tool {
                        id: a.id.into(),
                        name: a.name.into(),
                        installed: found.assistants.iter().any(|f| f.id == a.id),
                    })
                    .collect(),
                file_manager: tools::file_manager_name().into(),
            })
        }
        "ai_tools_list" => {
            parse::<p::NoParams>(params)?;
            let root = core.paths().root().to_path_buf();
            let args = ai_tools::mcp_args(&core.settings().mcp_tools);
            let list = tokio::task::spawn_blocking(move || {
                match ai_tools::binary_for_tools(&root) {
                    Ok(app) => ai_tools::statuses(&tools::detected(), &app, &args),
                    // Running from somewhere temporary: say how to fix it first.
                    Err(e) => {
                        let mut list = ai_tools::statuses(
                            &tools::detected(),
                            &ai_tools::raptr_binary(),
                            &args,
                        );
                        for t in &mut list {
                            t.can_set_up = false;
                            t.note = Some(e.to_string());
                        }
                        list
                    }
                }
            })
            .await
            .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))?;
            reply(
                list.into_iter()
                    .map(|t| p::AiToolView {
                        id: t.id.into(),
                        name: t.name.into(),
                        installed: t.installed,
                        registered: t.registered,
                        outdated: t.outdated,
                        config: t.config.map(|c| c.display().to_string()),
                        snippet: t.snippet,
                        can_set_up: t.can_set_up,
                        note: t.note,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "ai_tool_setup" => {
            let q: p::AiToolId = parse(params)?;
            let root = core.paths().root().to_path_buf();
            let args = ai_tools::mcp_args(&core.settings().mcp_tools);
            let message = tokio::task::spawn_blocking(move || -> Result<String, RpcError> {
                let found = tools::detected();
                let app = ai_tools::binary_for_tools(&root)?;
                let tool = ai_tools::statuses(&found, &app, &args)
                    .into_iter()
                    .find(|t| t.id == q.tool)
                    .ok_or_else(|| {
                        RpcError::params(format!("no AI tool {:?}; call ai_tools_list", q.tool))
                    })?;
                Ok(ai_tools::set_up(&tool, &found, &app)?)
            })
            .await
            .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))??;
            reply(p::Done { message })
        }
        "container_engines" => {
            parse::<p::NoParams>(params)?;
            let engines = core.container_engines().await;
            let chosen = core.settings().container_engine;
            let problem = if engines.is_empty() {
                core.docker_status().await.problem()
            } else {
                None
            };
            let in_use = chosen
                .as_deref()
                .filter(|id| engines.iter().any(|e| e.kind.id() == *id))
                .or_else(|| engines.first().map(|e| e.kind.id()))
                .map(str::to_string);
            reply(p::Engines {
                engines: engines
                    .iter()
                    .map(|e| p::EngineView {
                        id: e.kind.id().into(),
                        name: e.kind.name().into(),
                        version: e.version.clone(),
                        in_use: in_use.as_deref() == Some(e.kind.id()),
                    })
                    .collect(),
                problem,
            })
        }
        "doctor" => {
            parse::<p::NoParams>(params)?;
            reply(
                core.doctor()
                    .await
                    .into_iter()
                    .map(|c| p::DoctorCheck {
                        title: c.title,
                        status: match c.status {
                            Status::Ok => "ok",
                            Status::Warn => "warn",
                            Status::Fail => "fail",
                        }
                        .into(),
                        detail: c.detail,
                        fix: c.fix,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "playit_account" => {
            parse::<p::NoParams>(params)?;
            reply(account(core))
        }
        "playit_link" => {
            parse::<p::NoParams>(params)?;
            core.playit_link()?;
            reply(account(core))
        }
        "playit_cancel_link" => {
            parse::<p::NoParams>(params)?;
            core.playit_cancel_link();
            reply(account(core))
        }
        "playit_unlink" => {
            parse::<p::NoParams>(params)?;
            core.playit_unlink()?;
            reply(account(core))
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

fn account(core: &Core) -> p::PlayitAccount {
    let status = core.playit_account();
    let (state, url) = match status.account {
        Account::NotLinked => ("not_linked", None),
        Account::Linking { url } => ("linking", Some(url)),
        Account::Linked => ("linked", None),
    };
    p::PlayitAccount {
        state: state.into(),
        url,
        error: status.error,
    }
}

/// The app settings as settings_get shows them (the webhook's address hidden).
pub(super) fn settings_view(core: &Core) -> p::SettingsView {
    let mut settings = serde_json::to_value(core.settings()).unwrap_or(Value::Null);
    if let Some(hook) = settings.get_mut("webhook_url")
        && !hook.is_null()
    {
        *hook = json!("(set)");
    }
    p::SettingsView {
        data_dir: core.paths().root().display().to_string(),
        settings,
    }
}

/// Where servers are kept, for storage_get.
async fn storage_view(core: &Core) -> p::StorageView {
    use crate::storage::location::Phase;
    let moving = core.storage_move_status();
    let running = moving.as_ref().is_some_and(|m| m.running());
    let paths = core.paths().clone();
    let servers = paths.storage_root();
    let (size_bytes, free_bytes) = {
        let servers = servers.clone();
        tokio::task::spawn_blocking(move || {
            let size = (!running).then(|| {
                ["servers", "backups", "trash"]
                    .iter()
                    .map(|p| crate::storage::files::size_of(&servers.join(p)))
                    .sum()
            });
            (size, crate::server::tools::free_space(&servers))
        })
        .await
        .unwrap_or((None, None))
    };
    p::StorageView {
        data_dir: paths.root().display().to_string(),
        servers_dir: servers.display().to_string(),
        custom: paths.custom_storage().is_some(),
        size_bytes,
        free_bytes,
        moving: moving.map(|m| p::StorageMove {
            to: m.to.display().to_string(),
            phase: match m.phase {
                Phase::Stopping => p::StorageMovePhase::Stopping,
                Phase::Copying => p::StorageMovePhase::Copying,
                Phase::Switching => p::StorageMovePhase::Switching,
                Phase::Cleaning => p::StorageMovePhase::Cleaning,
                Phase::Done => p::StorageMovePhase::Done,
                Phase::Failed => p::StorageMovePhase::Failed,
            },
            done_bytes: m.done_bytes,
            total_bytes: m.total_bytes,
            error: m.error,
        }),
    }
}

/// A word ("dark", "high-contrast") as one of the settings' enums.
fn word<T: serde::de::DeserializeOwned>(field: &str, value: &str) -> Result<T, RpcError> {
    serde_json::from_value(json!(value))
        .map_err(|_| RpcError::params(format!("\"{field}\": {value:?} isn't one of its values")))
}

fn some_text(value: String) -> Option<String> {
    let value = value.trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn apply(mut s: AppSettings, q: p::SettingsSet) -> Result<AppSettings, RpcError> {
    if let Some(v) = q.theme {
        s.theme = word("theme", &v)?;
    }
    if let Some(v) = q.theme_style {
        s.theme_style = word("theme_style", &v)?;
    }
    if let Some(v) = q.update_channel {
        s.update_channel = word("update_channel", &v)?;
    }
    if let Some(v) = q.text_size {
        if !(settings::MIN_TEXT_SIZE..=settings::MAX_TEXT_SIZE).contains(&v) {
            return Err(RpcError::params(format!(
                "\"text_size\" must be {} to {}",
                settings::MIN_TEXT_SIZE,
                settings::MAX_TEXT_SIZE
            )));
        }
        s.text_size = v;
    }
    if let Some(v) = q.webhook_url {
        let v = some_text(v);
        if let Some(url) = &v
            && !url.starts_with("https://")
        {
            return Err(RpcError::params("\"webhook_url\" must start with https://"));
        }
        s.webhook_url = v;
    }
    if let Some(v) = q.container_engine {
        let v = some_text(v);
        if let Some(id) = &v
            && crate::runtime::docker::engine::EngineKind::from_id(id).is_none()
        {
            return Err(RpcError::params(format!("no container engine {id:?}")));
        }
        s.container_engine = v;
    }
    macro_rules! set {
        ($($field:ident),*) => { $( if let Some(v) = q.$field { s.$field = v; } )* };
    }
    set!(
        check_for_updates,
        open_at_login,
        keep_running_in_menu_bar,
        notifications,
        webhook_power_events,
        webhook_db_down,
        webhook_db_disk,
        webhook_db_connections,
        webhook_db_backups,
        prefer_containers,
        keep_awake,
        look_up_internet_address,
        collapsed_groups,
        cloud_link,
        cloud_allow_unencrypted
    );
    if let Some(v) = q.preferred_editor {
        s.preferred_editor = some_text(v);
    }
    if let Some(v) = q.preferred_terminal {
        s.preferred_terminal = some_text(v);
    }
    if let Some(v) = q.preferred_assistant {
        s.preferred_assistant = some_text(v);
    }
    if let Some(v) = q.mcp_tools {
        let groups =
            p::parse_tool_groups(v.iter().map(String::as_str)).map_err(RpcError::params)?;
        s.mcp_tools = groups
            .into_iter()
            .filter(|g| *g != p::ToolGroup::Core)
            .map(|g| g.name().to_string())
            .collect();
    }
    Ok(s)
}

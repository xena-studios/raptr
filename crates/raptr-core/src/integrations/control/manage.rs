//! The methods that manage a server beyond power: settings, files, backups, add-ons,
//! schedules, activity, fixes, Ask AI and the network.

use std::path::PathBuf;

use chrono::{Local, Weekday};
use serde_json::Value;

use crate::catalog::recipe::{Protocol, RuntimeKind, VariableKind};
use crate::integrations::{network, tools};
use crate::model::BackupSettings;
use crate::protocol as p;
use crate::schedules::{PlayersCondition, Schedule, Step, When};
use crate::storage::activity;
use crate::storage::files::{ArchiveFormat, sftp};
use crate::{Core, ServerInfo};

use super::methods::{confirm, confirm_if_ai, parse, reply, server, settings_of};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "server_settings",
    "server_settings_set",
    "change_version",
    "reinstall",
    "disk_usage",
    "file_create",
    "file_rename",
    "files_move",
    "file_duplicate",
    "files_compress",
    "file_extract",
    "files_import",
    "files_export",
    "files_pull",
    "transfers_list",
    "transfer_cancel",
    "sftp_host_key",
    "files_sftp_import",
    "trash_list",
    "trash_restore",
    "trash_purge",
    "trash_empty",
    "open_path",
    "addon_update",
    "addon_set_enabled",
    "addon_remove",
    "schedules_list",
    "schedule_templates",
    "schedule_preview",
    "schedule_save",
    "schedule_set_enabled",
    "schedule_delete",
    "schedule_run",
    "activity_list",
    "apply_fix",
    "ask_ai",
    "network_info",
    "connection_test",
    "router_info",
    "playit_share",
    "playit_unshare",
    "network_check",
    "port_check",
    "upnp_mappings",
    "upnp_forward",
    "upnp_unforward",
    "domain_check",
    "server_list_ping",
    "activity_summary",
];

static CONFIG_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The Java versions a Java server can be switched to.
const JAVA_CHOICES: [u32; 5] = [8, 11, 17, 21, 25];

fn done(message: impl Into<String>) -> RpcResult {
    reply(p::Done {
        message: message.into(),
    })
}

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(RpcError::FAILED, message)
}

pub(super) async fn dispatch(
    core: &Core,
    caller: &super::Caller,
    method: &str,
    params: &Value,
) -> RpcResult {
    // Only public addresses for Raptr Cloud callers, as files_pull: the computer's own
    // network isn't theirs to reach.
    let public_only = !caller.is_local();
    match method {
        // Settings ---------------------------------------------------------------------
        "server_settings" => {
            let q: p::ServerId = parse(params)?;
            let s = server(core, &q.id)?;
            reply(server_settings(core, &s))
        }
        "server_settings_set" => {
            let q: p::ServerSettingsSet = parse(params)?;
            // One change at a time: each part reads the config, changes it and saves it.
            let _one_at_a_time = CONFIG_WRITE.lock().unwrap_or_else(|e| e.into_inner());
            let s = server(core, &q.id)?;
            set_server_settings(core, &s, q)?;
            reply(server_settings(core, &server(core, &s.config.id)?))
        }
        "change_version" => {
            let q: p::ChangeVersion = parse(params)?;
            let s = server(core, &q.id)?;
            core.change_version(&q.id, &s.config.recipe, &q.version)
                .await?;
            done(format!(
                "It's moving to {} now: backed up first, then reinstalled.",
                q.version
            ))
        }
        "reinstall" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            core.reinstall(&q.id)?;
            done("It's reinstalling now; worlds and settings stay.")
        }
        "disk_usage" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            let (used, free) = core.disk_usage(&q.id).await?;
            reply(p::DiskUsage { used, free })
        }

        // Files ------------------------------------------------------------------------
        "file_create" => {
            let q: p::FileCreate = parse(params)?;
            server(core, &q.id)?;
            let path = if q.folder {
                core.create_folder(&q.id, &q.dir, &q.name)?
            } else {
                core.create_file(&q.id, &q.dir, &q.name)?
            };
            reply(p::PathResult { path })
        }
        "file_rename" => {
            let q: p::FileRename = parse(params)?;
            server(core, &q.id)?;
            reply(p::PathResult {
                path: core.rename_file(&q.id, &q.path, &q.name)?,
            })
        }
        "files_move" => {
            let q: p::FilesMove = parse(params)?;
            server(core, &q.id)?;
            reply(p::Count {
                count: core.move_files(&q.id, &q.paths, &q.to)?,
            })
        }
        "file_duplicate" => {
            let q: p::FilePath = parse(params)?;
            server(core, &q.id)?;
            reply(p::PathResult {
                path: core.duplicate_file(&q.id, &q.path).await?,
            })
        }
        "files_compress" => {
            let q: p::FilesCompress = parse(params)?;
            server(core, &q.id)?;
            if q.names.is_empty() {
                return Err(RpcError::params("pick something to pack"));
            }
            if super::methods::is_ai() {
                core.refuse_packing_database_passwords(&q.id, &q.dir, &q.names)?;
            }
            let format = match q.format {
                p::Archive::Zip => ArchiveFormat::Zip,
                p::Archive::TarGz => ArchiveFormat::TarGz,
            };
            reply(p::PathResult {
                path: core
                    .compress_files(&q.id, &q.dir, q.names, format, q.name)
                    .await?,
            })
        }
        "file_extract" => {
            let q: p::FilePath = parse(params)?;
            server(core, &q.id)?;
            reply(p::Count {
                count: core.extract_file(&q.id, &q.path).await?,
            })
        }
        "files_import" => {
            let q: p::FilesImport = parse(params)?;
            server(core, &q.id)?;
            let sources: Vec<PathBuf> = q.sources.iter().map(PathBuf::from).collect();
            if let Some(relative) = sources.iter().find(|s| !s.is_absolute()) {
                return Err(RpcError::params(format!(
                    "{} isn't an absolute path",
                    relative.display()
                )));
            }
            reply(p::PathsResult {
                paths: core.import_files(&q.id, &q.dir, sources).await?,
            })
        }
        "files_export" => {
            let q: p::FilesExport = parse(params)?;
            server(core, &q.id)?;
            if q.paths.is_empty() {
                return Err(RpcError::params("pick something to export"));
            }
            let to = PathBuf::from(&q.to);
            if !to.is_absolute() {
                return Err(RpcError::params(format!(
                    "{} isn't an absolute path",
                    to.display()
                )));
            }
            if !to.is_dir() {
                return Err(failed(format!("{} isn't a folder", to.display())));
            }
            let written = core.export_files(&q.id, q.paths, to).await?;
            reply(p::PathsResult {
                paths: written
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            })
        }
        "files_pull" => {
            let q: p::FilesPull = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                &format!("This downloads {} into the server {}.", q.url, q.id),
            )?;
            reply(p::JobStarted {
                job: core.start_download(&q.id, &q.dir, &q.url, q.name)?,
            })
        }
        "transfers_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.transfers(&q.id))
        }
        "transfer_cancel" => {
            let q: p::TransferCancel = parse(params)?;
            server(core, &q.id)?;
            reply(p::TransferCancelled {
                cancelled: core.cancel_transfer(&q.id, q.job),
            })
        }
        "sftp_host_key" => {
            let q: p::SftpHostKey = parse(params)?;
            let key = core
                .sftp_host_key(&q.host, q.port.unwrap_or(22), public_only)
                .await?;
            reply(p::HostKey {
                algorithm: key.algorithm,
                fingerprint: key.fingerprint,
            })
        }
        "files_sftp_import" => {
            let q: p::FilesSftpImport = parse(params)?;
            server(core, &q.id)?;
            let login = sftp::Login {
                host: q.host,
                port: q.port.unwrap_or(22),
                user: q.user,
                password: q.password,
                private_key: q.private_key,
                passphrase: q.passphrase,
                public_only,
            };
            reply(p::JobStarted {
                job: core.start_sftp_import(
                    &q.id,
                    &q.dir,
                    login,
                    &q.remote_path,
                    &q.fingerprint,
                )?,
            })
        }
        "trash_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(
                core.trash(&q.id)
                    .into_iter()
                    .map(|t| p::TrashItem {
                        expires: t.expires_in(),
                        entry: t.id,
                        path: t.path,
                        is_dir: t.is_dir,
                        size: t.size,
                        deleted: t.deleted_at.to_rfc3339(),
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "trash_restore" => {
            let q: p::TrashEntryParams = parse(params)?;
            server(core, &q.id)?;
            reply(p::PathResult {
                path: core.restore_from_trash(&q.id, &q.entry)?,
            })
        }
        "trash_purge" => {
            let q: p::TrashPurge = parse(params)?;
            server(core, &q.id)?;
            confirm(q.confirm, "This deletes it for good.")?;
            core.purge_from_trash(&q.id, &q.entry)?;
            done("Deleted for good.")
        }
        "trash_empty" => {
            let q: p::Confirmed = parse(params)?;
            server(core, &q.id)?;
            confirm(q.confirm, "This deletes everything in the trash for good.")?;
            core.empty_trash(&q.id)?;
            done("The trash is empty.")
        }
        "open_path" => {
            let q: p::OpenPath = parse(params)?;
            server(core, &q.id)?;
            open_path(core, q).await
        }

        // Add-ons (backups are in `backups.rs`) ----------------------------------------
        "addon_update" => {
            let q: p::AddonFile = parse(params)?;
            server(core, &q.id)?;
            let kind = super::methods::addon_kind(core, &q.id, q.kind)?;
            let file = core.update_addon(&q.id, kind, &q.file).await?;
            done(format!("Updated to {file}. It loads at the next start."))
        }
        "addon_set_enabled" => {
            let q: p::AddonToggle = parse(params)?;
            server(core, &q.id)?;
            let kind = super::methods::addon_kind(core, &q.id, q.kind)?;
            let on = q.enabled;
            core.set_addon_enabled(&q.id, kind, &q.file, on)?;
            done(if on {
                "Turned on; it loads at the next start."
            } else {
                "Turned off from the next start."
            })
        }
        "addon_remove" => {
            let q: p::AddonRemove = parse(params)?;
            server(core, &q.id)?;
            let kind = super::methods::addon_kind(core, &q.id, q.kind)?;
            confirm(q.confirm, &format!("This removes {}.", q.file))?;
            core.remove_addon(&q.id, kind, &q.file)?;
            done(format!("Moved {} to the trash.", q.file))
        }

        // Schedules --------------------------------------------------------------------
        "schedules_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(
                core.schedules(&q.id)?
                    .iter()
                    .map(|s| schedule_view(core, &q.id, s))
                    .collect::<Vec<_>>(),
            )
        }
        "schedule_templates" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(p::ScheduleTemplates {
                templates: core
                    .schedule_templates(&q.id)
                    .into_iter()
                    .map(|t| {
                        let mut spec = spec_of(&t.schedule);
                        spec.id = None;
                        p::ScheduleTemplate {
                            key: t.key.into(),
                            title: t.title.into(),
                            description: t.description.into(),
                            schedule: spec,
                        }
                    })
                    .collect(),
                can_announce: core.can_announce(&q.id),
                counts_players: core.reports_players(&q.id),
            })
        }
        "schedule_preview" => {
            let q: p::SchedulePreviewQuery = parse(params)?;
            server(core, &q.id)?;
            let when = when_of(q.when);
            let problem = core.schedule_when_problem(&q.id, &when);
            let now = Local::now().naive_local();
            reply(p::SchedulePreview {
                describe: when.describe(),
                upcoming: rfc3339(when.upcoming(now, chrono::Duration::days(4 * 366), 5)),
                problem,
            })
        }
        "schedule_save" => {
            let q: p::ScheduleSave = parse(params)?;
            server(core, &q.id)?;
            let existing = q.schedule.id.clone();
            let schedule = schedule_of(q.schedule)?;
            if let Some(problem) = schedule.problem() {
                return Err(RpcError::params(problem));
            }
            let saved = match existing {
                Some(sid) => {
                    let before = core
                        .schedules(&q.id)?
                        .into_iter()
                        .find(|s| s.id == sid)
                        .ok_or_else(|| RpcError::params(format!("no schedule {sid:?}")))?;
                    let schedule = Schedule {
                        id: sid,
                        last_run: before.last_run,
                        last_ok: before.last_ok,
                        last_message: before.last_message,
                        ..schedule
                    };
                    core.update_schedule(&q.id, schedule.clone())?;
                    schedule
                }
                None => core.add_schedule(&q.id, schedule)?,
            };
            reply(schedule_view(core, &q.id, &saved))
        }
        "schedule_set_enabled" => {
            let q: p::ScheduleToggle = parse(params)?;
            server(core, &q.id)?;
            let on = q.enabled;
            core.set_schedule_enabled(&q.id, &q.schedule, on)?;
            done(if on { "It's on." } else { "It's off." })
        }
        "schedule_delete" => {
            let q: p::ScheduleDelete = parse(params)?;
            server(core, &q.id)?;
            confirm(q.confirm, "This deletes the schedule.")?;
            core.delete_schedule(&q.id, &q.schedule)?;
            done("Deleted the schedule.")
        }
        "schedule_run" => {
            let q: p::ScheduleRef = parse(params)?;
            server(core, &q.id)?;
            core.run_schedule_now(&q.id, &q.schedule)?;
            done("It's running now; the console shows its steps.")
        }

        // Activity, fixes and Ask AI ------------------------------------------------------
        "activity_list" => {
            let q: p::ActivityQuery = parse(params)?;
            server(core, &q.id)?;
            let limit = q.limit.unwrap_or(200).clamp(1, 5000);
            let filter = activity_filter(&q)?;
            reply(
                core.activity_where(&q.id, &filter, limit)
                    .into_iter()
                    .map(|e| p::ActivityEntry {
                        time: e.time.to_rfc3339(),
                        kind: e.kind.word().to_string(),
                        text: e.text,
                        actor: e.actor,
                        by: e.by,
                        detail: e.detail,
                        event: e.event,
                        subject: e.subject,
                        tab: e.tab,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "activity_summary" => {
            let q: p::ActivitySummaryQuery = parse(params)?;
            server(core, &q.id)?;
            reply(core.activity_summary(&q.id, q.days.unwrap_or(7)))
        }
        "apply_fix" => {
            let q: p::ServerId = parse(params)?;
            let s = server(core, &q.id)?;
            let fix = s
                .diagnosis
                .as_ref()
                .and_then(|d| d.fix.clone())
                .ok_or_else(|| failed("there's no fix to apply; call server_status"))?;
            done(core.apply_fix(&q.id, &fix).await?)
        }
        "ask_ai" => {
            let q: p::AskAi = parse(params)?;
            let s = server(core, &q.id)?;
            ask_ai(core, &s, q.question).await
        }

        // Network ------------------------------------------------------------------------
        "network_info" => {
            let q: p::ServerId = parse(params)?;
            let s = server(core, &q.id)?;
            reply(network_info(core, &s))
        }
        "connection_test" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            let r = core.connection_test(&q.id).await?;
            reply(p::Reachable {
                reachable: r.reachable,
                address: r.address,
                detail: r.detail,
            })
        }
        "router_info" => {
            parse::<p::NoParams>(params)?;
            let r = core.router_info().await?;
            reply(p::RouterView {
                public_ip: r.external_ip.to_string(),
                behind_cgnat: r.behind_cgnat,
                gateway: Some(r.gateway.to_string()),
            })
        }
        "network_check" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.network_check(&q.id).await?)
        }
        "port_check" => {
            let q: p::PortCheckQuery = parse(params)?;
            server(core, &q.id)?;
            if q.port == 0 {
                return Err(RpcError::params("\"port\": pick one from 1 to 65535"));
            }
            reply(core.port_check(&q.id, q.port, q.key.as_deref())?)
        }
        "upnp_mappings" => {
            parse::<p::NoParams>(params)?;
            reply(core.upnp_mappings().await?)
        }
        "upnp_forward" => {
            let q: p::ShareServer = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                &format!("This opens the server {} to the internet.", q.id),
            )?;
            done(core.upnp_forward(&q.id).await?)
        }
        "upnp_unforward" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            done(core.upnp_unforward(&q.id).await?)
        }
        "domain_check" => {
            let q: p::DomainCheckQuery = parse(params)?;
            server(core, &q.id)?;
            reply(core.domain_check(&q.id, &q.domain).await?)
        }
        "server_list_ping" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.server_list_ping(&q.id).await?)
        }
        "playit_share" => {
            let q: p::ShareServer = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This gives the server {} an address anyone on the internet can join.",
                    q.id
                ),
            )?;
            core.playit_share(&q.id)?;
            done("Shared: it gets its playit.gg address when it runs.")
        }
        "playit_unshare" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            core.playit_unshare(&q.id)?;
            done("It's no longer shared through playit.gg.")
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

// Settings -------------------------------------------------------------------------------

pub(super) fn server_settings(core: &Core, s: &ServerInfo) -> p::ServerSettings {
    let c = &s.config;
    let recipe = core.recipe(&c.recipe);
    let values = recipe
        .as_ref()
        .map(|r| {
            let shown = settings_of(r);
            shown
                .into_iter()
                .map(|setting| p::SettingValue {
                    value: c
                        .values
                        .get(&setting.key)
                        .cloned()
                        .unwrap_or_else(|| setting.default.clone()),
                    setting,
                })
                .collect()
        })
        .unwrap_or_default();
    let java = recipe
        .as_ref()
        .is_some_and(|r| r.runtime == RuntimeKind::Java);
    let minecraft = recipe
        .as_ref()
        .is_some_and(crate::server::tools::is_minecraft);
    p::ServerSettings {
        id: c.id.clone(),
        name: c.name.clone(),
        values,
        autostart: c.autostart,
        auto_restart: c.auto_restart,
        upnp: c.upnp,
        stop_when_empty_minutes: c.stop_when_empty_minutes,
        counts_players: core.reports_players(&c.id),
        auto_update: core.auto_update(&c.id),
        backup_every_hours: crate::schedules::backup_every_hours(&c.schedules),
        backups_keep: c.backups.keep.last,
        group: c.group.clone(),
        protected: c.protected,
        runtime: c.backend.into(),
        runtimes: recipe
            .as_ref()
            .map(|r| r.backends.iter().map(|b| (*b).into()).collect())
            .unwrap_or_else(|| vec![c.backend.into()]),
        java: if java {
            c.installed.as_ref().and_then(|i| i.java_major)
        } else {
            None
        },
        java_choices: if java {
            JAVA_CHOICES.to_vec()
        } else {
            Vec::new()
        },
        motd: if minecraft {
            core.motd(&c.id).ok()
        } else {
            None
        },
        version: c.version.clone(),
        has_versions: recipe.as_ref().is_some_and(|r| r.provider.has_versions()),
        memory: recipe
            .as_ref()
            .and_then(|r| core.memory_guide(r, c.modpack.is_some(), Some(&c.id)))
            .map(|g| p::MemoryAdvice {
                recommended_mb: g.recommended_mb,
                total_mb: g.total_mb,
                others_mb: g.others_mb,
            }),
    }
}

fn set_server_settings(
    core: &Core,
    s: &ServerInfo,
    q: p::ServerSettingsSet,
) -> Result<(), RpcError> {
    let id = &s.config.id;
    if let Some(values) = q.values {
        if s.state.can_stop() {
            return Err(failed("stop the server before changing its settings"));
        }
        let mut merged = s.config.values.clone();
        merged.extend(values);
        let name = q.name.clone().unwrap_or_else(|| s.config.name.clone());
        core.update_settings(id, &name, &merged)?;
    } else if let Some(name) = &q.name {
        core.rename(id, name)?;
    }
    if let Some(on) = q.autostart {
        core.set_autostart(id, on)?;
    }
    if let Some(on) = q.auto_restart {
        core.set_auto_restart(id, on)?;
    }
    if let Some(on) = q.upnp {
        core.set_upnp(id, on)?;
    }
    if let Some(minutes) = q.stop_when_empty_minutes {
        core.set_stop_when_empty(id, Some(minutes).filter(|m| *m > 0))?;
    }
    if let Some(on) = q.auto_update {
        core.set_auto_update(id, on)?;
    }
    // How often is the server's "Automatic backup" schedule.
    if let Some(hours) = q.backup_every_hours {
        core.set_backup_every_hours(id, Some(hours).filter(|h| *h > 0))?;
    }
    if let Some(last) = q.backups_keep {
        let now = server(core, id)?.config.backups;
        core.set_backup_settings(
            id,
            BackupSettings {
                // The old single number is the "newest N" rule; the others stay.
                keep: p::Retention { last, ..now.keep },
                ..now
            },
        )?;
    }
    if let Some(group) = &q.group {
        core.set_group(id, Some(group.as_str()).filter(|g| !g.trim().is_empty()))?;
    }
    if let Some(major) = q.java {
        core.set_java_version(id, major)?;
    }
    if let Some(motd) = &q.motd {
        core.set_motd(id, motd)?;
    }
    if let Some(domain) = &q.domain {
        core.set_domain(id, domain)?;
    }
    if let Some(on) = q.protected {
        core.set_protected(id, on)?;
    }
    // The switches above don't write to the activity log themselves: one entry for all.
    if let Some(after) = core.server(id) {
        let changes = switch_changes(&s.config, &after.config);
        if !changes.is_empty() {
            core.log_activity(
                id,
                activity::Event::new(activity::Kind::Settings, "Changed settings")
                    .event("settings")
                    .detail(changes.join("\n")),
            );
        }
    }
    Ok(())
}

/// "Restart after a crash: off → on" for each switch that changed.
fn switch_changes(before: &crate::ServerConfig, after: &crate::ServerConfig) -> Vec<String> {
    use crate::server::change_line;
    let on = |b: bool| if b { "on" } else { "off" };
    let minutes = |m: Option<u32>| m.map_or("off".to_string(), |m| format!("{m} minutes"));
    let hours = |h: Option<u32>| h.map_or("off".to_string(), |h| format!("every {h} hours"));
    let mut out = Vec::new();
    let mut flag = |label: &str, a: bool, b: bool| {
        if a != b {
            out.push(change_line(label, on(a), on(b)));
        }
    };
    flag("Start with Raptr", before.autostart, after.autostart);
    flag(
        "Restart after a crash",
        before.auto_restart,
        after.auto_restart,
    );
    flag("Port forwarding (UPnP)", before.upnp, after.upnp);
    flag("Protected", before.protected, after.protected);
    if before.stop_when_empty_minutes != after.stop_when_empty_minutes {
        out.push(change_line(
            "Stop when empty",
            &minutes(before.stop_when_empty_minutes),
            &minutes(after.stop_when_empty_minutes),
        ));
    }
    let (every_before, every_after) = (
        crate::schedules::backup_every_hours(&before.schedules),
        crate::schedules::backup_every_hours(&after.schedules),
    );
    if every_before != every_after {
        out.push(change_line(
            "Automatic backups",
            &hours(every_before),
            &hours(every_after),
        ));
    }
    if before.backups.keep.last != after.backups.keep.last {
        out.push(change_line(
            "Backups kept",
            &before.backups.keep.last.to_string(),
            &after.backups.keep.last.to_string(),
        ));
    }
    if before.group != after.group {
        out.push(change_line(
            "Group",
            before.group.as_deref().unwrap_or(""),
            after.group.as_deref().unwrap_or(""),
        ));
    }
    out
}

/// The activity list's filter from the query.
fn activity_filter(q: &p::ActivityQuery) -> Result<activity::Filter, RpcError> {
    let before = q
        .before
        .as_deref()
        .map(chrono::DateTime::parse_from_rfc3339)
        .transpose()
        .map_err(|e| RpcError::params(format!("\"before\": not an RFC 3339 time ({e})")))?;
    let kinds = q
        .kinds
        .as_ref()
        .map(|kinds| {
            kinds
                .iter()
                .map(|k| {
                    activity::Kind::parse(k).ok_or_else(|| {
                        RpcError::params(format!(
                            "\"kinds\": no kind {k:?}; use {}",
                            activity::Kind::ALL.map(|k| k.word()).join(", ")
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    Ok(activity::Filter {
        before,
        kinds,
        search: q.search.clone(),
    })
}

// Files ------------------------------------------------------------------------------------

async fn open_path(core: &Core, q: p::OpenPath) -> RpcResult {
    let path = if q.path.is_empty() {
        core.paths().server(&q.id)
    } else {
        core.file_path(&q.id, &q.path)?
    };
    let settings = core.settings();
    let opened = tokio::task::spawn_blocking(move || -> crate::Result<String> {
        let found = tools::detected();
        match q.with {
            p::OpenWith::Editor => {
                let name = found
                    .editor(settings.preferred_editor.as_deref())
                    .map_or("your editor", |e| e.name)
                    .to_string();
                tools::open_in_editor(
                    &found,
                    settings.preferred_editor.as_deref(),
                    settings.preferred_terminal.as_deref(),
                    &path,
                    None,
                )?;
                Ok(name)
            }
            p::OpenWith::Terminal => {
                let dir = if path.is_dir() {
                    path.clone()
                } else {
                    path.parent().map(PathBuf::from).unwrap_or(path.clone())
                };
                let name = found
                    .terminal(settings.preferred_terminal.as_deref())
                    .map_or("a terminal", |t| t.name)
                    .to_string();
                tools::open_terminal(&found, settings.preferred_terminal.as_deref(), &dir, None)?;
                Ok(name)
            }
            p::OpenWith::Reveal => {
                tools::reveal(&path)?;
                Ok(tools::file_manager_name().to_string())
            }
        }
    })
    .await
    .map_err(|e| failed(format!("couldn't open it: {e}")))??;
    reply(p::Opened { opened })
}

// Schedules --------------------------------------------------------------------------------

fn day(d: Weekday) -> p::Day {
    match d {
        Weekday::Mon => p::Day::Mon,
        Weekday::Tue => p::Day::Tue,
        Weekday::Wed => p::Day::Wed,
        Weekday::Thu => p::Day::Thu,
        Weekday::Fri => p::Day::Fri,
        Weekday::Sat => p::Day::Sat,
        Weekday::Sun => p::Day::Sun,
    }
}

fn weekday(d: p::Day) -> Weekday {
    match d {
        p::Day::Mon => Weekday::Mon,
        p::Day::Tue => Weekday::Tue,
        p::Day::Wed => Weekday::Wed,
        p::Day::Thu => Weekday::Thu,
        p::Day::Fri => Weekday::Fri,
        p::Day::Sat => Weekday::Sat,
        p::Day::Sun => Weekday::Sun,
    }
}

pub(super) fn spec_of(s: &Schedule) -> p::ScheduleSpec {
    p::ScheduleSpec {
        id: Some(s.id.clone()),
        name: s.name.clone(),
        enabled: s.enabled,
        only_when_running: s.only_when_running,
        players: match s.players {
            PlayersCondition::Any => p::PlayersCondition::Any,
            PlayersCondition::None => p::PlayersCondition::None,
            PlayersCondition::Some => p::PlayersCondition::Some,
        },
        when: when_spec(&s.when),
        steps: s
            .steps
            .iter()
            .map(|step| match step {
                Step::Command { text } => p::ScheduleStep::Command { text: text.clone() },
                Step::Say { text } => p::ScheduleStep::Say { text: text.clone() },
                Step::Wait { seconds } => p::ScheduleStep::Wait { seconds: *seconds },
                Step::Warn { minutes, about } => p::ScheduleStep::Warn {
                    minutes: *minutes,
                    about: about.clone(),
                },
                Step::WaitForEmpty { max_minutes } => p::ScheduleStep::WaitForEmpty {
                    max_minutes: *max_minutes,
                },
                Step::Backup => p::ScheduleStep::Backup,
                Step::Restart => p::ScheduleStep::Restart,
                Step::Stop => p::ScheduleStep::Stop,
                Step::Start => p::ScheduleStep::Start,
                Step::UpdateServer => p::ScheduleStep::UpdateServer,
            })
            .collect(),
    }
}

fn when_spec(w: &When) -> p::ScheduleWhen {
    let days = |ds: &[Weekday]| ds.iter().copied().map(day).collect::<Vec<_>>();
    match w {
        When::Daily {
            time,
            days: on,
            more_times,
        } => p::ScheduleWhen::Daily {
            time: time.clone(),
            days: days(on),
            more_times: more_times.clone(),
        },
        When::Every {
            minutes,
            from,
            until,
            days: on,
        } => p::ScheduleWhen::Every {
            minutes: *minutes,
            from: from.clone(),
            until: until.clone(),
            days: on.as_deref().map(days),
        },
        When::Monthly { day, time } => p::ScheduleWhen::Monthly {
            day: *day,
            time: time.clone(),
        },
        When::Once { at } => p::ScheduleWhen::Once { at: at.clone() },
        When::Cron { expr } => p::ScheduleWhen::Cron { expr: expr.clone() },
        When::Started => p::ScheduleWhen::Started,
        When::Crashed => p::ScheduleWhen::Crashed,
        When::Empty { minutes } => p::ScheduleWhen::Empty { minutes: *minutes },
    }
}

fn when_of(w: p::ScheduleWhen) -> When {
    let days = |ds: Vec<p::Day>| ds.into_iter().map(weekday).collect::<Vec<_>>();
    match w {
        p::ScheduleWhen::Daily {
            time,
            days: on,
            more_times,
        } => When::Daily {
            time,
            days: days(on),
            more_times,
        },
        p::ScheduleWhen::Every {
            minutes,
            from,
            until,
            days: on,
        } => When::Every {
            minutes,
            from,
            until,
            days: on.map(days),
        },
        p::ScheduleWhen::Monthly { day, time } => When::Monthly { day, time },
        p::ScheduleWhen::Once { at } => When::Once { at },
        p::ScheduleWhen::Cron { expr } => When::Cron { expr },
        p::ScheduleWhen::Started => When::Started,
        p::ScheduleWhen::Crashed => When::Crashed,
        p::ScheduleWhen::Empty { minutes } => When::Empty { minutes },
    }
}

/// A schedule's steps as the protocol has them.
pub(super) fn steps_of(steps: &[p::ScheduleStep]) -> Vec<Step> {
    steps
        .iter()
        .map(|step| match step.clone() {
            p::ScheduleStep::Command { text } => Step::Command { text },
            p::ScheduleStep::Say { text } => Step::Say { text },
            p::ScheduleStep::Wait { seconds } => Step::Wait { seconds },
            p::ScheduleStep::Warn { minutes, about } => Step::Warn { minutes, about },
            p::ScheduleStep::WaitForEmpty { max_minutes } => Step::WaitForEmpty { max_minutes },
            p::ScheduleStep::Backup => Step::Backup,
            p::ScheduleStep::Restart => Step::Restart,
            p::ScheduleStep::Stop => Step::Stop,
            p::ScheduleStep::Start => Step::Start,
            p::ScheduleStep::UpdateServer => Step::UpdateServer,
        })
        .collect()
}

fn schedule_of(spec: p::ScheduleSpec) -> Result<Schedule, RpcError> {
    Ok(Schedule {
        id: spec.id.unwrap_or_default(),
        name: spec.name,
        enabled: spec.enabled,
        only_when_running: spec.only_when_running,
        players: match spec.players {
            p::PlayersCondition::Any => PlayersCondition::Any,
            p::PlayersCondition::None => PlayersCondition::None,
            p::PlayersCondition::Some => PlayersCondition::Some,
        },
        when: when_of(spec.when),
        steps: steps_of(&spec.steps),
        last_run: None,
        last_ok: None,
        last_message: None,
    })
}

/// Local times as RFC 3339 with this computer's offset.
fn rfc3339(times: impl IntoIterator<Item = chrono::NaiveDateTime>) -> Vec<String> {
    times
        .into_iter()
        .filter_map(|t| t.and_local_timezone(Local).earliest())
        .map(|t| t.to_rfc3339())
        .collect()
}

fn schedule_view(core: &Core, id: &str, s: &Schedule) -> p::ScheduleView {
    let now = Local::now().naive_local();
    p::ScheduleView {
        spec: spec_of(s),
        status: s.status(),
        summary: s.summary(),
        next_run: rfc3339(s.next_run(now)).pop(),
        last_run: s.last_run.map(|t| t.to_rfc3339()),
        last_ok: s.last_ok,
        last_message: s.last_message.clone(),
        upcoming: rfc3339(s.upcoming(now, chrono::Duration::days(7), 300)),
        running: core.schedule_running(id, &s.id),
    }
}

// Ask AI -----------------------------------------------------------------------------------

async fn ask_ai(core: &Core, s: &ServerInfo, question: Option<String>) -> RpcResult {
    let name = s.config.name.clone();
    let prompt = match (question, &s.diagnosis) {
        (Some(q), _) if !q.trim().is_empty() => format!(
            "{q}\n\n(This is the folder of my game server \"{name}\", run by Raptr. Its logs are in logs/.)"
        ),
        (_, Some(d)) => d.ai_prompt(&name),
        _ => format!(
            "This is the folder of my game server \"{name}\", run by Raptr. Look at its \
             settings and logs (logs/latest.log) and tell me if anything looks wrong."
        ),
    };
    let dir = core.paths().server(&s.config.id);
    let settings = core.settings();
    let opened = tokio::task::spawn_blocking(move || -> crate::Result<String> {
        let found = tools::detected();
        let assistant = found
            .assistant(settings.preferred_assistant.as_deref())
            .map(|a| a.name.to_string());
        tools::ask_assistant(
            &found,
            settings.preferred_assistant.as_deref(),
            settings.preferred_terminal.as_deref(),
            &dir,
            &prompt,
        )?;
        Ok(assistant.unwrap_or_else(|| "your AI assistant".into()))
    })
    .await
    .map_err(|e| failed(format!("couldn't open it: {e}")))??;
    reply(p::Opened { opened })
}

// Network ----------------------------------------------------------------------------------

fn network_info(core: &Core, s: &ServerInfo) -> p::NetworkInfo {
    let c = &s.config;
    let lan_ip = network::lan_ip();
    let ports: Vec<p::PortInfo> = core
        .recipe(&c.recipe)
        .map(|r| {
            r.variables
                .iter()
                .filter(|v| v.kind == VariableKind::Port)
                .filter_map(|v| {
                    let value = c.values.get(&v.key).unwrap_or(&v.default);
                    Some(p::PortInfo {
                        key: v.key.clone(),
                        label: v.label.clone(),
                        port: value.trim().parse().ok()?,
                        protocol: match v.protocol {
                            Protocol::Tcp => "tcp",
                            Protocol::Udp => "udp",
                            Protocol::Both => "both",
                        }
                        .into(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let share = core.playit_status(&c.id);
    p::NetworkInfo {
        lan_address: ports.first().map(|port| {
            format!(
                "{}:{}",
                lan_ip.map_or("127.0.0.1".into(), |ip| ip.to_string()),
                port.port
            )
        }),
        lan_ip: lan_ip.map(|ip| ip.to_string()),
        ports,
        upnp: c.upnp,
        playit: p::PlayitShare {
            phase: share.phase.label().to_lowercase(),
            address: share.address,
            message: share.message,
        },
        domain: c.domain.clone(),
        minecraft: core
            .recipe(&c.recipe)
            .is_some_and(|r| crate::server::tools::is_minecraft(&r)),
        bedrock_port: core.bedrock_port(&c.id),
    }
}

// Activity export ---------------------------------------------------------------------------

/// The most an export may be: it fits in one Raptr Cloud message.
pub(super) const EXPORT_MAX: usize = 600 * 1024;

/// `activity_export`: one server's activity, or every server `visible` allows, newest
/// first, as JSON or CSV, cut to [`EXPORT_MAX`] (the newest kept).
pub(super) fn activity_export(
    core: &Core,
    q: p::ActivityExport,
    visible: impl Fn(&str) -> bool,
) -> RpcResult {
    let since = q
        .since
        .as_deref()
        .map(chrono::DateTime::parse_from_rfc3339)
        .transpose()
        .map_err(|e| RpcError::params(format!("\"since\": not an RFC 3339 time ({e})")))?;
    let ids: Vec<String> = match &q.id {
        Some(id) => vec![id.clone()],
        None => core
            .servers()
            .into_iter()
            .map(|s| s.config.id)
            .filter(|id| visible(id))
            .collect(),
    };
    let mut rows: Vec<(String, activity::Entry)> = Vec::new();
    for id in ids {
        rows.extend(
            activity::list(core.paths(), &id, usize::MAX)
                .into_iter()
                .take_while(|e| since.is_none_or(|since| e.time >= since))
                .map(|e| (id.clone(), e)),
        );
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.1.time));
    let (mut content, end) = match q.format {
        p::ExportFormat::Json => ("[".to_string(), "]"),
        p::ExportFormat::Csv => (
            "time,server,kind,event,text,actor,by,detail,subject\n".to_string(),
            "",
        ),
    };
    let mut count = 0;
    for (server, e) in &rows {
        let row = match q.format {
            p::ExportFormat::Json => {
                let row = serde_json::json!({
                    "time": e.time.to_rfc3339(),
                    "server": server,
                    "kind": e.kind.word(),
                    "event": e.event,
                    "text": e.text,
                    "actor": e.actor,
                    "by": e.by,
                    "detail": e.detail,
                    "subject": e.subject,
                })
                .to_string();
                if count == 0 { row } else { format!(",{row}") }
            }
            p::ExportFormat::Csv => {
                let fields = [
                    e.time.to_rfc3339(),
                    server.clone(),
                    e.kind.word().to_string(),
                    e.event.clone().unwrap_or_default(),
                    e.text.clone(),
                    e.actor.clone().unwrap_or_default(),
                    e.by.clone().unwrap_or_default(),
                    e.detail.clone().unwrap_or_default(),
                    e.subject.clone().unwrap_or_default(),
                ];
                let mut line = fields
                    .iter()
                    .map(|f| csv_field(f))
                    .collect::<Vec<_>>()
                    .join(",");
                line.push('\n');
                line
            }
        };
        if content.len() + row.len() + end.len() > EXPORT_MAX {
            break;
        }
        content.push_str(&row);
        count += 1;
    }
    content.push_str(end);
    let ext = match q.format {
        p::ExportFormat::Json => "json",
        p::ExportFormat::Csv => "csv",
    };
    reply(p::ActivityExported {
        format: q.format,
        filename: format!(
            "raptr-activity-{}-{}.{ext}",
            q.id.as_deref().unwrap_or("all"),
            chrono::Local::now().format("%Y-%m-%d")
        ),
        content,
        count,
        truncated: count < rows.len(),
    })
}

/// One CSV field (RFC 4180): quoted when it holds a comma, quote or line break, with
/// quotes doubled. One that a spreadsheet would run as a formula (`=`, `+`, `-`, `@`)
/// gets a `'` first: activity holds player names and console text.
pub(super) fn csv_field(text: &str) -> String {
    let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

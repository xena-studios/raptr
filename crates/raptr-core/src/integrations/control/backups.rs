//! The backup methods: a server's backups here and at destinations, browsing and
//! restoring them, the overview and settings, and the destinations themselves.

use serde_json::Value;

use crate::Core;
use crate::protocol as p;
use crate::storage::backup::api::to_protocol;

use super::methods::{confirm, confirm_if_ai, parse, reply, server};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "backups_list",
    "backup_create",
    "backup_restore",
    "backup_delete",
    "backup_label",
    "backup_files",
    "backup_restore_files",
    "backups_overview",
    "backup_settings_set",
    "backup_copy",
    "backup_destinations_list",
    "backup_destination_test",
    "backup_destination_save",
    "backup_destination_delete",
];

fn done(message: impl Into<String>) -> RpcResult {
    reply(p::Done {
        message: message.into(),
    })
}

/// The backup, checked to exist somewhere.
async fn backup(core: &Core, id: &str, name: &str) -> Result<p::Backup, RpcError> {
    core.backups_everywhere(id)
        .await?
        .into_iter()
        .find(|b| b.name == name)
        .ok_or_else(|| RpcError::params(format!("no backup {name:?}; call backups_list")))
}

fn destination(core: &Core, id: &str) -> Result<p::Destination, RpcError> {
    core.backup_destinations()
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| {
            RpcError::params(format!(
                "no destination {id:?}; call backup_destinations_list"
            ))
        })
}

/// "this computer" or the destination's name, for confirmations.
fn place_name(core: &Core, place: &str) -> String {
    if place == crate::storage::backup::api::LOCAL {
        "this computer".into()
    } else {
        destination(core, place)
            .map(|d| d.name)
            .unwrap_or_else(|_| place.to_string())
    }
}

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "backups_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.backups_everywhere(&q.id).await?)
        }
        "backup_create" => {
            let q: p::BackupCreate = parse(params)?;
            server(core, &q.id)?;
            let made = core.create_backup_labeled(&q.id, q.label).await?;
            reply(to_protocol(&made, vec!["local".into()]))
        }
        "backup_restore" => {
            let q: p::BackupRestore = parse(params)?;
            server(core, &q.id)?;
            let found = backup(core, &q.id, &q.name).await?;
            if let Some(from) = &q.from
                && !found.locations.contains(from)
            {
                return Err(RpcError::params(format!(
                    "backup {:?} isn't at {from:?}; it's at: {}",
                    q.name,
                    found.locations.join(", ")
                )));
            }
            let downloaded = if found.locations.iter().any(|l| l == "local") {
                ""
            } else {
                " It's downloaded first."
            };
            let with: Vec<&str> = found
                .databases
                .iter()
                .filter(|d| d.skipped.is_none())
                .filter(|d| q.databases.as_ref().is_none_or(|w| w.contains(&d.id)))
                .map(|d| d.name.as_str())
                .collect();
            let with = if with.is_empty() {
                String::new()
            } else {
                format!(
                    " The databases {} are put back too (their hosts are backed up first).",
                    with.join(", ")
                )
            };
            confirm(
                q.confirm,
                &format!(
                    "This replaces all of {}'s files with the backup {} (the current files are \
                     backed up first; the server must be stopped).{with}{downloaded}",
                    q.id, q.name
                ),
            )?;
            let databases = core
                .restore_backup_from(&q.id, &q.name, q.from, q.databases)
                .await?;
            reply(p::Restored {
                restored: q.name,
                databases,
            })
        }
        "backup_delete" => {
            let q: p::BackupDelete = parse(params)?;
            server(core, &q.id)?;
            let found = backup(core, &q.id, &q.name).await?;
            let places: Vec<String> = match &q.from {
                Some(from) if !from.is_empty() => {
                    if let Some(missing) = from.iter().find(|f| !found.locations.contains(f)) {
                        return Err(RpcError::params(format!(
                            "backup {:?} isn't at {missing:?}; it's at: {}",
                            q.name,
                            found.locations.join(", ")
                        )));
                    }
                    from.clone()
                }
                _ => found.locations.clone(),
            };
            let names: Vec<String> = places.iter().map(|p| place_name(core, p)).collect();
            confirm(
                q.confirm,
                &format!(
                    "This deletes the backup {} from {}.",
                    q.name,
                    names.join(" and ")
                ),
            )?;
            let message = core.delete_backup_from(&q.id, &q.name, q.from).await?;
            done(message)
        }
        "backup_label" => {
            let q: p::BackupLabel = parse(params)?;
            server(core, &q.id)?;
            backup(core, &q.id, &q.name).await?;
            core.label_backup(&q.id, &q.name, &q.label).await?;
            done(if q.label.trim().is_empty() {
                "Removed the note."
            } else {
                "Saved the note."
            })
        }
        "backup_files" => {
            let q: p::BackupFiles = parse(params)?;
            server(core, &q.id)?;
            backup(core, &q.id, &q.name).await?;
            reply(core.backup_files(&q.id, &q.name, q.path).await?)
        }
        "backup_restore_files" => {
            let q: p::BackupRestoreFiles = parse(params)?;
            server(core, &q.id)?;
            backup(core, &q.id, &q.name).await?;
            if q.paths.is_empty() {
                return Err(RpcError::params("pass the \"paths\" to restore"));
            }
            confirm(
                q.confirm,
                &format!(
                    "This puts {} back from the backup {} into {} (what's there now goes to \
                     the trash; the server must be stopped).",
                    q.paths.join(", "),
                    q.name,
                    q.id
                ),
            )?;
            reply(core.restore_backup_files(&q.id, &q.name, q.paths).await?)
        }
        "backups_overview" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.backups_overview(&q.id).await?)
        }
        "backup_settings_set" => {
            let q: p::BackupSettingsSet = parse(params)?;
            server(core, &q.id)?;
            reply(core.set_backup_options(q).await?)
        }
        "backup_copy" => {
            let q: p::BackupCopy = parse(params)?;
            server(core, &q.id)?;
            let to = destination(core, &q.to)?;
            backup(core, &q.id, &q.name).await?;
            core.copy_backup(&q.id, &q.name, &q.to).await?;
            done(format!(
                "Copying to {} in the background; backups_overview shows how it's going.",
                to.name
            ))
        }
        "backup_destinations_list" => {
            parse::<p::NoParams>(params)?;
            reply(core.backup_destinations())
        }
        "backup_destination_test" => {
            let q: p::DestinationInput = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!("This connects to the backup destination {}.", q.name),
            )?;
            reply(core.test_backup_destination(q).await?)
        }
        "backup_destination_save" => {
            let q: p::DestinationInput = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This saves the backup destination {}; backups can be copied there.",
                    q.name
                ),
            )?;
            reply(core.save_backup_destination(q).await?)
        }
        "backup_destination_delete" => {
            let q: p::DestinationDelete = parse(params)?;
            let d = destination(core, &q.id)?;
            confirm(
                q.confirm,
                &if q.delete_backups {
                    format!(
                        "This removes the destination {} and deletes every backup Raptr stored \
                         there.",
                        d.name
                    )
                } else {
                    format!(
                        "This removes the destination {} (the backups there stay, but Raptr \
                         stops copying to it).",
                        d.name
                    )
                },
            )?;
            core.delete_backup_destination(&q.id, q.delete_backups)
                .await?;
            done(if q.delete_backups {
                format!("Removed {} and deleted the backups there.", d.name)
            } else {
                format!("Removed {}.", d.name)
            })
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

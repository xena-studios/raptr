//! The blueprint methods: `blueprint_servers`, `blueprint_link`, `blueprint_unlink`,
//! `blueprint_status`, `blueprint_preview`, `blueprint_sync`, `blueprint_secret_set` and
//! `blueprint_settings` and `blueprint_trust`.

use serde_json::Value;

use crate::Core;
use crate::blueprint::apply::{ChangeKind, What};
use crate::model::BlueprintLink;
use crate::protocol as p;
use crate::server::blueprint::Preview;

use super::methods::{confirm_if_ai, parse, reply, server};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "blueprint_servers",
    "blueprint_link",
    "blueprint_unlink",
    "blueprint_status",
    "blueprint_preview",
    "blueprint_sync",
    "blueprint_secret_set",
    "blueprint_settings",
    "blueprint_save",
    "blueprint_releases",
    "blueprint_pin",
    "blueprint_promote",
    "blueprint_create",
    "blueprint_network",
    "blueprint_network_power",
    "blueprint_dev",
    "blueprint_trust",
];

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "blueprint_servers" => {
            let q: p::BlueprintRepo = parse(params)?;
            let s = core.blueprint_servers(&q.repo, q.r#ref, q.path).await?;
            reply(p::BlueprintServers {
                servers: s.servers,
                plugins: s.plugins,
                repo_eggs: s.repo_eggs,
                once: s.once,
                local: s.local,
                containers: s.containers,
                profiles: s.profiles,
            })
        }
        "blueprint_link" => {
            let q: p::BlueprintLinkParams = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This links the server to the blueprint in {}; syncing puts its files and plugins (code) in the server.",
                    crate::server::blueprint::shown_address(&q.repo)
                ),
            )?;
            let preview = core
                .blueprint_link(
                    &q.id,
                    BlueprintLink {
                        repo: q.repo,
                        r#ref: q.r#ref.filter(|r| !r.trim().is_empty()),
                        path: q.path.filter(|r| !r.trim().is_empty()),
                        server: q.server,
                        sync_before_start: q.sync_before_start,
                        sync_at_next_start: false,
                        queued: None,
                        synced: None,
                        pinned: None,
                        auto: Default::default(),
                        latest: None,
                        dev: false,
                        trusted: q.trusted,
                        profile: q.profile,
                    },
                )
                .await?;
            reply(preview_view(preview))
        }
        "blueprint_unlink" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            core.blueprint_unlink(&q.id)?;
            reply(p::Done {
                message: "Unlinked. Its files stay as they are.".into(),
            })
        }
        "blueprint_status" => {
            let q: p::ServerId = parse(params)?;
            reply(status(core, &q.id)?)
        }
        "blueprint_preview" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(preview_view(core.blueprint_preview(&q.id).await?))
        }
        "blueprint_sync" => {
            let q: p::BlueprintSync = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                "This writes the blueprint's files and plugins into the server (and restarts it, with restart).",
            )?;
            let out = core
                .blueprint_sync(&q.id, q.commit, q.take, q.restart)
                .await?;
            reply(p::BlueprintSyncResult {
                commit: out.commit,
                changed: out.changed as u32,
                checked: out.checked,
                message: out.message,
            })
        }
        "blueprint_secret_set" => {
            let q: p::BlueprintSecretSet = parse(params)?;
            server(core, &q.id)?;
            core.blueprint_set_secret(&q.id, &q.name, &q.value)?;
            reply(p::Done {
                message: if q.value.is_empty() {
                    format!("Cleared {}.", q.name)
                } else {
                    format!("Set {}.", q.name)
                },
            })
        }
        "blueprint_save" => {
            let q: p::BlueprintSave = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                &format!("This writes a blueprint of the server into {}.", q.folder),
            )?;
            let s = core
                .blueprint_save(
                    &q.id,
                    std::path::PathBuf::from(&q.folder),
                    q.link,
                    q.overlays,
                )
                .await?;
            reply(p::BlueprintSaved {
                file: s.file,
                server: s.server,
                files: s.files,
                plugins: s.plugins,
                jars: s.jars,
                secrets: s.secrets,
                left_out: s.left_out,
                linked: s.linked,
            })
        }
        "blueprint_releases" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(
                core.blueprint_releases(&q.id)?
                    .into_iter()
                    .map(|r| p::BlueprintRelease {
                        commit: r.commit,
                        subject: r.subject,
                        at: r.at.to_rfc3339(),
                        changed: r.changed as u32,
                        ok: r.ok,
                        message: r.message,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "blueprint_pin" => {
            let q: p::BlueprintPin = parse(params)?;
            server(core, &q.id)?;
            core.blueprint_pin(&q.id, q.commit.filter(|c| !c.trim().is_empty()))?;
            reply(status(core, &q.id)?)
        }
        "blueprint_promote" => {
            let q: p::BlueprintPromote = parse(params)?;
            server(core, &q.id)?;
            server(core, &q.from)?;
            core.blueprint_promote(&q.id, &q.from)?;
            reply(status(core, &q.id)?)
        }
        "blueprint_create" => {
            let q: p::BlueprintCreate = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This makes the servers in the blueprint in {} and puts its files and plugins (code) in them.",
                    q.repo
                ),
            )?;
            let ids = core
                .blueprint_create(
                    &q.repo,
                    q.r#ref.filter(|r| !r.trim().is_empty()),
                    q.path.filter(|r| !r.trim().is_empty()),
                    q.servers,
                    q.accept_eula,
                    q.trusted,
                    q.profile,
                )
                .await?;
            reply(p::BlueprintCreated { ids })
        }
        "blueprint_network" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            let peers = core.blueprint_network(&q.id).await?;
            reply(
                peers
                    .into_iter()
                    .filter_map(|(id, name)| {
                        let info = core.server(&id)?;
                        Some(p::BlueprintPeer {
                            id,
                            server: name,
                            name: info.config.name,
                            state: info.state.into(),
                        })
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "blueprint_network_power" => {
            let q: p::BlueprintNetworkPower = parse(params)?;
            server(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                "This starts, stops, restarts or syncs every server of the network.",
            )?;
            use crate::server::blueprint::NetworkAction as A;
            let action = match q.action {
                p::NetworkPower::Start => A::Start,
                p::NetworkPower::Stop => A::Stop,
                p::NetworkPower::Restart => A::Restart,
                p::NetworkPower::Sync => A::Sync,
            };
            let message = core.blueprint_network_power(&q.id, action).await?;
            reply(p::Done { message })
        }
        "blueprint_dev" => {
            let q: p::BlueprintDev = parse(params)?;
            server(core, &q.id)?;
            core.blueprint_dev(&q.id, q.on)?;
            reply(status(core, &q.id)?)
        }
        "blueprint_settings" => {
            let q: p::BlueprintSettings = parse(params)?;
            server(core, &q.id)?;
            core.blueprint_settings(
                &q.id,
                q.sync_before_start,
                q.auto.map(Into::into),
                None,
                q.profile,
            )?;
            reply(status(core, &q.id)?)
        }
        "blueprint_trust" => {
            let q: p::BlueprintTrust = parse(params)?;
            server(core, &q.id)?;
            if q.trusted {
                confirm_if_ai(
                    q.confirm,
                    "This trusts the server's blueprint: it can then sync into a server on this computer, where its plugins run as you, and sync new commits by itself.",
                )?;
            }
            core.blueprint_settings(&q.id, None, None, Some(q.trusted), None)?;
            reply(status(core, &q.id)?)
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

fn status(core: &Core, id: &str) -> Result<p::BlueprintStatus, RpcError> {
    let info = server(core, id)?;
    Ok(match info.config.blueprint {
        None => p::BlueprintStatus {
            linked: false,
            repo: None,
            r#ref: None,
            path: None,
            server: None,
            sync_before_start: false,
            sync_at_next_start: false,
            synced: None,
            pinned: None,
            auto: p::BlueprintAuto::Notify,
            latest: None,
            dev: false,
            trusted: false,
            behind: false,
            databases: Vec::new(),
            profile: None,
            problem: None,
        },
        Some(l) => p::BlueprintStatus {
            linked: true,
            repo: Some(crate::server::blueprint::shown_address(&l.repo)),
            r#ref: l.r#ref,
            path: l.path,
            server: Some(l.server),
            sync_before_start: l.sync_before_start,
            sync_at_next_start: l.sync_at_next_start,
            behind: match (&l.latest, &l.synced, &l.pinned) {
                (Some(latest), Some(synced), None) => *latest != synced.commit,
                (Some(_), None, None) => true,
                _ => false,
            },
            dev: l.dev,
            trusted: l.trusted,
            profile: l.profile,
            problem: core.blueprint_problem(id),
            pinned: l.pinned,
            auto: l.auto.into(),
            latest: l.latest,
            synced: l.synced.map(|s| p::BlueprintSynced {
                commit: s.commit,
                subject: s.subject,
                at: s.at.to_rfc3339(),
            }),
            databases: core
                .blueprint_databases(id)
                .into_iter()
                .map(|d| p::BlueprintDatabase {
                    label: d.label,
                    database: d.database,
                    name: d.name,
                    engine: d.engine.name().into(),
                    plugins: d.plugins,
                    shared_with: d.shared_with,
                })
                .collect(),
        },
    })
}

fn preview_view(p: Preview) -> p::BlueprintPreview {
    p::BlueprintPreview {
        commit: p.commit,
        subject: p.subject,
        synced: p.synced,
        changes: p
            .changes
            .into_iter()
            .map(|c| {
                let (from, plugin, version) = match c.from {
                    What::Copy => ("copy", None, None),
                    What::Merge => ("merge", None, None),
                    What::Seed => ("seed", None, None),
                    What::Template => ("template", None, None),
                    What::Remove => ("remove", None, None),
                    What::Plugin { name, version } => ("plugin", Some(name), version),
                };
                p::BlueprintChange {
                    path: c.path,
                    change: match c.change {
                        ChangeKind::Add => "add",
                        ChangeKind::Update => "update",
                        ChangeKind::Remove => "remove",
                        ChangeKind::ChangedOnServer => "changed_on_server",
                    }
                    .into(),
                    from: from.into(),
                    plugin,
                    version,
                }
            })
            .collect(),
        notes: p.notes,
        secrets: p
            .secrets
            .into_iter()
            .map(|s| p::BlueprintSecret {
                name: s.name,
                ask: s.ask,
                optional: s.optional,
                generate: s.generate,
                set: s.set,
            })
            .collect(),
        settings: p.settings,
        once: p.once,
        trusted: p.trusted,
        runs_here: p.runs_here,
        profiles: p.profiles,
        databases: p
            .databases
            .into_iter()
            .map(|d| p::BlueprintDbChange {
                label: d.label,
                kind: d.kind,
                text: d.text,
            })
            .collect(),
    }
}

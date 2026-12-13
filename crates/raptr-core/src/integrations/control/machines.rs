//! The machines this computer reaches over SSH: listing, adding (with a connection
//! test), renaming and removing them, and installing, starting or updating Raptr there
//! (see [`crate::integrations::machines`]).

use std::time::Duration;

use serde_json::Value;

use crate::integrations::machines::{self as m, MachineError};
use crate::protocol as p;

use super::methods::{parse, reply};
use super::{Ctx, RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "machines_list",
    "machine_add",
    "machine_rename",
    "machine_remove",
    "machine_install",
    "machine_start",
    "machine_update",
];

fn failed(e: impl std::fmt::Display) -> RpcError {
    RpcError::new(RpcError::FAILED, e.to_string())
}

fn view(machine: m::Machine) -> p::MachineView {
    p::MachineView {
        id: machine.id,
        name: machine.name,
        local: false,
        ssh: Some(machine.ssh),
    }
}

fn machine(ctx: &Ctx, id: &str) -> Result<m::Machine, RpcError> {
    if id == m::LOCAL {
        return Err(RpcError::params(
            "that's this computer; pick a machine reached over SSH",
        ));
    }
    m::get(ctx.core.paths(), id)?.ok_or_else(|| {
        RpcError::new(
            RpcError::FAILED,
            format!("no machine with id {id:?}; call machines_list to see them"),
        )
    })
}

/// Runs `remote` on machine `id`, sending each line it prints as a `machine_output`
/// event.
async fn run_there(ctx: &Ctx, id: &str, remote: &str, limit: Duration) -> RpcResult {
    let machine = machine(ctx, id)?;
    let events = ctx.events.clone();
    let id = machine.id.clone();
    let outcome = m::run(&machine.ssh, remote, limit, move |line| {
        let _ = events.send(p::Event::MachineOutput {
            machine: id.clone(),
            line: line.to_string(),
        });
    })
    .await
    .map_err(failed)?;
    reply(p::MachineRun {
        ok: outcome.code == Some(0),
        code: outcome.code,
        error: outcome.error.map(|e| e.to_string()),
        output: outcome.output,
    })
}

pub(super) async fn dispatch(ctx: &Ctx, method: &str, params: &Value) -> RpcResult {
    let paths = ctx.core.paths();
    match method {
        "machines_list" => {
            parse::<p::NoParams>(params)?;
            let mut all = vec![p::MachineView {
                id: m::LOCAL.into(),
                name: m::this_machine().name,
                local: true,
                ssh: None,
            }];
            all.extend(m::list(paths)?.into_iter().map(view));
            reply(all)
        }
        "machine_add" => {
            let q: p::MachineAdd = parse(params)?;
            let mut target = m::parse_host(&q.host, q.user);
            target.port = q.port;
            target.identity = q.identity.filter(|i| !i.trim().is_empty());
            m::check(&target)?;
            let (status, hello) = match m::connect(&target, false, None).await {
                Ok((_, hello)) => (p::MachineStatus::Ready, Some(hello)),
                Err(MachineError::NotInstalled { .. }) => (p::MachineStatus::NotInstalled, None),
                Err(MachineError::NotRunning { .. }) => (p::MachineStatus::NotRunning, None),
                Err(e) => return Err(failed(e)),
            };
            let added = m::add(paths, target, q.name)?;
            let _ = ctx.events.send(p::Event::MachinesChanged);
            let version = hello
                .as_ref()
                .and_then(|h| h["version"].as_str())
                .map(str::to_string);
            let info = hello
                .as_ref()
                .and_then(|h| serde_json::from_value::<p::MachineInfo>(h["machine"].clone()).ok());
            reply(p::MachineAdded {
                machine: view(added),
                status,
                compat: version
                    .as_deref()
                    .map(|v| p::compatible(env!("CARGO_PKG_VERSION"), v)),
                version,
                info,
            })
        }
        "machine_rename" => {
            let q: p::MachineRename = parse(params)?;
            let renamed = m::rename(paths, &q.id, &q.name)?;
            let _ = ctx.events.send(p::Event::MachinesChanged);
            reply(view(renamed))
        }
        "machine_remove" => {
            let q: p::MachineId = parse(params)?;
            let removed = m::remove(paths, &q.id)?;
            if removed {
                let _ = ctx.events.send(p::Event::MachinesChanged);
            }
            reply(p::MachineRemoved { removed })
        }
        "machine_install" => {
            let q: p::MachineId = parse(params)?;
            run_there(ctx, &q.id, m::INSTALL_COMMAND, Duration::from_secs(10 * 60)).await
        }
        "machine_start" => {
            let q: p::MachineId = parse(params)?;
            run_there(ctx, &q.id, &m::start_command(), Duration::from_secs(60)).await
        }
        "machine_update" => {
            let q: p::MachineId = parse(params)?;
            run_there(
                ctx,
                &q.id,
                &m::update_command(),
                Duration::from_secs(10 * 60),
            )
            .await
        }
        _ => unreachable!("only METHODS come here"),
    }
}

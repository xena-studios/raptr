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

/// Runs `remote` on `machine`, sending each line it prints as a `machine_output` event.
async fn run_on(
    ctx: &Ctx,
    machine: &m::Machine,
    remote: &str,
    limit: Duration,
) -> Result<p::MachineRun, RpcError> {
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
    Ok(p::MachineRun {
        ok: outcome.code == Some(0),
        code: outcome.code,
        error: outcome.error.map(|e| e.to_string()),
        output: outcome.output,
        root: false,
        warning: None,
    })
}

/// Runs `remote` on machine `id` (see [`run_on`]).
async fn run_there(ctx: &Ctx, id: &str, remote: &str, limit: Duration) -> RpcResult {
    let machine = machine(ctx, id)?;
    reply(run_on(ctx, &machine, remote, limit).await?)
}

/// Installs Raptr on a machine (for `user`, made there, when signed in as root), then
/// checks it keeps running after logout.
async fn install(ctx: &Ctx, q: p::MachineInstall) -> RpcResult {
    let user = q
        .user
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());
    if let Some(user) = &user {
        m::check_service_user(user).map_err(|e| RpcError::params(e.to_string()))?;
    }
    let mut machine = machine(ctx, &q.id)?;
    let mut run = run_on(
        ctx,
        &machine,
        &m::install_command(user.as_deref()),
        Duration::from_secs(10 * 60),
    )
    .await?;
    if !run.ok {
        run.root = run.code == Some(m::ROOT_EXIT);
        return reply(run);
    }
    // Raptr lives with that user now: sign in as it from here on.
    if let Some(user) = &user {
        machine = m::set_user(ctx.core.paths(), &machine.id, user)?;
        let _ = ctx.events.send(p::Event::MachinesChanged);
    }
    let host = machine.ssh.host.clone();
    run.warning = match m::run(
        &machine.ssh,
        m::LINGER_CHECK,
        Duration::from_secs(30),
        |_| {},
    )
    .await
    {
        Ok(check) if check.code == Some(0) => m::linger_warning(&host, &check.output),
        Ok(check) => match (check.error, &user) {
            (Some(MachineError::Auth { .. }), Some(user)) => Some(format!(
                "Raptr is installed for {user} on {host}, but this computer can't sign in as \
                 {user} yet. Add your public SSH key to ~{user}/.ssh/authorized_keys there."
            )),
            _ => None,
        },
        Err(_) => None,
    };
    reply(run)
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
        "machine_install" => install(ctx, parse(params)?).await,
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

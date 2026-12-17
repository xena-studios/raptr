//! Removing Raptr from this computer, from the app (Settings → About): what it would
//! take away, and doing it (see [`crate::integrations::uninstall`]). `local_only`.

use std::time::Duration;

use serde_json::Value;

use crate::integrations::uninstall::{self, Options, Places};
use crate::protocol as p;

use super::methods::{confirm, parse, reply};
use super::{Ctx, RpcError, RpcResult};

pub const METHODS: &[&str] = &["uninstall_plan", "uninstall"];

/// How long servers get to stop (and save) first.
const STOP: Duration = Duration::from_secs(30);

pub(super) async fn dispatch(ctx: &Ctx, method: &str, params: &Value) -> RpcResult {
    let core = &ctx.core;
    match method {
        "uninstall_plan" => {
            parse::<p::NoParams>(params)?;
            let paths = core.paths().clone();
            let mut plan = tokio::task::spawn_blocking(move || {
                uninstall::plan(&paths, &Places::system().with_installed_command())
            })
            .await
            .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))?;
            let running = core.running_count();
            if running > 0 {
                plan.remove.insert(
                    0,
                    p::UninstallItem {
                        kind: p::UninstallKind::Servers,
                        what: match running {
                            1 => "Stop the running server (it saves first)".into(),
                            n => format!("Stop the {n} running servers (they save first)"),
                        },
                        path: None,
                        bytes: None,
                    },
                );
            }
            uninstall::add_containers(core.paths(), &mut plan).await;
            reply(plan)
        }
        "uninstall" => {
            let q: p::UninstallParams = parse(params)?;
            confirm(
                q.confirm,
                if q.delete_data {
                    "This removes Raptr and deletes every server, backup and database."
                } else {
                    "This removes Raptr from this computer (your servers stay)."
                },
            )?;
            // Servers stop (and save) before anything goes.
            let stopping = core.clone();
            tokio::task::spawn_blocking(move || stopping.shutdown(STOP))
                .await
                .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))?;
            if !q.delete_data && core.settings().open_at_login {
                // So opening the app again later doesn't sign it up again.
                let mut settings = core.settings();
                settings.open_at_login = false;
                let _ = core.set_settings(&settings);
            }
            let options = Options {
                delete_data: q.delete_data,
                now: false,
                installer: false,
            };
            let report = uninstall::run(
                core.paths(),
                &Places::system().with_installed_command(),
                options,
                Some(&ctx.link),
            )
            .await;
            reply(report)
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

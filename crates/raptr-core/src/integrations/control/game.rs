//! The players and worlds methods (Minecraft): `players_list`, `player_action`,
//! `worlds_list`, `world_switch`, `world_reset` and `world_seed`. The CLI calls
//! [`call`] directly when no owner is running.

use serde_json::Value;

use crate::Core;
use crate::minecraft::players::Action;
use crate::protocol as p;

use super::methods::{confirm, confirm_if_ai, parse, reply, server};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "players_list",
    "player_action",
    "worlds_list",
    "world_switch",
    "world_reset",
    "world_seed",
];

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "players_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.players(&q.id).await?)
        }
        "player_action" => {
            let q: p::PlayerAction = parse(params)?;
            server(core, &q.id)?;
            if matches!(
                q.action,
                p::PlayerActionKind::Op | p::PlayerActionKind::Deop
            ) {
                confirm_if_ai(
                    q.confirm,
                    "Making a player an operator (or taking it away) changes who controls the server.",
                )?;
            }
            let action = Action::from(q.action);
            let player = match (&q.player, action.needs_player()) {
                (Some(player), true) => player.as_str(),
                (None, true) => return Err(RpcError::params("missing \"player\"")),
                (_, false) => "",
            };
            reply(
                core.player_action(&q.id, action, player, q.reason.as_deref())
                    .await?,
            )
        }
        "worlds_list" => {
            let q: p::ServerId = parse(params)?;
            server(core, &q.id)?;
            reply(core.worlds(&q.id).await?)
        }
        "world_switch" => {
            let q: p::WorldSwitch = parse(params)?;
            server(core, &q.id)?;
            core.switch_world(&q.id, &q.world)?;
            reply(p::WorldSwitched {
                active: q.world,
                note: "The server plays this world from its next start.".into(),
            })
        }
        "world_reset" => {
            let q: p::WorldReset = parse(params)?;
            server(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This deletes the world {} of {} so a new one is made at the next start (a \
                     backup is made first; the server must be stopped).",
                    q.world
                        .as_deref()
                        .map_or("it plays".to_string(), |n| format!("{n:?}")),
                    q.id
                ),
            )?;
            let reset = core
                .reset_world(&q.id, q.world.as_deref(), q.seed.as_deref())
                .await?;
            reply(p::WorldWasReset {
                reset,
                note: "A backup was made first. Start the server to make the new world.".into(),
            })
        }
        "world_seed" => {
            let q: p::WorldSeed = parse(params)?;
            server(core, &q.id)?;
            core.set_world_seed(&q.id, &q.seed)?;
            reply(p::SeedSet {
                seed: q.seed,
                note: "The seed only affects worlds made from now on, not ones that exist.".into(),
            })
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

/// Runs one of [`METHODS`] on `core` in this process (the CLI, when no owner runs).
pub async fn call(core: &Core, method: &str, params: Value) -> Result<Value, String> {
    dispatch(core, method, &params).await.map_err(|e| e.message)
}

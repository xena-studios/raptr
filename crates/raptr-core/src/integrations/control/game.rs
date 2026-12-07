//! The players and worlds methods (Minecraft): `players_list`, `player_action`,
//! `worlds_list`, `world_switch`, `world_reset` and `world_seed`. The CLI calls
//! [`call`] directly when no owner is running.

use serde_json::{Value, json};

use crate::Core;
use crate::minecraft::players::Action;

use super::methods::confirm;
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "players_list",
    "player_action",
    "worlds_list",
    "world_switch",
    "world_reset",
    "world_seed",
];

fn text<'a>(p: &'a Value, key: &str) -> Result<Option<&'a str>, RpcError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(RpcError::params(format!("\"{key}\" must be a string"))),
    }
}

fn required<'a>(p: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    text(p, key)?.ok_or_else(|| RpcError::params(format!("missing \"{key}\"")))
}

pub(super) async fn dispatch(core: &Core, method: &str, p: &Value) -> RpcResult {
    let id = required(p, "id")?;
    if core.server(id).is_none() {
        return Err(RpcError::new(
            RpcError::FAILED,
            format!("no server with id {id:?}; call list_servers to see them"),
        ));
    }
    match method {
        "players_list" => Ok(to_json(&core.players(id).await?)),
        "player_action" => {
            let word = required(p, "action")?;
            let action = Action::parse(word).ok_or_else(|| {
                RpcError::params(format!(
                    "\"action\" is one of {}, not {word:?}",
                    Action::ALL.map(Action::word).join(", ")
                ))
            })?;
            let player = if action.needs_player() {
                required(p, "player")?
            } else {
                ""
            };
            let reply = core
                .player_action(id, action, player, text(p, "reason")?)
                .await?;
            Ok(to_json(&reply))
        }
        "worlds_list" => Ok(to_json(&core.worlds(id).await?)),
        "world_switch" => {
            let name = required(p, "world")?;
            core.switch_world(id, name)?;
            Ok(
                json!({ "active": name, "note": "The server plays this world from its next start." }),
            )
        }
        "world_reset" => {
            let name = text(p, "world")?;
            confirm(
                p,
                &format!(
                    "This deletes the world {} of {id} so a new one is made at the next start (a backup is made first; the server must be stopped).",
                    name.map_or("it plays".to_string(), |n| format!("{n:?}"))
                ),
            )?;
            let reset = core.reset_world(id, name, text(p, "seed")?).await?;
            Ok(
                json!({ "reset": reset, "note": "A backup was made first. Start the server to make the new world." }),
            )
        }
        "world_seed" => {
            let seed = required(p, "seed")?;
            core.set_world_seed(id, seed)?;
            Ok(
                json!({ "seed": seed, "note": "The seed only affects worlds made from now on, not ones that exist." }),
            )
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

fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

//! Raptr Cloud (Link) methods: linking this machine, its state, and unlinking (see
//! [`crate::integrations::link`]). All `local_only`: never through Raptr Cloud itself.

use serde_json::Value;

use crate::protocol as p;

use super::methods::{parse, reply};
use super::{Ctx, RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "link_status",
    "link_start",
    "link_confirm",
    "link_cancel",
    "unlink",
];

pub(super) async fn dispatch(ctx: &Ctx, method: &str, params: &Value) -> RpcResult {
    let link = &ctx.link;
    match method {
        "link_status" => {
            parse::<p::NoParams>(params)?;
            reply(link.status())
        }
        "link_start" => {
            let q: p::LinkStart = parse(params)?;
            reply(link.start(q).await?)
        }
        "link_confirm" => {
            let q: p::LinkConfirm = parse(params)?;
            reply(link.confirm(q.accept).await?)
        }
        "link_cancel" => {
            parse::<p::NoParams>(params)?;
            reply(link.cancel())
        }
        "unlink" => {
            parse::<p::NoParams>(params)?;
            reply(link.unlink().await?)
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

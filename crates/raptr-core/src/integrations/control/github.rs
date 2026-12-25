//! `github_status`, `github_connect` and `github_disconnect`: this machine's GitHub
//! sign-in ([`crate::integrations::github`]). The token goes in and never comes out.

use serde_json::Value;

use crate::Core;
use crate::integrations::{github, machines};
use crate::protocol as p;

use super::methods::{parse, reply};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &["github_status", "github_connect", "github_disconnect"];

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "github_status" => {
            parse::<p::NoParams>(params)?;
        }
        "github_connect" => {
            // Not `parse`: its error could quote the token.
            let q: p::GitHubConnect = serde_json::from_value(params.clone())
                .map_err(|_| RpcError::params("pass access_token, as text"))?;
            github::connect(core.paths(), &core.inner.http, &q.access_token).await?;
        }
        "github_disconnect" => {
            parse::<p::NoParams>(params)?;
            github::disconnect(core.paths())?;
        }
        _ => {
            return Err(RpcError::new(
                RpcError::NO_METHOD,
                format!("no method {method:?}"),
            ));
        }
    }
    let core = core.clone();
    let status = tokio::task::spawn_blocking(move || status(core.paths()))
        .await
        .map_err(|e| RpcError::new(RpcError::FAILED, e.to_string()))??;
    reply(status)
}

/// The sign-in saved here, or whether there's another token to use (this may run `gh`).
pub fn status(paths: &crate::storage::paths::Paths) -> crate::Result<p::GitHubStatus> {
    let saved = github::load(paths)?;
    Ok(p::GitHubStatus {
        machine: machines::this_machine().name,
        connected: saved.is_some(),
        login: saved.as_ref().map(|s| s.login.clone()),
        expires: saved
            .as_ref()
            .and_then(|s| s.expires)
            .map(|at| at.to_rfc3339()),
        expired: saved.as_ref().is_some_and(github::SignIn::expired),
        can_write: saved.as_ref().is_some_and(|s| s.can_write),
        other_token: saved.is_none() && github::token(paths).is_some(),
    })
}

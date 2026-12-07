//! playit's web API: calls, error replies, and reading tunnels and the agent's run data.

use std::time::Duration;

use serde_json::{Value, json};

use crate::Result;

use super::API;

#[derive(Debug)]
pub(super) enum ApiError {
    /// `{"status":"fail","data":…}`: the request was understood and refused.
    Fail(Value),
    /// The secret isn't valid any more (the agent was removed on playit.gg).
    BadSecret,
    Other(String),
}

impl ApiError {
    pub(super) fn words(&self) -> String {
        match self {
            ApiError::Fail(v) => describe_fail(v),
            ApiError::BadSecret => {
                "playit.gg no longer knows this computer. Link your account again.".into()
            }
            ApiError::Other(e) => e.clone(),
        }
    }
}

/// Reads playit's `{"status": "success" | "fail" | "error", "data": …}` reply.
pub(super) fn parse_reply(http_status: u16, body: &str) -> Result<Value, ApiError> {
    let reply: Value = serde_json::from_str(body).map_err(|_| {
        ApiError::Other(match http_status {
            429 => "playit.gg asked Raptr to slow down. It tries again shortly.".into(),
            s => format!("playit.gg answered with an error (HTTP {s})."),
        })
    })?;
    let data = reply.get("data").cloned().unwrap_or(Value::Null);
    match reply.get("status").and_then(Value::as_str) {
        Some("success") => Ok(data),
        Some("fail") => Err(ApiError::Fail(data)),
        Some("error") => {
            let kind = data.get("type").and_then(Value::as_str).unwrap_or_default();
            let message = data.get("message").cloned().unwrap_or(Value::Null);
            let auth = message.as_str().unwrap_or_default();
            if kind == "auth"
                && matches!(
                    auth,
                    "InvalidAgentKey" | "NoLongerValid" | "AccountDoesNotExist"
                )
            {
                Err(ApiError::BadSecret)
            } else {
                Err(ApiError::Other(format!(
                    "playit.gg: {kind} error ({message})"
                )))
            }
        }
        _ => Err(ApiError::Other(format!(
            "playit.gg sent something unexpected (HTTP {http_status})."
        ))),
    }
}

pub(super) async fn call(
    http: &reqwest::Client,
    secret: Option<&str>,
    path: &str,
    body: Value,
) -> Result<Value, ApiError> {
    let mut request = http
        .post(format!("{API}{path}"))
        .timeout(Duration::from_secs(20))
        .json(&body);
    if let Some(secret) = secret {
        request = request.header("Authorization", format!("Agent-Key {secret}"));
    }
    let response = request
        .send()
        .await
        .map_err(|e| ApiError::Other(format!("Couldn't reach playit.gg ({e}).")))?;
    let status = response.status().as_u16();
    let text = response
        .text()
        .await
        .map_err(|e| ApiError::Other(format!("Couldn't reach playit.gg ({e}).")))?;
    parse_reply(status, &text)
}

/// A refusal from playit, in words.
pub(super) fn describe_fail(data: &Value) -> String {
    let code = data
        .as_str()
        .map(str::to_string)
        .or_else(|| {
            data.get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| data.to_string());
    match code.as_str() {
        "RequiresVerifiedAccount" => {
            "playit.gg needs you to verify your email first (check your inbox), then try again."
                .into()
        }
        "RequiresPlayitPremium"
        | "RegionRequiresPlayitPremium"
        | "PublicPortRequiresPlayitPremium" => "This needs playit.gg Premium.".into(),
        "AgentVersionTooOld" => "The playit agent in this Raptr is too old. Update Raptr.".into(),
        "InvalidPortCount"
        | "AllocRequestNotSupportedByPorts"
        | "EndpointDoesNotSupportProtocol" => "playit.gg can't share this kind of port.".into(),
        other => format!("playit.gg said no ({other})."),
    }
}

/// The address to show for a tunnel from `/v1/tunnels/list`: a custom domain first,
/// then playit's own name, then a bare IP and port.
pub(super) fn pick_address(tunnel: &Value) -> Option<String> {
    let addresses = tunnel.get("connect_addresses")?.as_array()?;
    for wanted in ["domain", "auto", "addr4", "ip4", "addr6"] {
        for a in addresses {
            if a.get("type").and_then(Value::as_str) != Some(wanted) {
                continue;
            }
            let value = a.get("value")?;
            let address = value.get("address").and_then(Value::as_str)?;
            return Some(match value.get("default_port").and_then(Value::as_u64) {
                Some(port) => format!("{address}:{port}"),
                None => address.to_string(),
            });
        }
    }
    None
}

/// The `local_port` the tunnel sends players to.
pub(super) fn tunnel_local_port(tunnel: &Value) -> Option<u16> {
    let fields = tunnel
        .pointer("/origin/details/config_data/fields")?
        .as_array()?;
    fields
        .iter()
        .find(|f| f.get("name").and_then(Value::as_str) == Some("local_port"))
        .and_then(|f| f.get("value").and_then(Value::as_str))
        .and_then(|v| v.parse().ok())
}

pub(super) fn origin_config(port: u16) -> Value {
    json!({ "fields": [
        { "name": "local_ip", "value": "127.0.0.1" },
        { "name": "local_port", "value": port.to_string() },
    ]})
}

/// One tunnel's state, from the agent's run data and the tunnel list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Live {
    pub(super) address: Option<String>,
    pub(super) message: Option<String>,
    pub(super) online: bool,
    /// The message is something to fix, not something to wait for.
    pub(super) problem: bool,
    /// The address last announced in the console.
    pub(super) announced: Option<String>,
}

pub(super) fn find<'a>(list: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    list.get(key)?
        .as_array()?
        .iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(id))
}

pub(super) fn tunnel_live(run: &Value, tunnel: &Value) -> Live {
    let id = tunnel.get("id").and_then(Value::as_str).unwrap_or_default();
    let ours = find(run, "tunnels", id);
    let address = ours
        .and_then(|t| t.get("display_address").and_then(Value::as_str))
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .or_else(|| pick_address(tunnel));
    let pending = find(run, "pending", id)
        .and_then(|t| t.get("status_msg").and_then(Value::as_str))
        .map(|m| format!("playit.gg is setting up the address: {m}"));
    let disabled = ours
        .and_then(|t| t.get("disabled_reason").and_then(Value::as_str))
        .map(|r| (format!("playit.gg turned the address off: {r}"), true));
    let offline = tunnel
        .get("offline_reasons")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .and_then(Value::as_str)
        .map(|reason| {
            let (text, problem) = match reason {
                "AgentOverLimit" => (
                    "Your playit.gg account is over its free limit. Remove unused tunnels or agents on playit.gg.",
                    true,
                ),
                "PublicAllocationPending" => ("Waiting for playit.gg to give an address…", false),
                "PublicAllocationMissing" => ("playit.gg has no address for this yet.", false),
                "TunnelDisabled" => ("The address is turned off on playit.gg.", true),
                "AgentDisabled" => ("This computer is turned off on playit.gg.", true),
                _ => ("playit.gg says the address isn't ready.", false),
            };
            (text.to_string(), problem)
        });
    let (message, problem) = match disabled.or(offline).or(pending.map(|p| (p, false))) {
        Some((m, p)) => (Some(m), p),
        None => (None, false),
    };
    Live {
        online: address.is_some() && message.is_none(),
        address,
        message,
        problem,
        announced: None,
    }
}

//! Network: checking step by step why people can't join, ports (free or in use), the
//! router's UPnP forwards, a domain's DNS records, how the server looks in the
//! multiplayer list, and the activity summary.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// Why can't people join? ---------------------------------------------------------------

#[derive(Debug, Serialize, JsonSchema)]
pub struct NetworkCheck {
    /// In order: running, local, lan, firewall, router, forwarded, internet, playit.
    /// Later steps are "skipped" once one fails that they depend on.
    pub steps: Vec<CheckStep>,
    /// The address people outside should use, when one works (public or playit.gg).
    pub join_address: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CheckStep {
    /// running, local, lan, firewall, router, forwarded, internet or playit.
    pub key: String,
    /// What was checked, in a few words ("Answers on this computer").
    pub label: String,
    /// ok, warn, fail or skipped.
    pub status: String,
    /// What was found, in plain words.
    pub detail: String,
    /// A fix Raptr can do itself: start, upnp_on, forward_now, playit or open_firewall
    /// (opens the system settings). None when the person has to do it.
    pub fix: Option<String>,
}

// Ports ----------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PortCheckQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// The port to check, 1-65535.
    pub port: u16,
    /// The setting this port is for (its key in the server's settings), so the server's
    /// own use of it doesn't count.
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PortCheck {
    pub port: u16,
    pub free: bool,
    /// Who has it: another Raptr server ("Survival (game port)") or "another app".
    pub used_by: Option<String>,
    /// The nearest free port at or above it, when it isn't free.
    pub suggestion: Option<u16>,
}

// UPnP -----------------------------------------------------------------------------------

#[derive(Debug, Serialize, JsonSchema)]
pub struct UpnpMapping {
    pub external_port: u16,
    /// tcp or udp.
    pub protocol: String,
    /// The address on the network it goes to.
    pub internal_client: String,
    pub internal_port: u16,
    pub description: String,
    /// Seconds left; 0 is permanent.
    pub lease_secs: u32,
    /// It goes to this computer.
    pub this_computer: bool,
    /// The Raptr server it's for, when it's one of Raptr's.
    pub server: Option<String>,
}

// Domain ---------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DomainCheckQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// The domain people should join with ("play.example.com").
    pub domain: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DomainCheck {
    pub domain: String,
    /// The records to add at the domain's DNS provider, and whether each is there.
    pub records: Vec<DnsRecord>,
    /// The domain leads to the server.
    pub works: bool,
    /// What people type in the game: the domain, with the port when no SRV record covers it.
    pub join_with: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DnsRecord {
    /// A, AAAA, CNAME or SRV.
    #[serde(rename = "type")]
    pub kind: String,
    /// The record's name ("play.example.com" or "_minecraft._tcp.play.example.com").
    pub name: String,
    /// What it should hold ("203.0.113.9", or "0 5 25566 play.example.com" for SRV).
    pub value: String,
    /// What it holds now, when it's there.
    pub found: Option<String>,
    /// ok, missing or wrong.
    pub status: String,
    /// Not needed for it to work, but nicer (an SRV record when the port is the default).
    pub optional: bool,
}

// Server list --------------------------------------------------------------------------

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListPing {
    /// The description with its § colour codes.
    pub motd: String,
    pub online: u32,
    pub max: u32,
    pub version: String,
    /// The server icon as a data: URL, when it has one.
    pub favicon: Option<String>,
    /// Round trip on this computer, in milliseconds.
    pub latency_ms: u32,
}

// Activity summary -----------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivitySummaryQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// How many days back, today included (default 7, at most 90).
    #[serde(default)]
    pub days: Option<u32>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActivitySummary {
    /// Oldest first, today last.
    pub days: Vec<ActivityDay>,
    /// Entries of each kind in the whole log.
    pub counts: BTreeMap<String, u32>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActivityDay {
    /// YYYY-MM-DD, local time.
    pub date: String,
    /// Seconds the server was running that day.
    pub uptime_secs: u32,
    pub starts: u32,
    pub crashes: u32,
    pub backups: u32,
    /// The most players on at once, when Raptr saw it running.
    pub peak_players: Option<u32>,
}

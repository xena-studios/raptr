//! A database host's health (decision 0010, stage 3): its numbers and its activity.

use serde_json::Value;

use crate::Core;
use crate::databases::metrics::HostMetrics;
use crate::protocol as p;

use super::methods::{parse, reply};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &["db_host_metrics", "db_host_activity"];

const MB: u64 = 1024 * 1024;

pub(super) fn metrics_view(id: &str, m: &HostMetrics) -> p::DbHostMetrics {
    p::DbHostMetrics {
        id: id.to_string(),
        state: super::databases::state(m.state),
        started_at: m.started_at.clone(),
        cpu_percent: m.cpu_percent.map(|c| (f64::from(c) * 10.0).round() / 10.0),
        memory_mb: m.memory_bytes.map(|b| b / MB),
        memory_limit_mb: m.memory_limit_bytes / MB,
        volume_bytes: m.volume_bytes,
        disk_free_bytes: m.disk.map(|d| d.free),
        disk_total_bytes: m.disk.map(|d| d.total),
        connections: m.connections.map(|c| c.current),
        max_connections: m.connections.map(|c| c.max),
        databases: m
            .databases
            .iter()
            .map(|(name, size)| p::DbSize {
                name: name.clone(),
                size_bytes: *size,
            })
            .collect(),
        at: m.at.clone(),
    }
}

fn exists(core: &Core, id: &str) -> Result<(), RpcError> {
    if core.db_hosts().iter().any(|h| h.host.id == id) {
        Ok(())
    } else {
        Err(RpcError::params(format!(
            "no database host {id:?}; call db_hosts_list"
        )))
    }
}

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "db_host_metrics" => {
            let q: p::DbHostMetricsQuery = parse(params)?;
            exists(core, &q.id)?;
            let m = core.db_host_metrics(&q.id).await?;
            reply(metrics_view(&q.id, &m))
        }
        "db_host_activity" => {
            let q: p::DbHostActivityQuery = parse(params)?;
            exists(core, &q.id)?;
            let limit = q.limit.unwrap_or(100).clamp(1, 1000);
            reply(
                core.db_host_activity(&q.id, limit)?
                    .into_iter()
                    .map(|e| p::ActivityEntry {
                        time: e.time.to_rfc3339(),
                        kind: e.kind.word().to_string(),
                        text: e.text,
                        actor: e.actor,
                        by: e.by,
                        detail: e.detail,
                        event: e.event,
                        subject: e.subject,
                        tab: e.tab,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
    }
}

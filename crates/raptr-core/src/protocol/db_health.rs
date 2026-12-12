//! A database host's health (decision 0010, stage 3): its numbers, its activity and its
//! alerts.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DbHostState;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostMetricsQuery {
    /// The host's id, from db_hosts_list.
    pub id: String,
}

/// One database's size.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbSize {
    /// Its name in the engine.
    pub name: String,
    pub size_bytes: u64,
}

/// How a database host is doing. Numbers it couldn't read (it isn't running, or the
/// engine didn't say) are empty.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostMetrics {
    pub id: String,
    pub state: DbHostState,
    /// When it started (RFC 3339), while it runs.
    pub started_at: Option<String>,
    /// Share of the whole computer's CPU, 0 to 100.
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<u64>,
    /// The most memory it may use.
    pub memory_limit_mb: u64,
    /// What its volume (its data) takes on disk.
    pub volume_bytes: Option<u64>,
    /// Free space on the container engine's disk, where the volume lives.
    pub disk_free_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    /// Open connections (not counting Raptr's own check).
    pub connections: Option<u32>,
    /// The most connections it takes.
    pub max_connections: Option<u32>,
    /// Each database's size, as last read.
    pub databases: Vec<DbSize>,
    /// When these were read (RFC 3339).
    pub at: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostActivityQuery {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// At most this many, newest first (default 100).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// What a database host alert is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbAlertKind {
    /// It stopped by itself (or its container engine did).
    Down,
    /// The disk its data is on is nearly full.
    Disk,
    /// Its connections are near the most it takes.
    Connections,
    /// A scheduled backup failed.
    Backup,
}

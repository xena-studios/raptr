//! Alerts to a chat webhook (Discord, Slack, or anything that takes the same JSON),
//! for when a server crashes, starts, or stops, and when a database host needs a look
//! (`databases::alerts`). Off until a webhook is set.

use crate::storage::settings::AppSettings;

/// Sends `text` to the configured webhook, if alerts for `event` are on.
pub async fn send(http: &reqwest::Client, settings: &AppSettings, text: &str) {
    if let Err(e) = try_send(http, settings, text).await {
        tracing::warn!("webhook alert failed: {e}");
    }
}

/// Sends `text` to the configured webhook, saying why it couldn't.
pub async fn try_send(
    http: &reqwest::Client,
    settings: &AppSettings,
    text: &str,
) -> crate::Result<()> {
    let Some(url) = settings
        .webhook_url
        .as_deref()
        .filter(|u| u.starts_with("https://"))
    else {
        return Err(crate::Error::InvalidState(
            "Set an https:// webhook address first.".into(),
        ));
    };
    // Discord reads "content", Slack reads "text"; each ignores the other.
    let body = serde_json::json!({ "content": text, "text": text, "username": "Raptr" });
    // The address is a secret: keep it out of errors (and so out of the logs).
    http.post(url)
        .json(&body)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(reqwest::Error::without_url)?;
    Ok(())
}

/// Which events go to the webhook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertEvent {
    Crashed,
    Started,
    Stopped,
    BackupFailed,
    /// A database host stopped by itself.
    DbDown,
    /// The disk a database host's data is on is nearly full.
    DbDisk,
    /// A database host's connections stay near the most it takes.
    DbConnections,
    /// A database host's scheduled backup failed.
    DbBackupFailed,
}

pub fn wanted(settings: &AppSettings, event: AlertEvent) -> bool {
    match event {
        AlertEvent::Crashed | AlertEvent::BackupFailed => true,
        AlertEvent::Started | AlertEvent::Stopped => settings.webhook_power_events,
        AlertEvent::DbDown => settings.webhook_db_down,
        AlertEvent::DbDisk => settings.webhook_db_disk,
        AlertEvent::DbConnections => settings.webhook_db_connections,
        AlertEvent::DbBackupFailed => settings.webhook_db_backups,
    }
}

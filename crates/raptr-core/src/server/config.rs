//! Changing a server's settings (name, variables, group, autostart, backups) and the
//! app-wide settings.

use std::collections::BTreeMap;
use std::future::Future;

use crate::integrations::network;
use crate::model::BackupSettings;
use crate::storage::settings;
use crate::{Error, Result};

use super::Core;

/// A domain as typed ("https://Play.Example.com/" → "play.example.com"), checked;
/// `None` for an empty one.
pub fn clean_domain(domain: &str) -> Result<Option<String>> {
    let d = domain.trim().to_ascii_lowercase();
    let d = d
        .strip_prefix("https://")
        .or_else(|| d.strip_prefix("http://"))
        .unwrap_or(&d);
    let d = d.trim_end_matches('/').trim_end_matches('.');
    if d.is_empty() {
        return Ok(None);
    }
    let bad = || {
        Error::InvalidState(format!(
            "{} isn't a domain. Type it like play.example.com, without a port.",
            domain.trim()
        ))
    };
    if d.len() > 253 || !d.contains('.') {
        return Err(bad());
    }
    for label in d.split('.') {
        let ok = !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !ok {
            return Err(bad());
        }
    }
    if d.parse::<std::net::IpAddr>().is_ok()
        || d.split('.').all(|l| l.chars().all(|c| c.is_ascii_digit()))
    {
        return Err(Error::InvalidState(
            "That's an address, not a domain. Type a domain like play.example.com.".into(),
        ));
    }
    Ok(Some(d.to_string()))
}

/// One line of a settings change for the activity log: "Max players: 20 → 30".
pub(crate) fn change_line(label: &str, old: &str, new: &str) -> String {
    let show = |v: &str| {
        if v.trim().is_empty() {
            "(empty)".to_string()
        } else {
            v.to_string()
        }
    };
    format!("{label}: {} → {}", show(old), show(new))
}

impl Core {
    /// Changes a stopped server's name and variables. They apply on the next start.
    pub fn update_settings(
        &self,
        id: &str,
        name: &str,
        values: &BTreeMap<String, String>,
    ) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidState("Give the server a name.".into()));
        }
        let changes = self.inner.modify_config(id, |config| {
            let recipe = self.inner.recipe(&config.recipe).ok_or_else(|| {
                Error::InvalidState("This server's recipe isn't installed.".into())
            })?;
            let new_values = recipe.check_values(values)?;
            let mut changes: Vec<String> = recipe
                .variables
                .iter()
                .filter_map(|v| {
                    let old = config.values.get(&v.key).unwrap_or(&v.default);
                    let new = new_values.get(&v.key)?;
                    (old != new).then(|| change_line(&v.label, old, new))
                })
                .collect();
            if config.name != name {
                changes.insert(0, change_line("Name", &config.name, name));
            }
            config.values = new_values;
            config.name = name.to_string();
            Ok(changes)
        })?;
        if !changes.is_empty() {
            self.inner.log(
                id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Settings,
                    "Changed settings",
                )
                .event("settings")
                .detail(changes.join("\n")),
            );
        }
        Ok(())
    }

    /// Restart the server by itself when it crashes (up to 3 times in 10 minutes).
    /// Applies right away, even while it runs.
    pub fn set_auto_restart(&self, id: &str, on: bool) -> Result<()> {
        self.inner.modify_config(id, |config| {
            config.auto_restart = on;
            Ok(())
        })
    }

    /// Forward the server's ports on the router (UPnP) while it runs. Takes effect at
    /// the next start.
    pub fn set_upnp(&self, id: &str, on: bool) -> Result<()> {
        self.inner.modify_config(id, |config| {
            config.upnp = on;
            Ok(())
        })
    }

    /// The person's own domain for the server ("play.example.com"); empty clears it.
    pub fn set_domain(&self, id: &str, domain: &str) -> Result<()> {
        let domain = clean_domain(domain)?;
        if self.inner.config(id)?.domain == domain {
            return Ok(());
        }
        let old = self.inner.modify_config(id, |config| {
            Ok(std::mem::replace(&mut config.domain, domain.clone()))
        })?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Network,
                match &domain {
                    Some(d) => format!("Set the domain to {d}"),
                    None => "Removed the domain".to_string(),
                },
            )
            .event("domain")
            .subject(domain.clone().unwrap_or_default())
            .detail(change_line(
                "Domain",
                old.as_deref().unwrap_or(""),
                domain.as_deref().unwrap_or(""),
            )),
        );
        Ok(())
    }

    /// The router's internet address, found through UPnP.
    pub fn router_info(&self) -> impl Future<Output = Result<network::RouterInfo>> + 'static {
        self.spawn(network::router_info())
    }

    /// Renames a server. Works while it runs; its folder keeps its old name.
    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidState("Give the server a name.".into()));
        }
        let old = self.inner.modify_config(id, |config| {
            Ok(std::mem::replace(&mut config.name, name.to_string()))
        })?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Settings,
                format!("Renamed from {old}"),
            )
            .event("settings")
            .detail(change_line("Name", &old, name)),
        );
        Ok(())
    }

    /// Files a server under a sidebar group, or takes it out of one (`None`).
    pub fn set_group(&self, id: &str, group: Option<&str>) -> Result<()> {
        let group = group
            .map(str::trim)
            .filter(|g| !g.is_empty())
            .map(str::to_string);
        if group.as_ref().is_some_and(|g| g.chars().count() > 40) {
            return Err(Error::InvalidState(
                "Keep group names under 40 characters.".into(),
            ));
        }
        self.inner.modify_config(id, |config| {
            config.group = group;
            Ok(())
        })
    }

    /// Every group in use, alphabetically.
    pub fn groups(&self) -> Vec<String> {
        let mut groups: Vec<String> = self
            .servers()
            .into_iter()
            .filter_map(|s| s.config.group)
            .collect();
        groups.sort_by_key(|g| g.to_lowercase());
        groups.dedup();
        groups
    }

    /// Renames a group (moving every server in it). Renaming onto an existing group
    /// merges the two.
    pub fn rename_group(&self, old: &str, new: &str) -> Result<()> {
        let new = new.trim();
        if new.is_empty() {
            return Err(Error::InvalidState("Give the group a name.".into()));
        }
        for server in self
            .servers()
            .into_iter()
            .filter(|s| s.config.group.as_deref() == Some(old))
        {
            self.set_group(&server.config.id, Some(new))?;
        }
        let mut settings = self.settings();
        if let Some(entry) = settings.collapsed_groups.iter_mut().find(|g| *g == old) {
            *entry = new.to_string();
            let _ = settings::save(&self.inner.paths, &settings);
        }
        Ok(())
    }

    /// Removes a group; its servers stay, ungrouped.
    pub fn ungroup(&self, group: &str) -> Result<()> {
        for server in self
            .servers()
            .into_iter()
            .filter(|s| s.config.group.as_deref() == Some(group))
        {
            self.set_group(&server.config.id, None)?;
        }
        Ok(())
    }

    /// Folds a sidebar group shut or open (remembered between runs).
    pub fn set_group_collapsed(&self, group: &str, collapsed: bool) -> Result<()> {
        let mut settings = self.settings();
        settings.collapsed_groups.retain(|g| g != group);
        if collapsed {
            settings.collapsed_groups.push(group.to_string());
        }
        settings::save(&self.inner.paths, &settings)
    }

    /// Protect this server (see [`crate::ServerConfig::protected`]).
    pub fn set_protected(&self, id: &str, on: bool) -> Result<()> {
        self.inner.modify_config(id, |config| {
            config.protected = on;
            Ok(())
        })
    }

    /// Start this server whenever Raptr opens.
    pub fn set_autostart(&self, id: &str, on: bool) -> Result<()> {
        self.inner.modify_config(id, |config| {
            config.autostart = on;
            Ok(())
        })
    }

    pub fn settings(&self) -> settings::AppSettings {
        settings::load(&self.inner.paths)
    }

    /// Saves app settings, registering or removing the login item when that changed.
    pub fn set_settings(&self, new: &settings::AppSettings) -> Result<()> {
        let old = self.settings();
        if old.open_at_login != new.open_at_login {
            settings::set_open_at_login(new.open_at_login)?;
        }
        self.inner.awake.set_enabled(new.keep_awake);
        crate::runtime::docker::engine::set_preferred(
            new.container_engine
                .as_deref()
                .and_then(crate::runtime::docker::engine::EngineKind::from_id),
        );
        settings::save(&self.inner.paths, new)
    }

    /// Which automatic backups to keep, and where backups are copied. Keeping nothing
    /// reads as keeping the newest one.
    pub fn set_backup_settings(&self, id: &str, mut settings: BackupSettings) -> Result<()> {
        if crate::storage::backup::retention::keeps_nothing(&settings.keep) {
            settings.keep.last = 1;
        }
        self.inner.modify_config(id, |config| {
            config.backups = settings;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_are_cleaned_and_checked() {
        assert_eq!(
            clean_domain(" https://Play.Example.com./ ")
                .unwrap()
                .as_deref(),
            Some("play.example.com")
        );
        assert_eq!(clean_domain("").unwrap(), None);
        assert!(clean_domain("localhost").is_err());
        assert!(clean_domain("play.example.com:25565").is_err());
        assert!(clean_domain("203.0.113.9").is_err());
        assert!(clean_domain("-bad.example.com").is_err());
    }

    #[test]
    fn change_lines_show_empty_values() {
        assert_eq!(change_line("MOTD", "", "Hi"), "MOTD: (empty) → Hi");
    }
}

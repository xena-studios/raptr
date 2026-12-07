//! Changing a server's settings (name, variables, group, autostart, backups) and the
//! app-wide settings.

use std::collections::BTreeMap;
use std::future::Future;

use crate::integrations::{network, updates};
use crate::model::BackupSettings;
use crate::storage::settings;
use crate::{Error, Result};

use super::Core;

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
        let mut config = self.inner.config(id)?;
        let recipe = self
            .inner
            .recipe(&config.recipe)
            .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
        config.values = recipe.check_values(values)?;
        config.name = name.to_string();
        self.inner.update_config(config)?;
        self.inner.record(
            id,
            crate::storage::activity::Kind::Settings,
            "Changed settings",
        );
        Ok(())
    }

    /// Restart the server by itself when it crashes (up to 3 times in 10 minutes).
    /// Applies right away, even while it runs.
    pub fn set_auto_restart(&self, id: &str, on: bool) -> Result<()> {
        let mut config = self.inner.config(id)?;
        config.auto_restart = on;
        self.inner.update_config(config)
    }

    /// Forward the server's ports on the router (UPnP) while it runs. Takes effect at
    /// the next start.
    pub fn set_upnp(&self, id: &str, on: bool) -> Result<()> {
        let mut config = self.inner.config(id)?;
        config.upnp = on;
        self.inner.update_config(config)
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
        let mut config = self.inner.config(id)?;
        let old = std::mem::replace(&mut config.name, name.to_string());
        self.inner.update_config(config)?;
        self.inner.record(
            id,
            crate::storage::activity::Kind::Settings,
            format!("Renamed from {old}"),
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
        let mut config = self.inner.config(id)?;
        config.group = group;
        self.inner.update_config(config)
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

    /// Start this server whenever Raptr opens.
    pub fn set_autostart(&self, id: &str, on: bool) -> Result<()> {
        let mut config = self.inner.config(id)?;
        config.autostart = on;
        self.inner.update_config(config)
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

    /// A newer release on the chosen channel, if there is one. `force` skips the
    /// hour-long cache (the CHECK NOW button).
    pub fn check_for_updates(
        &self,
        force: bool,
    ) -> impl Future<Output = Result<Option<updates::Update>>> + 'static {
        let http = self.inner.http.clone();
        let paths = self.inner.paths.clone();
        let channel = self.settings().update_channel;
        self.spawn(async move { updates::check(&http, &paths, channel, force).await })
    }

    /// Downloads an update's file and checks it against the signed manifest.
    pub fn download_update(
        &self,
        asset: updates::Asset,
    ) -> impl Future<Output = Result<std::path::PathBuf>> + 'static {
        let http = self.inner.http.clone();
        let paths = self.inner.paths.clone();
        self.spawn(async move { updates::install::fetch(&http, &paths, &asset).await })
    }

    /// How many automatic backups to keep.
    pub fn set_backup_settings(&self, id: &str, settings: BackupSettings) -> Result<()> {
        let mut config = self.inner.config(id)?;
        config.backups = BackupSettings {
            keep: settings.keep.max(1),
            ..settings
        };
        self.inner.update_config(config)
    }
}

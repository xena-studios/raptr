//! Add-ons from Modrinth: which kinds a server takes, search, install, update, remove.

use std::future::Future;
use std::path::PathBuf;

use crate::catalog::recipe;
use crate::minecraft::modrinth;
use crate::{Error, Result};

use super::Core;

impl Core {
    /// The add-on kinds this server takes (plugins, mods, datapacks), in order.
    pub fn addon_kinds(&self, id: &str) -> Vec<recipe::AddonKind> {
        self.inner
            .config(id)
            .ok()
            .and_then(|c| self.inner.recipe(&c.recipe))
            .map(|r| r.addons.iter().map(|a| a.kind).collect())
            .unwrap_or_default()
    }

    /// Searches Modrinth for add-ons of a kind that fit this server.
    pub fn search_addons(
        &self,
        id: &str,
        kind: recipe::AddonKind,
        search: modrinth::Search,
    ) -> impl Future<Output = Result<Vec<crate::protocol::AddonHit>>> + 'static {
        let http = self.inner.http.clone();
        let target = self.addon_target(id, kind);
        self.spawn(async move {
            let (addons, version, _) = target?;
            modrinth::search(&http, &addons, &version, &search).await
        })
    }

    /// The Modrinth categories this server's add-ons of a kind can be searched by.
    pub fn addon_categories(
        &self,
        id: &str,
        kind: recipe::AddonKind,
    ) -> impl Future<Output = Result<Vec<crate::protocol::AddonCategory>>> + 'static {
        let http = self.inner.http.clone();
        let target = self.addon_target(id, kind);
        self.spawn(async move {
            target?;
            modrinth::categories(&http, kind).await
        })
    }

    /// An add-on's full page for this server: what fits, what it needs, and whether
    /// it's installed.
    pub fn addon_project(
        &self,
        id: &str,
        kind: recipe::AddonKind,
        project: &str,
    ) -> impl Future<Output = Result<crate::protocol::AddonProject>> + 'static {
        let http = self.inner.http.clone();
        let target = self.addon_target(id, kind);
        let project = project.to_string();
        self.spawn(async move {
            let (addons, version, server) = target?;
            modrinth::project_page(&http, &addons, &version, &project, &server).await
        })
    }

    /// Installs an add-on (and, for plugins and mods, what it requires): its newest
    /// fitting version, or the `version` id given. Returns the files written. Add-ons
    /// load the next time the server starts.
    pub fn install_addon(
        &self,
        id: &str,
        kind: recipe::AddonKind,
        project_id: &str,
        version_id: Option<&str>,
    ) -> impl Future<Output = Result<Vec<String>>> + 'static {
        let http = self.inner.http.clone();
        let target = self.addon_target(id, kind);
        let project_id = project_id.to_string();
        let version_id = version_id.map(str::to_string);
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move {
            let (addons, version, server) = target?;
            let files = modrinth::install(
                &http,
                &addons,
                &version,
                &project_id,
                version_id.as_deref(),
                &server,
            )
            .await?;
            if let Some(first) = files.first() {
                let mut event = crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Addons,
                    format!("Installed {}", files.join(", ")),
                )
                .event("addon_installed")
                .subject(first.as_str());
                if files.len() > 1 {
                    event = event.detail(format!("With what it needs: {}", files[1..].join(", ")));
                }
                inner.log(&id, event);
            }
            Ok(files)
        })
    }

    /// A kind's add-on files, recognised on Modrinth, optionally with updates.
    pub fn installed_addons(
        &self,
        id: &str,
        kind: recipe::AddonKind,
        check_updates: bool,
    ) -> impl Future<Output = Result<Vec<modrinth::Installed>>> + 'static {
        let http = self.inner.http.clone();
        let target = self.addon_target(id, kind);
        self.spawn(async move {
            let (addons, version, server) = target?;
            modrinth::installed(&http, &addons, &version, &server, check_updates).await
        })
    }

    /// Updates an add-on to its newest fitting version; the old file goes to the trash.
    pub fn update_addon(
        &self,
        id: &str,
        kind: recipe::AddonKind,
        file: &str,
    ) -> impl Future<Output = Result<String>> + 'static {
        let (http, paths) = (self.inner.http.clone(), self.inner.paths.clone());
        let target = self.addon_target(id, kind);
        let (id, file) = (id.to_string(), file.to_string());
        let inner = self.inner.clone();
        self.spawn(async move {
            let (addons, version, _) = target?;
            let new = modrinth::update(&http, &paths, &id, &addons, &version, &file).await?;
            inner.log(
                &id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Addons,
                    format!("Updated {file}"),
                )
                .event("addon_updated")
                .subject(new.as_str())
                .detail(format!("{file} → {new}")),
            );
            Ok(new)
        })
    }

    pub fn set_addon_enabled(
        &self,
        id: &str,
        kind: recipe::AddonKind,
        file: &str,
        enabled: bool,
    ) -> Result<String> {
        let (addons, _, server) = self.addon_target(id, kind)?;
        let renamed = modrinth::set_enabled(&addons, &server, file, enabled)?;
        let verb = if enabled { "Turned on" } else { "Turned off" };
        let name = file.trim_end_matches(".disabled");
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Addons,
                format!("{verb} {name}"),
            )
            .event(if enabled {
                "addon_enabled"
            } else {
                "addon_disabled"
            })
            .subject(name),
        );
        Ok(renamed)
    }

    /// Moves an add-on to the server's trash.
    pub fn remove_addon(&self, id: &str, kind: recipe::AddonKind, file: &str) -> Result<()> {
        let (addons, _, _) = self.addon_target(id, kind)?;
        modrinth::remove(&self.inner.paths, id, &addons, file)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Addons,
                format!("Removed {file}"),
            )
            .event("addon_removed")
            .subject(file),
        );
        Ok(())
    }

    /// An add-on's icon, downloaded once and cached.
    pub fn addon_icon(&self, url: &str) -> impl Future<Output = Result<PathBuf>> + 'static {
        let (http, paths, url) = (
            self.inner.http.clone(),
            self.inner.paths.clone(),
            url.to_string(),
        );
        self.spawn(async move { modrinth::icon(&http, &paths, &url).await })
    }

    fn addon_target(
        &self,
        id: &str,
        kind: recipe::AddonKind,
    ) -> Result<(recipe::Addons, String, PathBuf)> {
        let config = self.inner.config(id)?;
        let addons = self
            .inner
            .recipe(&config.recipe)
            .and_then(|r| r.addons.into_iter().find(|a| a.kind == kind))
            .ok_or_else(|| {
                Error::InvalidState(format!("This server doesn't take {}s.", kind.singular()))
            })?;
        Ok((addons, config.version, self.inner.paths.server(id)))
    }
}

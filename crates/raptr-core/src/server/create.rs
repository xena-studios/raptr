//! Recipes, the server library, versions, and creating a server.

use std::future::Future;
use std::path::Path;

use crate::catalog::recipe::Recipe;
use crate::catalog::{egg as eggs, providers};
use crate::model::BackendKind;
use crate::storage::store;
use crate::{Error, Event, GameVersion, NewServer, Result, ServerConfig, ServerState};

use super::{Core, Entry};

impl Core {
    /// Recipes that run on this computer.
    pub fn recipes(&self) -> Vec<Recipe> {
        self.inner
            .recipes
            .read()
            .unwrap()
            .iter()
            .filter(|r| r.supports_this_os())
            .cloned()
            .collect()
    }

    pub fn recipe(&self, id: &str) -> Option<Recipe> {
        self.inner.recipe(id)
    }

    /// Imports an egg: a Pterodactyl or Pelican egg file (JSON or YAML), or a Raptr
    /// egg's folder. It's saved as `<data>/eggs/<id>/egg.yaml` and runs in Docker.
    /// Returns the recipe and what changed on the way in.
    pub fn import_egg(&self, path: &Path) -> Result<(Recipe, Vec<String>)> {
        let imported = eggs::read_any(path).map_err(Error::InvalidState)?;
        self.save_imported(imported)
    }

    /// Imports an egg from a web address (`https://`, a Pterodactyl or Pelican egg file).
    pub fn import_egg_from_url(
        &self,
        url: &str,
    ) -> impl Future<Output = Result<(Recipe, Vec<String>)>> + 'static {
        let core = self.clone();
        let url = url.trim().to_string();
        self.spawn(async move {
            if !url.starts_with("https://") {
                return Err(Error::InvalidState(
                    "Egg addresses must start with https://".into(),
                ));
            }
            let response = core.inner.http.get(&url).send().await?.error_for_status()?;
            if response.content_length().is_some_and(|n| n > 1024 * 1024) {
                return Err(Error::InvalidState(
                    "That file is too big to be an egg.".into(),
                ));
            }
            let text = response.text().await?;
            let imported = eggs::ptdl::import(&text).map_err(Error::InvalidState)?;
            core.save_imported(imported)
        })
    }

    fn save_imported(&self, imported: eggs::ptdl::Imported) -> Result<(Recipe, Vec<String>)> {
        let recipe = eggs::compile(&imported.egg, imported.install.as_deref(), None)
            .map_err(Error::InvalidState)?;
        if crate::catalog::recipe::is_built_in(&recipe.id) {
            return Err(Error::InvalidState(format!(
                "A built-in server type is already called {}.",
                recipe.id
            )));
        }
        eggs::write_folder(
            &self.inner.paths.eggs().join(&recipe.id),
            &imported.egg,
            imported.install.as_deref(),
            eggs::SCHEMA_URL,
        )?;
        let mut notes = imported.notes;
        if let Some(parts) = &recipe.egg
            && !parts.skipped.is_empty()
        {
            notes.push(format!(
                "These config file rules weren't imported: {}",
                parts.skipped.join(", ")
            ));
        }
        Ok((self.inner.register_recipe(recipe), notes))
    }

    // ---- The server library (see `catalog::library`) ----

    /// Everything the library can make, the ones that run on this computer first.
    pub fn library(&self) -> &'static [crate::catalog::library::Entry] {
        crate::catalog::library::entries()
    }

    /// How a server from this library entry runs: `wanted` if it can, else on this
    /// computer when possible ("Prefer containers" turns that around), else in a
    /// container.
    pub fn library_backend(
        &self,
        entry: &crate::catalog::library::Entry,
        wanted: Option<BackendKind>,
    ) -> Result<BackendKind> {
        let native = entry.native.is_some();
        match wanted {
            Some(BackendKind::Native) if native => Ok(BackendKind::Native),
            Some(BackendKind::Native) => Err(Error::InvalidState(format!(
                "{} only runs in a container here.",
                entry.name
            ))),
            Some(BackendKind::Docker) if entry.container => Ok(BackendKind::Docker),
            Some(BackendKind::Docker) => Err(Error::InvalidState(format!(
                "{} only runs on this computer.",
                entry.name
            ))),
            None if native && !(entry.container && self.settings().prefer_containers) => {
                Ok(BackendKind::Native)
            }
            None if entry.container => Ok(BackendKind::Docker),
            None => Ok(BackendKind::Native),
        }
    }

    /// The server type a library entry makes when it runs on `backend` (or the way
    /// [`Core::library_backend`] picks), to fill in the "New server" form.
    pub fn library_recipe(&self, id: &str, backend: Option<BackendKind>) -> Result<Recipe> {
        let entry = crate::catalog::library::entry(id)
            .ok_or_else(|| Error::InvalidState(format!("{id} isn't in the server library.")))?;
        match (self.library_backend(entry, backend)?, &entry.native) {
            (BackendKind::Native, Some(native)) => self
                .recipe(native)
                .ok_or_else(|| Error::InvalidState(format!("{native} isn't installed."))),
            _ => crate::catalog::library::recipe(id).map_err(Error::InvalidState),
        }
    }

    /// Makes a server from a library entry, on this computer or in a container
    /// (`new.backend`, or the way [`Core::library_backend`] picks). Returns the new id
    /// at once, like [`Core::create`].
    pub fn create_from_library(&self, id: &str, mut new: NewServer) -> Result<String> {
        let entry = crate::catalog::library::entry(id)
            .ok_or_else(|| Error::InvalidState(format!("{id} isn't in the server library.")))?;
        let backend = self.library_backend(entry, new.backend)?;
        if let (BackendKind::Native, Some(native)) = (backend, &entry.native) {
            new.recipe = native.clone();
            new.backend = Some(BackendKind::Native);
            return self.create(new);
        }
        if let (false, Some(note)) = (entry.arch_fit().can_run(), entry.arch_fit().note()) {
            return Err(Error::InvalidState(format!(
                "{} can't run here. {note}",
                entry.name
            )));
        }
        let recipe = crate::catalog::library::recipe(id).map_err(Error::InvalidState)?;
        // Add-ons fit the game version the egg installs, when it's a fixed one.
        if new.version.trim().is_empty()
            && let Some(var) = recipe
                .egg
                .as_ref()
                .and_then(|e| e.version_variable.as_ref())
            && let Some(version) = new.values.get(var).filter(|v| *v != "latest")
        {
            new.version = version.clone();
        }
        let recipe = self.inner.save_library_stub(recipe, id)?;
        new.recipe = recipe.id;
        new.backend = Some(BackendKind::Docker);
        self.create(new)
    }

    /// The versions a recipe offers, newest first.
    pub fn versions(
        &self,
        recipe: &str,
    ) -> impl Future<Output = Result<Vec<GameVersion>>> + 'static {
        let http = self.inner.http.clone();
        let provider = self.inner.recipe(recipe).map(|r| r.provider);
        self.spawn(async move {
            match provider {
                Some(provider) => providers::versions(&http, provider).await,
                None => Err(Error::Other("unknown recipe".into())),
            }
        })
    }

    /// Creates the server's folder and starts installing it. Returns the new id at once;
    /// progress arrives as console lines and state changes.
    pub fn create(&self, new: NewServer) -> Result<String> {
        self.create_with(new, super::install::Extras::default())
    }

    /// [`Self::create`], with more for the install to do (an import, a preset).
    pub(super) fn create_with(
        &self,
        new: NewServer,
        extras: super::install::Extras,
    ) -> Result<String> {
        let id = self.add_new_server(new)?;
        self.spawn_install_with(&id, extras);
        Ok(id)
    }

    /// Checks `new`, then saves it as a server in the `Installing` state. The caller
    /// starts its install.
    pub(super) fn add_new_server(&self, new: NewServer) -> Result<String> {
        let name = new.name.trim();
        if name.is_empty() {
            return Err(Error::InvalidState("Give the server a name.".into()));
        }
        let recipe = self
            .inner
            .recipe(&new.recipe)
            .ok_or_else(|| Error::InvalidState("Pick what kind of server to make.".into()))?;
        if let Some(eula) = recipe.eula.filter(|_| !new.eula_accepted) {
            return Err(Error::InvalidState(format!(
                "Accept the {} first.",
                eula.title()
            )));
        }
        if recipe.provider.has_versions() && new.version.trim().is_empty() {
            return Err(Error::InvalidState("Pick a version.".into()));
        }
        // An egg whose install runs SteamCMD can't install on an ARM Mac.
        let fit = recipe.arch_fit();
        if fit == crate::catalog::library::ArchFit::SteamOnAppleSilicon
            && let Some(note) = fit.note()
        {
            return Err(Error::InvalidState(format!(
                "{} can't run here. {note}",
                recipe.name
            )));
        }
        let values = recipe.check_values(&new.values)?;
        let backend = new.backend.unwrap_or(recipe.backends[0]);
        if !recipe.supports(backend) {
            return Err(Error::InvalidState(format!(
                "{} can't run {}.",
                recipe.name,
                backend.label().to_lowercase()
            )));
        }
        let config = ServerConfig {
            id: store::unique_id(&self.inner.paths, name),
            name: name.to_string(),
            recipe: recipe.id.clone(),
            version: new.version.trim().to_string(),
            values,
            eula_accepted: new.eula_accepted,
            installed: None,
            auto_restart: false,
            upnp: false,
            backend,
            autostart: false,
            restart_at: None,
            group: None,
            schedules: Vec::new(),
            modpack: new.modpack.clone(),
            loader_version: new.loader_version.clone(),
            backups: Default::default(),
            stop_when_empty_minutes: None,
        };
        store::save(&self.inner.paths, &config)?;
        let _ = crate::integrations::agent_guide::write_guide(&self.inner.paths, &config, &recipe);
        let id = config.id.clone();
        self.inner.servers.lock().unwrap().insert(
            id.clone(),
            Entry::new(config, ServerState::Installing, None),
        );
        self.inner.emit(Event::ServersChanged);
        Ok(id)
    }
}

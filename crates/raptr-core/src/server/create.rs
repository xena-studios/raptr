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

    /// Everything the library can make, built-in recipes first.
    pub fn library(&self) -> &'static [crate::catalog::library::Entry] {
        crate::catalog::library::entries()
    }

    /// The recipe a library entry makes, to fill in the "New server" form.
    pub fn library_recipe(&self, id: &str) -> Result<Recipe> {
        let entry = crate::catalog::library::entry(id)
            .ok_or_else(|| Error::InvalidState(format!("{id} isn't in the server library.")))?;
        match &entry.builtin {
            Some(builtin) => self
                .recipe(builtin)
                .ok_or_else(|| Error::InvalidState(format!("{builtin} isn't installed."))),
            None => crate::catalog::library::recipe(id).map_err(Error::InvalidState),
        }
    }

    /// Makes a server from a library entry: a built-in recipe as usual, an egg in
    /// Docker. Returns the new id at once, like [`Core::create`].
    pub fn create_from_library(&self, id: &str, mut new: NewServer) -> Result<String> {
        let entry = crate::catalog::library::entry(id)
            .ok_or_else(|| Error::InvalidState(format!("{id} isn't in the server library.")))?;
        if let Some(builtin) = &entry.builtin {
            new.recipe = builtin.clone();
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
        let recipe = self
            .inner
            .add_recipe(recipe, &eggs::library_stub(id), "json")?;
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

    /// Adds a recipe from a web address (a `.toml` file).
    pub fn add_recipe_from_url(&self, url: &str) -> impl Future<Output = Result<Recipe>> + 'static {
        let inner = self.inner.clone();
        let url = url.trim().to_string();
        self.spawn(async move {
            if !url.starts_with("https://") {
                return Err(Error::InvalidState(
                    "Recipe addresses must start with https://".into(),
                ));
            }
            let response = inner.http.get(&url).send().await?.error_for_status()?;
            if response.content_length().is_some_and(|n| n > 256 * 1024) {
                return Err(Error::InvalidState(
                    "That file is too big to be a recipe.".into(),
                ));
            }
            let text = response.text().await?;
            let recipe = Recipe::parse(&text)
                .map_err(|e| Error::InvalidState(format!("That isn't a valid recipe: {e}")))?;
            inner.add_recipe(recipe, &text, "toml")
        })
    }
}

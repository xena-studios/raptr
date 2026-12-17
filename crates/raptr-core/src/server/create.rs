//! Recipes, the server library, versions, and creating a server.

use std::future::Future;
use std::path::Path;

use crate::catalog::recipe::Recipe;
use crate::catalog::{egg as eggs, providers};
use crate::model::BackendKind;
use crate::storage::store;
use crate::{Error, Event, GameVersion, NewServer, Result, ServerConfig, ServerState};

use super::{Core, Entry, lock};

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
    /// egg's folder. It's saved as `<data>/eggs/<id>/egg.yaml`. Its servers run in
    /// Docker, or, if it has a `native:` block (`x-raptr.native`), on this computer:
    /// that block's commands run as the user, so only import eggs you trust.
    /// Returns the recipe and what changed on the way in.
    pub fn import_egg(&self, path: &Path) -> Result<(Recipe, Vec<String>)> {
        let imported = eggs::read_any(path).map_err(Error::InvalidState)?;
        self.save_imported(imported, true)
    }

    /// [`Self::import_egg`] for an egg from somewhere the user didn't pick it from (a
    /// blueprint's repo): its `native:` block is dropped, so it only ever runs in a
    /// container.
    pub(crate) fn import_egg_contained(&self, path: &Path) -> Result<(Recipe, Vec<String>)> {
        let imported = eggs::read_any(path).map_err(Error::InvalidState)?;
        self.save_imported(imported, false)
    }

    /// What a server from an imported egg's `native:` block runs on this computer, to
    /// show the user before they make one; `None` for any other server type.
    pub fn native_egg_warning(&self, recipe: &Recipe) -> Option<String> {
        let egg = recipe.id.strip_suffix("-native")?;
        if crate::catalog::recipe::is_built_in(&recipe.id)
            || !self
                .inner
                .paths
                .eggs()
                .join(egg)
                .join(eggs::EGG_FILE)
                .is_file()
        {
            return None;
        }
        let env = if recipe.env.is_empty() {
            String::new()
        } else {
            let pairs: Vec<String> = recipe.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!(" with {}", pairs.join(", "))
        };
        Some(format!(
            "{} runs on this computer, outside a container, as you. It starts with `{}`{env}. \
             Only make it if you trust where the egg came from.",
            recipe.name, recipe.startup.command
        ))
    }

    /// Imports an egg from a web address (`https://`, a Pterodactyl or Pelican egg file).
    pub fn import_egg_from_url(
        &self,
        url: &str,
    ) -> impl Future<Output = Result<(Recipe, Vec<String>)>> + 'static {
        let core = self.clone();
        let url = url.trim().to_string();
        self.spawn(async move {
            use futures_util::StreamExt;
            const MAX_EGG_BYTES: usize = 1024 * 1024;
            let too_big = || Error::InvalidState("That file is too big to be an egg.".into());
            if !url.starts_with("https://") {
                return Err(Error::InvalidState(
                    "Egg addresses must start with https://".into(),
                ));
            }
            // Public hosts only, as for "Download from URL".
            let checked = crate::storage::files::check_download_url(&url)?;
            let response = crate::storage::files::get_public(
                checked,
                std::time::Duration::from_secs(15),
                &|| false,
            )
            .await?;
            if response
                .content_length()
                .is_some_and(|n| n > MAX_EGG_BYTES as u64)
            {
                return Err(too_big());
            }
            // The size it claims may be wrong: stop reading past the limit.
            let mut body = Vec::new();
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                body.extend_from_slice(&chunk?);
                if body.len() > MAX_EGG_BYTES {
                    return Err(too_big());
                }
            }
            let text = String::from_utf8(body)
                .map_err(|_| Error::InvalidState("That file isn't an egg.".into()))?;
            let imported = eggs::ptdl::import(&text).map_err(Error::InvalidState)?;
            core.save_imported(imported, true)
        })
    }

    /// Saves an imported egg as `<data>/eggs/<id>/` and makes its server types
    /// available: in a container as `<id>`, on this computer as `<id>-native`. Returns
    /// the first of them and what changed on the way in.
    fn save_imported(
        &self,
        mut imported: eggs::ptdl::Imported,
        allow_native: bool,
    ) -> Result<(Recipe, Vec<String>)> {
        if !allow_native {
            imported.egg.native = None;
        }
        let id = self.free_egg_id(&imported);
        let mut notes = imported.notes;
        let mut made = Vec::new();
        if !imported.egg.docker_images.is_empty() {
            let mut recipe = eggs::compile(&imported.egg, imported.install.as_deref(), None)
                .map_err(Error::InvalidState)?;
            recipe.id = id.clone();
            if let Some(parts) = &recipe.egg
                && !parts.skipped.is_empty()
            {
                notes.push(format!(
                    "These config file rules weren't imported: {}",
                    parts.skipped.join(", ")
                ));
            }
            made.push(recipe);
        }
        let native_id = crate::catalog::recipe::imported_native_id(&id);
        if let Some(native) = eggs::native::compile(&imported.egg, &native_id) {
            made.push(native.map_err(Error::InvalidState)?);
            notes.push(
                "This egg can also run on this computer, outside a container: its \
                 commands run as you, so only use it if you trust where it came from."
                    .into(),
            );
        }
        if made.is_empty() {
            return Err(Error::InvalidState(
                "The egg has no image to run in and no native: block.".into(),
            ));
        }
        eggs::write_folder(
            &self.inner.paths.eggs().join(&id),
            &imported.egg,
            imported.install.as_deref(),
            eggs::SCHEMA_URL,
        )?;
        let mut first = None;
        for recipe in made {
            let registered = self.inner.register_recipe(recipe);
            first.get_or_insert(registered);
        }
        Ok((first.expect("one was made"), notes))
    }

    /// The id for an imported egg: from its name, with "-2", "-3", … when another egg
    /// already has it. The same egg again keeps its id (an update replaces it).
    fn free_egg_id(&self, imported: &eggs::ptdl::Imported) -> String {
        let base = eggs::compile::imported_id(&imported.egg);
        let dir = self.inner.paths.eggs();
        (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|id| {
                let folder = dir.join(id);
                let taken = folder.exists()
                    || dir.join(format!("{id}.json")).exists()
                    || crate::catalog::recipe::is_built_in(id)
                    || crate::catalog::recipe::is_built_in(
                        &crate::catalog::recipe::imported_native_id(id),
                    );
                !taken
                    || eggs::read_folder(&folder).is_ok_and(|(egg, install)| {
                        egg == imported.egg && install.as_deref() == imported.install.as_deref()
                    })
            })
            .expect("some id is free")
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
        self.pick_backend(&entry.name, entry.native.is_some(), entry.container, wanted)
    }

    /// "Run in": `wanted` when the egg runs that way, else on this computer when it can
    /// (unless "Prefer containers"), else in a container.
    fn pick_backend(
        &self,
        name: &str,
        native: bool,
        container: bool,
        wanted: Option<BackendKind>,
    ) -> Result<BackendKind> {
        match wanted {
            Some(BackendKind::Native) if native => Ok(BackendKind::Native),
            Some(BackendKind::Native) => Err(Error::InvalidState(format!(
                "{name} only runs in a container here."
            ))),
            Some(BackendKind::Docker) if container => Ok(BackendKind::Docker),
            Some(BackendKind::Docker) => Err(Error::InvalidState(format!(
                "{name} only runs on this computer."
            ))),
            None if native && !(container && self.settings().prefer_containers) => {
                Ok(BackendKind::Native)
            }
            None if container => Ok(BackendKind::Docker),
            None => Ok(BackendKind::Native),
        }
    }

    /// Eggs imported into the data folder (`<data>/eggs/<id>/`), by id.
    pub fn imported_eggs(&self) -> Vec<(String, eggs::Egg)> {
        let mut out: Vec<(String, eggs::Egg)> = std::fs::read_dir(self.inner.paths.eggs())
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|e| {
                        let (egg, _) = eggs::read_folder(&e.path()).ok()?;
                        Some((e.file_name().to_string_lossy().into_owned(), egg))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// An imported egg's server types on this computer and in a container, as recipe
    /// ids, when it runs that way here.
    fn imported_runtimes(&self, id: &str) -> (Option<String>, Option<String>) {
        let native = crate::catalog::recipe::imported_native_id(id);
        (
            self.recipe(&native)
                .filter(Recipe::supports_this_os)
                .map(|r| r.id),
            self.recipe(id).filter(|r| r.egg.is_some()).map(|r| r.id),
        )
    }

    /// The server type an egg (a library id like `minecraft/paper`, or an imported
    /// egg's id) makes when it runs on `backend` (or as "Run in" picks), to fill in the
    /// "New server" form.
    pub fn egg_recipe(&self, egg: &str, backend: Option<BackendKind>) -> Result<Recipe> {
        if crate::catalog::library::entry(egg).is_some() {
            return self.library_recipe(egg, backend);
        }
        let (native, container) = self.imported_runtimes(egg);
        if native.is_none() && container.is_none() {
            return Err(Error::InvalidState(format!(
                "There's no egg called {egg}; search the library or import one."
            )));
        }
        let backend = imported_backend(backend, container.is_some());
        let chosen = match self.pick_backend(egg, native.is_some(), container.is_some(), backend)? {
            BackendKind::Native => native,
            BackendKind::Docker => container,
        };
        chosen
            .and_then(|id| self.recipe(&id))
            .ok_or_else(|| Error::InvalidState(format!("{egg} isn't installed.")))
    }

    /// Makes a server from an egg (a library id, or an imported egg's id), on this
    /// computer or in a container (`new.backend`, or as "Run in" picks). Returns the new
    /// id at once, like [`Core::create`].
    pub fn create_from_egg(&self, egg: &str, mut new: NewServer) -> Result<String> {
        if crate::catalog::library::entry(egg).is_some() {
            return self.create_from_library(egg, new);
        }
        let (native, container) = self.imported_runtimes(egg);
        let wanted = imported_backend(new.backend, container.is_some());
        let backend = self.pick_backend(egg, native.is_some(), container.is_some(), wanted)?;
        new.recipe = match backend {
            BackendKind::Native => native,
            BackendKind::Docker => container,
        }
        .ok_or_else(|| {
            Error::InvalidState(format!(
                "There's no egg called {egg}; search the library or import one."
            ))
        })?;
        new.backend = Some(backend);
        self.create(new)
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
    pub fn create_from_library(&self, id: &str, new: NewServer) -> Result<String> {
        let new = self.library_new(id, new)?;
        self.create(new)
    }

    /// `new` for library entry `id`: its server type on this computer or in a container
    /// (as [`Core::library_backend`] picks), with the container's recipe saved.
    pub(crate) fn library_new(&self, id: &str, mut new: NewServer) -> Result<NewServer> {
        let entry = crate::catalog::library::entry(id)
            .ok_or_else(|| Error::InvalidState(format!("{id} isn't in the server library.")))?;
        let backend = self.library_backend(entry, new.backend)?;
        if let (BackendKind::Native, Some(native)) = (backend, &entry.native) {
            new.recipe = native.clone();
            new.backend = Some(BackendKind::Native);
            return Ok(new);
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
        Ok(new)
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
        self.inner.check_not_moving()?;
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
        if let Some(warning) = self
            .native_egg_warning(&recipe)
            .filter(|_| !new.trust_native)
        {
            return Err(Error::InvalidState(warning));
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
            extra: Default::default(),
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
            domain: None,
            install_pending: None,
            blueprint: None,
            java: None,
            ask_before_start: false,
            protected: false,
        };
        store::save(&self.inner.paths, &config)?;
        let _ = crate::integrations::agent_guide::write_guide(&self.inner.paths, &config, &recipe);
        let id = config.id.clone();
        lock(&self.inner.servers).insert(
            id.clone(),
            Entry::new(config, ServerState::Installing, None),
        );
        self.inner.emit(Event::ServersChanged);
        Ok(id)
    }
}

/// How a server from an imported egg runs when nobody said: in its container when it
/// has one. Its `native:` block runs as the user, so it's only ever picked on purpose.
fn imported_backend(wanted: Option<BackendKind>, container: bool) -> Option<BackendKind> {
    wanted.or(container.then_some(BackendKind::Docker))
}

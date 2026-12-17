//! Making a server from a preset (see `catalog::presets`): the normal create, then its
//! `server.properties` lines, its automatic backup, and its add-ons once installed.

use crate::catalog::presets::{self, Preset};
use crate::{Error, NewServer, Result};

use super::{Core, FirstPlayers};

impl Core {
    /// The presets whose server type can run here (on this computer or in a container).
    pub fn presets(&self) -> Vec<Preset> {
        presets::all()
            .into_iter()
            .filter(|p| {
                self.recipe(&p.recipe())
                    .is_some_and(|r| r.supports_this_os())
                    || crate::catalog::library::entry(&p.egg)
                        .is_some_and(|e| e.container && e.arch_fit().can_run())
            })
            .collect()
    }

    /// Makes a server from a preset. `new` holds the form's name, version and values
    /// (missing values come from the preset); its recipe is the preset's. Returns the
    /// new id at once, like [`Core::create`]; the add-ons are added during the install.
    pub fn create_from_preset(&self, preset: &str, new: NewServer) -> Result<String> {
        self.create_from_preset_with(preset, new, FirstPlayers::default())
    }

    /// [`Core::create_from_preset`], with the players to let in (a Minecraft preset that
    /// turns the whitelist on starts with nobody on it otherwise).
    pub fn create_from_preset_with(
        &self,
        preset: &str,
        new: NewServer,
        players: FirstPlayers,
    ) -> Result<String> {
        let preset = presets::get(preset)
            .ok_or_else(|| Error::InvalidState(format!("There's no preset called {preset}.")))?;
        let mut new = self.library_new(&preset.egg, new)?;
        for (key, value) in &preset.values {
            new.values
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
        let extras = super::install::Extras {
            addons: preset.addons.clone(),
            players,
            ..Default::default()
        };
        let id = self.add_new_server(new)?;
        // Before the install starts, so nothing else writes these files meanwhile. The
        // server exists by now: a step that fails is reported, and the install goes on.
        if let Err(e) = self.apply_preset(&id, &preset) {
            self.inner
                .say(&id, format!("Couldn't apply all of the preset: {e}"));
        }
        self.spawn_install_with(&id, extras);
        self.inner.log(
            &id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Settings,
                format!("Made from the preset \"{}\"", preset.name),
            )
            .event("created")
            .subject(preset.name.as_str()),
        );
        Ok(id)
    }

    /// The preset's `server.properties` lines, automatic backup and daily restart.
    fn apply_preset(&self, id: &str, preset: &Preset) -> Result<()> {
        if !preset.properties.is_empty() {
            let folder = self.inner.paths.server(id);
            let pairs: Vec<(&str, String)> = preset
                .properties
                .iter()
                .map(|(k, v)| (k.as_str(), v.clone()))
                .collect();
            crate::minecraft::properties::set(&folder, &folder.join("server.properties"), &pairs)?;
        }
        if let Some(hours) = preset.backup_every_hours {
            let mut schedule = crate::schedules::automatic_backup(hours.min(24));
            if hours >= 24 {
                schedule.name = "Daily backup".into();
            }
            self.add_schedule(id, schedule)?;
        }
        if let Some(time) = &preset.restart_daily_at {
            self.add_schedule(id, self.daily_restart_schedule(id, time))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::storage::paths::Paths;
    use crate::{Core, NewServer, ServerState};

    #[test]
    fn a_preset_sets_its_properties_and_backup_before_installing() {
        let dir = tempfile::tempdir().unwrap();
        // Nothing is downloaded: every request goes to a closed port.
        let http = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap())
            .build()
            .unwrap();
        let core = Core::with_http(Paths::at(dir.path().to_path_buf()), http).unwrap();
        let new = NewServer {
            name: "Friends".into(),
            recipe: String::new(),
            version: "1.21.4".into(),
            values: Default::default(),
            eula_accepted: true,
            backend: None,
            modpack: None,
            loader_version: None,
            trust_native: false,
        };
        let id = core
            .create_from_preset("survival-with-friends", new)
            .unwrap();
        let properties =
            std::fs::read_to_string(core.paths().server(&id).join("server.properties")).unwrap();
        assert!(properties.contains("white-list=true"), "{properties}");
        assert!(properties.contains("difficulty=normal"), "{properties}");
        let schedules = core.server(&id).unwrap().config.schedules;
        assert_eq!(schedules.len(), 1);
        assert_eq!(schedules[0].name, "Daily backup");
        // The install can't download anything and fails; the settings stay.
        for _ in 0..500 {
            if core.server(&id).unwrap().state == ServerState::InstallFailed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(core.server(&id).unwrap().state, ServerState::InstallFailed);
        let after =
            std::fs::read_to_string(core.paths().server(&id).join("server.properties")).unwrap();
        assert_eq!(after, properties);
    }

    /// "Survival with friends" turns an enforced whitelist on: the players the New server
    /// form asked for go on it (the owner as an operator too), so someone can join.
    #[test]
    fn the_first_players_go_on_the_whitelist() {
        let dir = tempfile::tempdir().unwrap();
        let http = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap())
            .build()
            .unwrap();
        let core = Core::with_http(Paths::at(dir.path().to_path_buf()), http).unwrap();
        let new = NewServer {
            name: "Friends".into(),
            recipe: String::new(),
            version: "1.21.4".into(),
            values: Default::default(),
            eula_accepted: true,
            backend: None,
            modpack: None,
            loader_version: None,
            trust_native: false,
        };
        let id = core
            .create_from_preset("survival-with-friends", new)
            .unwrap();
        for _ in 0..500 {
            if core.server(&id).unwrap().state == ServerState::InstallFailed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Offline mode: names get the UUIDs the server would give them, with no lookup.
        let folder = core.paths().server(&id);
        crate::minecraft::properties::set(
            &folder,
            &folder.join("server.properties"),
            &[("online-mode", "false".to_string())],
        )
        .unwrap();
        let players = super::FirstPlayers {
            allow: vec!["Alex".into(), " steve ".into(), "not a name!".into()],
            operators: vec!["Steve".into()],
        };
        core.block_on(super::super::players::add_first_players(
            &core.inner,
            &id,
            &players,
        ));
        let whitelist = std::fs::read_to_string(folder.join("whitelist.json")).unwrap();
        let names: Vec<String> = crate::minecraft::players::read_list(&whitelist)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Steve", "Alex"], "each once, the owner first");
        let ops = std::fs::read_to_string(folder.join("ops.json")).unwrap();
        let ops: Vec<String> = crate::minecraft::players::read_list(&ops)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(
            ops,
            ["Steve"],
            "a name that isn't one is skipped, not fatal"
        );
    }

    /// A game's preset: its egg (here, on this computer), its values for either way of
    /// running, and its daily backup.
    #[test]
    fn a_game_preset_sets_its_values_and_schedules() {
        let dir = tempfile::tempdir().unwrap();
        let http = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap())
            .build()
            .unwrap();
        let core = Core::with_http(Paths::at(dir.path().to_path_buf()), http).unwrap();
        let new = NewServer {
            name: "Big world".into(),
            recipe: String::new(),
            version: "1449".into(),
            values: Default::default(),
            eula_accepted: false,
            backend: Some(crate::BackendKind::Native),
            modpack: None,
            loader_version: None,
            trust_native: false,
        };
        let id = core
            .create_from_preset("terraria-large-world", new)
            .unwrap();
        let config = core.server(&id).unwrap().config;
        assert_eq!(config.recipe, "standalone-terraria");
        assert_eq!(config.values["SIZE"], "3");
        assert_eq!(config.values["PLAYERS"], "16");
        assert_eq!(config.schedules.len(), 1);
        assert_eq!(config.schedules[0].name, "Daily backup");
    }
}

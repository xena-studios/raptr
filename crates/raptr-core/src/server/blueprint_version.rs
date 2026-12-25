//! What a sync changes besides files and settings: the server's port and its game
//! version. A version only ever goes up, after a backup, since a world that a newer
//! version opened can't go back.

use std::sync::Arc;

use super::update::{Fail, Installer, install_new, restore_before, stop_and_wait};
use super::{Inner, tools::changed_config};
use crate::blueprint::{EggRef, Loaded};
use crate::catalog::providers::version_key;
use crate::catalog::recipe::Recipe;
use crate::storage::backup;
use crate::{Error, Result, ServerConfig, ServerState};

/// The settings a server's port may be under.
const PORT_KEYS: [&str; 2] = ["PORT", "SERVER_PORT"];

/// Something the blueprint asks for that the server doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Step {
    /// The sync changes it to this.
    Change(String),
    /// The sync leaves it, and says why.
    Leave(String),
}

/// What to do about a server on `now` whose blueprint says `wanted`.
fn version_step(now: &str, wanted: &str) -> Option<Step> {
    let wanted = wanted.trim();
    if wanted.is_empty() || wanted == now || wanted.eq_ignore_ascii_case("latest") {
        return None;
    }
    let plain = |v: &str| {
        !v.is_empty()
            && v.split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let trimmed = |v: &str| {
        let mut key = version_key(v);
        while key.last() == Some(&0) {
            key.pop();
        }
        key
    };
    if !plain(now) || !plain(wanted) {
        return Some(Step::Leave(format!(
            "The blueprint is for version {wanted}, and this server runs {now}. Change it under Settings → Version."
        )));
    }
    match trimmed(wanted).cmp(&trimmed(now)) {
        std::cmp::Ordering::Greater => Some(Step::Change(wanted.to_string())),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Less => Some(Step::Leave(format!(
            "The blueprint is for version {wanted}, older than this server's {now}. It stays on {now}: an older version can't open a newer one's worlds. To go back, restore a backup from before."
        ))),
    }
}

/// In a container, the egg's own setting for the game version (`MINECRAFT_VERSION`).
pub(super) fn version_setting(recipe: &Recipe) -> Option<&str> {
    if recipe.provider.has_versions() {
        return None;
    }
    recipe.egg.as_ref()?.version_variable.as_deref()
}

/// Whether a server is of the type its blueprint names, on this computer or in a
/// container.
fn same_type(recipe: &Recipe, loaded: &Loaded, server: &str) -> bool {
    match loaded.blueprint.servers.get(server).map(|s| &s.egg) {
        Some(EggRef::Library(egg)) => {
            let native = crate::catalog::library::entry(egg).and_then(|e| e.native.as_ref());
            native == Some(&recipe.id)
                || recipe.egg.as_ref().and_then(|e| e.library.as_ref()) == Some(egg)
        }
        Some(EggRef::Repo { .. }) => loaded.recipe(server).is_ok_and(|theirs| {
            theirs.provider == recipe.provider
                && version_setting(&theirs) == version_setting(recipe)
        }),
        None => false,
    }
}

impl Inner {
    /// The game version a sync moves the server to, if the blueprint names another.
    pub(super) fn version_step(&self, id: &str, loaded: &Loaded, server: &str) -> Option<Step> {
        let config = self.config(id).ok()?;
        let s = loaded.blueprint.servers.get(server)?;
        let wanted = s.version.as_deref()?;
        let recipe = self.recipe(&config.recipe)?;
        // Not one made from a modpack (its version is the pack's), nor one of another
        // type than the blueprint's: their versions mean other things.
        if config.modpack.is_some()
            || config.loader_version.is_some()
            || config.installed.is_none()
            || !same_type(&recipe, loaded, server)
        {
            return None;
        }
        if recipe.provider.has_versions() {
            return version_step(&config.version, wanted);
        }
        let key = version_setting(&recipe).filter(|key| !s.variables.contains_key(*key))?;
        let now = config
            .values
            .get(key)
            .or_else(|| Some(&recipe.variables.iter().find(|v| v.key == key)?.default))?;
        version_step(now, wanted)
    }

    /// The game version it's on.
    pub(super) fn version_now(&self, id: &str) -> Result<String> {
        let config = self.config(id)?;
        let recipe = self.recipe(&config.recipe);
        let own = recipe.as_ref().and_then(version_setting);
        Ok(own
            .and_then(|key| config.values.get(key).cloned())
            .unwrap_or(config.version))
    }

    /// The port a sync gives the server, and the setting it's in, if the blueprint names
    /// another. One something else uses is left alone.
    pub(super) fn port_step(
        &self,
        id: &str,
        loaded: &Loaded,
        server: &str,
    ) -> Option<(&'static str, Step)> {
        let config = self.config(id).ok()?;
        let s = loaded.blueprint.servers.get(server)?;
        let port = s.port?;
        let key = PORT_KEYS
            .into_iter()
            .find(|k| config.values.contains_key(*k))
            .unwrap_or(PORT_KEYS[0]);
        let now = config.values.get(key).cloned().unwrap_or_default();
        if now == port.to_string() || PORT_KEYS.iter().any(|k| s.variables.contains_key(*k)) {
            return None;
        }
        let user = self
            .server_ids()
            .into_iter()
            .filter(|other| other != id)
            .filter_map(|other| self.config(&other).ok())
            .find(|c| {
                PORT_KEYS
                    .iter()
                    .any(|k| c.values.get(*k) == Some(&port.to_string()))
            })
            .map(|c| c.name);
        let user = user.or_else(|| {
            std::net::TcpListener::bind(("0.0.0.0", port))
                .is_err()
                .then(|| "another program".to_string())
        });
        Some((
            key,
            match user {
                Some(who) => Step::Leave(format!(
                    "The blueprint's port, {port}, is used by {who}, so this server stays on {now}."
                )),
                None => Step::Change(port.to_string()),
            },
        ))
    }
}

/// Moves a stopped server to version `to`: a backup, then the install. Returns the
/// backup's name, for [`undo`]. When it fails, everything is back as it was.
pub(super) async fn change(
    inner: &Arc<Inner>,
    id: &str,
    to: &str,
    installer: Installer,
) -> Result<String> {
    let before = inner.config(id)?;
    let recipe = inner
        .recipe(&before.recipe)
        .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
    let mut after = changed_config(&before, &recipe, &recipe, to)?;
    let from = match version_setting(&recipe) {
        Some(key) => after.values.insert(key.to_string(), to.to_string()),
        None => None,
    }
    .unwrap_or_else(|| before.version.clone());
    inner.say(
        id,
        format!(
            "The blueprint moves it from {} to {to}. Backing up first…",
            from
        ),
    );
    let saved =
        backup::run_backup_labeled(inner, id, true, Some(format!("Before update to {to}"))).await;
    inner.emit(crate::Event::BackupsChanged { id: id.into() });
    let saved = saved?;
    inner.modify_config(id, |c| {
        *c = after;
        Ok(())
    })?;
    let done = match install_new(inner, id, to, installer).await {
        Ok(()) => inner.modify_config(id, |c| {
            c.install_pending = None;
            Ok(())
        }),
        Err(Fail::Cancelled) => Err(Error::InvalidState("It was cancelled.".into())),
        Err(Fail::Broken(why)) => Err(Error::InvalidState(why)),
    };
    if let Err(e) = done {
        inner.say(
            id,
            format!("Version {to} didn't install ({e}). Putting {} back…", from),
        );
        undo(inner, id, &before, &saved.name).await?;
        return Err(Error::InvalidState(format!(
            "Version {to} didn't install, so nothing changed: {e}"
        )));
    }
    Ok(saved.name)
}

/// Puts the version, and all its files, back from the backup [`change`] made.
pub(super) async fn undo(
    inner: &Arc<Inner>,
    id: &str,
    before: &ServerConfig,
    backup_name: &str,
) -> Result<()> {
    stop_and_wait(inner, id).await?;
    restore_before(inner, id, backup_name).await?;
    inner.modify_config(id, |c| {
        c.version = before.version.clone();
        c.installed = before.installed.clone();
        c.values = before.values.clone();
        c.install_pending = None;
        Ok(())
    })?;
    if inner.state(id)? != ServerState::Offline {
        inner.set_state(id, ServerState::Offline, None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_only_go_up() {
        let change = |v: &str| Some(Step::Change(v.into()));
        assert_eq!(version_step("26.3", "26.4"), change("26.4"));
        assert_eq!(version_step("1.21.9", "1.21.11"), change("1.21.11"));
        assert_eq!(version_step("1.21.11", "26.1"), change("26.1"));
        for same in ["26.3", "", "latest", "26.3.0"] {
            assert_eq!(version_step("26.3", same), None, "{same}");
        }
        for left in ["26.2", "1.21", "26.4-rc1", "24w14a"] {
            assert!(
                matches!(version_step("26.3", left), Some(Step::Leave(_))),
                "{left}"
            );
        }
    }
}

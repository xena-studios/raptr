//! "Import an existing server": a server folder (or a `.zip`/`.tar.gz` of one, such as
//! a Pterodactyl backup) is looked at ([`crate::catalog::detect`]), shown on the
//! New Server form to confirm, then copied (never moved) into a new server and
//! installed like any other, keeping its worlds, plugins, mods and configs.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};

use crate::catalog::detect::{self, Detected, Kind};
use crate::catalog::recipe::ProviderKind;
use crate::model::BackendKind;
use crate::{Error, NewServer, Result};

use super::Core;

/// What an import will make, for the form to show and change.
#[derive(Debug, Clone)]
pub struct ImportPlan {
    pub detected: Detected,
    /// A server exported from Raptr (it has a `raptr.toml`): imported as it is, with
    /// [`Core::import_server`].
    pub raptr_export: bool,
    /// The folder or archive picked.
    pub picked: PathBuf,
    /// Where an archive was unpacked; removed once copied (or by [`Core::discard_import`]).
    pub staging: Option<PathBuf>,
    /// The form's starting point: name, recipe, version and values from the files.
    pub new: NewServer,
}

impl ImportPlan {
    /// "Paper 1.21.4", "Custom Java server (forge-1.12.2.jar)".
    pub fn summary(&self) -> String {
        let d = &self.detected;
        if let Some((_, name)) = &d.egg {
            return name.clone();
        }
        match (d.kind, &d.version, &d.jar) {
            (Kind::CustomJava, _, Some(jar)) => format!("{} ({jar})", d.kind.label()),
            (_, Some(v), _) => format!("{} {v}", d.kind.label()),
            _ => d.kind.label().to_string(),
        }
    }
}

/// Archives an import takes.
fn is_archive(path: &Path) -> bool {
    let name = path.to_string_lossy().to_lowercase();
    name.ends_with(".zip") || name.ends_with(".tar.gz") || name.ends_with(".tgz")
}

/// The server's name from the folder or archive it came from.
fn name_from(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name
        .trim_end_matches(".zip")
        .trim_end_matches(".tgz")
        .trim_end_matches(".tar.gz")
        .trim();
    if name.is_empty() {
        "Imported server".into()
    } else {
        name.to_string()
    }
}

/// The form's values from what the files say.
fn values_from(d: &Detected) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    if let Some(port) = d.port {
        values.insert("PORT".into(), port.to_string());
    }
    if let Some(mb) = d.memory_mb {
        values.insert("MEMORY".into(), mb.clamp(512, 65536).to_string());
    }
    if let Some(motd) = &d.motd {
        values.insert("MOTD".into(), motd.clone());
    }
    if let Some(jar) = d.jar.as_ref().filter(|_| d.kind == Kind::CustomJava) {
        values.insert("JAR".into(), jar.clone());
    }
    values
}

/// Plans an import from a folder already unpacked (or picked).
pub(crate) fn plan(picked: &Path, folder: &Path, staging: Option<PathBuf>) -> Result<ImportPlan> {
    let root = detect::server_root(folder);
    let raptr_export = root.join("raptr.toml").is_file();
    let detected = match detect::detect(folder) {
        Some(d) => d,
        None if raptr_export => Detected {
            kind: Kind::CustomJava,
            root: root.clone(),
            version: None,
            loader_version: None,
            jar: None,
            port: None,
            memory_mb: None,
            motd: None,
            eula: false,
            notes: Vec::new(),
            egg: None,
        },
        None => {
            return Err(Error::InvalidState(
                "Raptr couldn't find a server there: no server .jar or Bedrock server in it."
                    .into(),
            ));
        }
    };
    let new = NewServer {
        name: name_from(picked),
        // Another game: its library egg, resolved to a server type when it's made.
        recipe: match &detected.egg {
            Some((egg, _)) => egg.clone(),
            None => detected.kind.recipe().to_string(),
        },
        version: detected.version.clone().unwrap_or_default(),
        values: values_from(&detected),
        eula_accepted: detected.eula,
        backend: detected.egg.is_none().then_some(BackendKind::Native),
        modpack: None,
        loader_version: detected.loader_version.clone(),
        trust_native: false,
    };
    Ok(ImportPlan {
        detected,
        raptr_export,
        picked: picked.to_path_buf(),
        staging,
        new,
    })
}

/// Copies a server folder's files into `dest`, leaving the source untouched. Links
/// are skipped (they could point anywhere), and so are files Raptr keeps itself.
/// Returns how many files were copied.
pub(crate) fn copy_server(source: &Path, dest: &Path) -> Result<usize> {
    let mut count = 0;
    for entry in walkdir::WalkDir::new(source)
        .min_depth(1)
        .follow_links(false)
    {
        let entry = entry.map_err(|e| Error::Other(format!("couldn't read the server: {e}")))?;
        let rel = entry.path().strip_prefix(source).expect("under source");
        let name = entry.file_name().to_string_lossy();
        // As in backups: Raptr's own files at the top, Minecraft's world lock anywhere.
        let top_level = rel.components().count() == 1;
        if (top_level && crate::storage::backup::SKIP.contains(&name.as_ref()))
            || name == "session.lock"
        {
            continue;
        }
        let to = dest.join(rel);
        let kind = entry.file_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&to).map_err(Error::io("create folder", &to))?;
        } else if kind.is_file() {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
            }
            std::fs::copy(entry.path(), &to).map_err(Error::io("copy", &to))?;
            count += 1;
        }
    }
    // Start scripts and the Bedrock server must stay runnable.
    for exe in ["bedrock_server", "run.sh", "start.sh"] {
        if dest.join(exe).is_file() {
            crate::runtime::archive::make_executable(&dest.join(exe));
        }
    }
    Ok(count)
}

impl Core {
    /// Looks at a server folder, or a `.zip`/`.tar.gz` of one (unpacked into Raptr's
    /// temporary folder), and says what it would make. Nothing is copied yet.
    pub fn inspect_import(
        &self,
        path: &Path,
    ) -> impl Future<Output = Result<ImportPlan>> + 'static {
        let path = path.to_path_buf();
        let temp = self.inner.paths.temp();
        let recipes = self.recipes();
        self.spawn(async move {
            tokio::task::spawn_blocking(move || {
                let plan = if path.is_dir() {
                    plan(&path, &path, None)?
                } else if path.is_file() && is_archive(&path) {
                    let stamp = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or_default();
                    let staging = temp.join(format!("import-{}-{stamp}", std::process::id()));
                    crate::runtime::java::extract(&path, &staging)?;
                    plan(&path, &staging, Some(staging.clone())).inspect_err(|_| {
                        let _ = std::fs::remove_dir_all(&staging);
                    })?
                } else {
                    return Err(Error::InvalidState(
                        "Pick a server folder, or a .zip or .tar.gz of one.".into(),
                    ));
                };
                let known = match &plan.detected.egg {
                    Some((egg, _)) => crate::catalog::library::entry(egg).is_some(),
                    None => recipes.iter().any(|r| r.id == plan.new.recipe),
                };
                if !plan.raptr_export && !known {
                    if let Some(staging) = &plan.staging {
                        let _ = std::fs::remove_dir_all(staging);
                    }
                    return Err(Error::InvalidState(format!(
                        "This is a {} server, which can't run on this computer.",
                        plan.detected.kind.label()
                    )));
                }
                Ok(plan)
            })
            .await
            .map_err(|e| Error::Other(e.to_string()))?
        })
    }

    /// Makes the server: `new` is the plan's (as the form left it). Its files are
    /// copied in, then it installs as usual. Returns the new id at once.
    pub fn create_imported(&self, plan: &ImportPlan, new: NewServer) -> Result<String> {
        if plan.raptr_export {
            return Err(Error::InvalidState(
                "That's a server exported from Raptr; import it as it is.".into(),
            ));
        }
        // A custom jar downloads nothing: give it the Java its Minecraft version needs.
        let java_major = self
            .recipe(&new.recipe)
            .filter(|r| r.provider == ProviderKind::None)
            .and(plan.detected.version.as_deref())
            .map(detect::java_for);
        let extras = super::install::Extras {
            copy_from: Some(plan.detected.root.clone()),
            remove_after: plan.staging.clone(),
            java_major,
            addons: Vec::new(),
        };
        // Another game: on this computer when its egg can, else in a container.
        let new = match &plan.detected.egg {
            Some((egg, _)) => self.library_new(egg, new)?,
            None => new,
        };
        let id = self.create_with(new, extras)?;
        self.inner.log(
            &id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Install,
                format!("Imported from {}", plan.picked.display()),
            )
            .event("imported"),
        );
        Ok(id)
    }

    /// Forgets a plan that won't be used, removing its unpacked archive.
    pub fn discard_import(&self, plan: &ImportPlan) {
        if let Some(staging) = &plan.staging {
            let _ = std::fs::remove_dir_all(staging);
        }
    }

    /// Imports in one go (the CLI and the control API): a Raptr export as it is,
    /// anything else as detected, with `version`, `name` and `eula` when given.
    pub fn import_path(
        &self,
        path: &Path,
        name: Option<String>,
        version: Option<String>,
        accept_eula: bool,
    ) -> impl Future<Output = Result<(String, ImportPlan)>> + 'static {
        let core = self.clone();
        let path = path.to_path_buf();
        self.spawn(async move {
            let plan = core.inspect_import(&path).await?;
            if plan.raptr_export {
                core.discard_import(&plan);
                let id = core.import_server(&path).await?;
                return Ok((id, plan));
            }
            let mut new = plan.new.clone();
            if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
                new.name = name;
            }
            if let Some(version) = version {
                new.version = version;
            }
            new.eula_accepted |= accept_eula;
            // Another game that runs here from a version list (Terraria): its newest.
            if let Some((egg, _)) = &plan.detected.egg
                && new.version.is_empty()
            {
                let resolved = match core.library_new(egg, new.clone()) {
                    Ok(resolved) => resolved,
                    Err(e) => {
                        core.discard_import(&plan);
                        return Err(e);
                    }
                };
                if core
                    .recipe(&resolved.recipe)
                    .is_some_and(|r| r.provider.has_versions())
                {
                    new.version = core
                        .versions(&resolved.recipe)
                        .await
                        .ok()
                        .and_then(|v| v.into_iter().find(|v| v.stable).map(|v| v.id))
                        .unwrap_or_default();
                }
            }
            let has_versions = core
                .recipe(&new.recipe)
                .is_some_and(|r| r.provider.has_versions());
            if has_versions && new.version.is_empty() {
                core.discard_import(&plan);
                return Err(Error::InvalidState(format!(
                    "This looks like a {} server, but Raptr couldn't tell its version. \
                     Say which version it runs.",
                    plan.detected.kind.label()
                )));
            }
            match core.create_imported(&plan, new) {
                Ok(id) => Ok((id, plan)),
                Err(e) => {
                    core.discard_import(&plan);
                    Err(e)
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_games_folder_plans_its_egg() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Vikings");
        std::fs::create_dir_all(folder.join("steamapps")).unwrap();
        std::fs::write(folder.join("steamapps/appmanifest_896660.acf"), "x").unwrap();
        let plan = plan(&folder, &folder, None).unwrap();
        assert_eq!(plan.new.recipe, "steam/valheim");
        assert_eq!(
            plan.new.backend, None,
            "on this computer or in a container, as it can"
        );
        assert_eq!(plan.summary(), "Valheim");
        assert!(!plan.new.eula_accepted);
    }

    #[test]
    fn plan_fills_the_form_from_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Lobby");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("paper-1.21.4-10.jar"), "x").unwrap();
        std::fs::write(
            folder.join("server.properties"),
            "server-port=25570\nmotd=Hi\n",
        )
        .unwrap();
        std::fs::write(
            folder.join("start.sh"),
            "java -Xmx3G -jar paper-1.21.4-10.jar\n",
        )
        .unwrap();
        let plan = plan(&folder, &folder, None).unwrap();
        assert!(!plan.raptr_export);
        assert_eq!(plan.new.name, "Lobby");
        assert_eq!(plan.new.recipe, "minecraft-paper");
        assert_eq!(plan.new.version, "1.21.4");
        assert_eq!(plan.new.values["PORT"], "25570");
        assert_eq!(plan.new.values["MEMORY"], "3072");
        assert_eq!(plan.new.values["MOTD"], "Hi");
        assert!(!plan.new.eula_accepted);
        assert_eq!(plan.summary(), "Paper 1.21.4");
    }

    #[test]
    fn plan_refuses_a_folder_without_a_server() {
        let dir = tempfile::tempdir().unwrap();
        assert!(plan(dir.path(), dir.path(), None).is_err());
    }

    #[test]
    fn copy_keeps_the_source_and_skips_raptrs_files_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let (source, dest) = (dir.path().join("src"), dir.path().join("dest"));
        std::fs::create_dir_all(source.join("world/region")).unwrap();
        std::fs::write(source.join("world/region/r.0.0.mca"), "chunk").unwrap();
        std::fs::write(source.join("raptr.toml"), "name = \"old\"").unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("raptr.toml"), "name = \"new\"").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc", source.join("link")).unwrap();
        assert_eq!(copy_server(&source, &dest).unwrap(), 1);
        assert_eq!(
            std::fs::read_to_string(dest.join("world/region/r.0.0.mca")).unwrap(),
            "chunk"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("raptr.toml")).unwrap(),
            "name = \"new\""
        );
        assert!(!dest.join("link").exists());
        assert!(source.join("world/region/r.0.0.mca").exists());
    }

    #[test]
    fn copy_skips_world_locks_anywhere_and_raptrs_files_only_at_the_top() {
        let dir = tempfile::tempdir().unwrap();
        let (source, dest) = (dir.path().join("src"), dir.path().join("dest"));
        std::fs::create_dir_all(source.join("world_nether")).unwrap();
        std::fs::create_dir_all(source.join("plugins/x")).unwrap();
        for file in [
            "world_nether/session.lock",
            "raptr.pid",
            "plugins/x/raptr.toml",
            "level.dat",
        ] {
            std::fs::write(source.join(file), "x").unwrap();
        }
        std::fs::create_dir_all(&dest).unwrap();
        assert_eq!(copy_server(&source, &dest).unwrap(), 2);
        assert!(dest.join("plugins/x/raptr.toml").exists());
        assert!(dest.join("level.dat").exists());
        assert!(!dest.join("world_nether/session.lock").exists());
        assert!(!dest.join("raptr.pid").exists());
    }
}

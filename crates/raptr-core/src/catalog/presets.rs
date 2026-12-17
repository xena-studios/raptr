//! Presets: one-click starting points on the New Server page ("Survival with friends",
//! "Valheim with friends", "Terraria large world"). Each is plain data in `presets/`:
//! an egg, values for its settings, `server.properties` lines, Modrinth add-ons, an
//! automatic backup and a daily restart. [`crate::Core::create_from_preset`] makes
//! the server with the normal create, then applies the rest.

use std::collections::BTreeMap;
use std::future::Future;

use serde::Deserialize;

use crate::Result;
use crate::catalog::recipe::AddonKind;

const BUILT_IN: &[&str] = &[
    include_str!("../../../../presets/survival-with-friends.yaml"),
    include_str!("../../../../presets/modded-fabric.yaml"),
    include_str!("../../../../presets/creative-build.yaml"),
    include_str!("../../../../presets/valheim-with-friends.yaml"),
    include_str!("../../../../presets/terraria-large-world.yaml"),
    include_str!("../../../../presets/palworld-with-friends.yaml"),
];

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The egg the server is made from (`minecraft/paper`, `steam/valheim`): on this
    /// computer when it runs here, in a container otherwise.
    pub egg: String,
    /// Mods make it hungrier: the memory guide suggests more.
    #[serde(default)]
    pub modded: bool,
    /// Values for the recipe's settings (the form starts with them).
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// Lines set in `server.properties` before the first start.
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    /// Modrinth projects added once it's installed; ones with no version for the
    /// server's game version are skipped.
    #[serde(default)]
    pub addons: Vec<PresetAddon>,
    /// An "Automatic backup" schedule every N hours.
    #[serde(default)]
    pub backup_every_hours: Option<u32>,
    /// A "Daily restart" schedule at this time ("05:00"), warning players first where
    /// the game can.
    #[serde(default)]
    pub restart_daily_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PresetAddon {
    pub kind: AddonKind,
    /// The Modrinth project's id or slug.
    pub project: String,
    pub name: String,
}

impl Preset {
    /// It turns a Minecraft whitelist (Bedrock's allowlist) on, so nobody can join until
    /// they're on it: the New server form asks who should.
    pub fn turns_whitelist_on(&self) -> bool {
        ["white-list", "allow-list"]
            .iter()
            .any(|key| self.properties.get(*key).is_some_and(|v| v == "true"))
    }

    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let preset: Preset = serde_norway::from_str(text).map_err(|e| e.to_string())?;
        if preset.id.is_empty() || preset.egg.is_empty() {
            return Err("a preset needs an id and an egg".into());
        }
        if let Some(bad) = preset.addons.iter().find(|a| {
            a.project.is_empty()
                || !a
                    .project
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        }) {
            return Err(format!("{:?} isn't a Modrinth project", bad.project));
        }
        Ok(preset)
    }

    /// The server type it makes: its egg on this computer (`minecraft-paper`).
    pub fn recipe(&self) -> String {
        crate::catalog::egg::native::native_id(&self.egg)
    }

    /// Whether every word of `query` is in its name or description.
    pub fn matches(&self, query: &str) -> bool {
        let text = format!("{} {}", self.name, self.description).to_lowercase();
        query
            .split_whitespace()
            .all(|w| text.contains(&w.to_lowercase()))
    }

    /// The form's starting values: the recipe's suggestions, then the preset's own.
    pub fn values_over(&self, base: BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut values = base;
        values.extend(self.values.clone());
        values
    }
}

/// The built-in presets, in the order the New Server page shows them.
pub fn all() -> Vec<Preset> {
    BUILT_IN
        .iter()
        .map(|text| Preset::parse(text).expect("built-in presets are valid"))
        .collect()
}

pub fn get(id: &str) -> Option<Preset> {
    all().into_iter().find(|p| p.id == id)
}

/// Installs each add-on with `install`, carrying on past ones that fail. Returns what
/// was added and what was skipped (with why), as lines for the console.
pub async fn install_each<F, Fut>(addons: &[PresetAddon], mut install: F) -> Vec<String>
where
    F: FnMut(&PresetAddon) -> Fut,
    Fut: Future<Output = Result<Vec<String>>>,
{
    let mut lines = Vec::new();
    for addon in addons {
        lines.push(match install(addon).await {
            Ok(_) => format!("Added {}.", addon.name),
            Err(e) => format!("Skipped {}: {e}", addon.name),
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;

    #[test]
    fn built_in_presets_parse_and_use_built_in_recipes() {
        let presets = all();
        assert_eq!(presets.len(), 6);
        for preset in &presets {
            assert!(
                crate::catalog::library::entry(&preset.egg).is_some(),
                "{}",
                preset.id
            );
        }
        let valheim = get("valheim-with-friends").unwrap();
        assert_eq!(valheim.restart_daily_at.as_deref(), Some("05:00"));
        assert_eq!(valheim.values["PUBLIC_SERVER"], "0");
        let survival = get("survival-with-friends").unwrap();
        assert_eq!(survival.recipe(), "minecraft-paper");
        assert_eq!(survival.properties["white-list"], "true");
        assert!(survival.turns_whitelist_on());
        assert_eq!(survival.properties["difficulty"], "normal");
        assert_eq!(survival.backup_every_hours, Some(24));

        let modded = get("modded-fabric").unwrap();
        assert!(modded.modded);
        let mods: Vec<&str> = modded.addons.iter().map(|a| a.project.as_str()).collect();
        assert_eq!(
            mods,
            [
                "fabric-api",
                "lithium",
                "ferrite-core",
                "krypton",
                "c2me-fabric"
            ]
        );
        assert!(modded.addons.iter().all(|a| a.kind == AddonKind::Mod));

        let creative = get("creative-build").unwrap();
        assert_eq!(creative.properties["gamemode"], "creative");
        assert!(!creative.turns_whitelist_on());
        assert_eq!(creative.properties["difficulty"], "peaceful");
        assert_eq!(creative.addons[0].kind, AddonKind::Plugin);
    }

    #[test]
    fn rejects_odd_project_names() {
        let text = "id: x\nname: X\negg: minecraft/paper\naddons:\n- { kind: plugin, project: ../etc, name: Bad }\n";
        assert!(Preset::parse(text).is_err());
    }

    #[test]
    fn preset_values_win_over_suggestions() {
        let preset = get("survival-with-friends").unwrap();
        let base = BTreeMap::from([
            ("MOTD".to_string(), "A Minecraft server".to_string()),
            ("PORT".to_string(), "25566".to_string()),
        ]);
        let values = preset.values_over(base);
        assert_eq!(values["MOTD"], "Survival with friends");
        assert_eq!(values["PORT"], "25566");
        assert!(preset.matches("friends survival"));
        assert!(!preset.matches("fabric"));
    }

    #[test]
    fn unavailable_addons_are_skipped_not_fatal() {
        let preset = get("modded-fabric").unwrap();
        // Stands in for Modrinth: C2ME has no build for this version.
        let lines = block_on(install_each(&preset.addons, |addon| {
            let project = addon.project.clone();
            async move {
                if project == "c2me-fabric" {
                    Err(Error::InvalidState(
                        "It has no version for this server (Minecraft 1.99).".into(),
                    ))
                } else {
                    Ok(vec![format!("{project}.jar")])
                }
            }
        }));
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], "Added Fabric API.");
        assert!(lines[4].starts_with("Skipped C2ME: It has no version"));
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }
}

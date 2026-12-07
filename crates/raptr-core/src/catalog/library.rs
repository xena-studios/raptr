//! The server library: the eggs in `eggs/` (packed into the app by `build.rs`), with
//! the built-in recipes that cover the same games shown instead of their eggs.
//!
//! Eggs run in Docker. A built-in recipe runs as a normal program, so where one covers
//! a game on this OS (Paper, Fabric, Terraria, …) it replaces the egg and goes first.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::Recipe;
use crate::catalog::eggs::{LibraryHints, RaptrSettings};

static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/library.bin.zst"));

/// Built-in recipes and the library entries they stand in for.
const BUILT_IN_FOR: &[(&str, &str)] = &[
    ("minecraft-paper", "minecraft/paper"),
    ("minecraft-purpur", "minecraft/purpur"),
    ("minecraft-fabric", "minecraft/fabric"),
    ("minecraft-vanilla", "minecraft/vanilla"),
    ("minecraft-forge", "minecraft/forge"),
    ("minecraft-neoforge", "minecraft/neoforge"),
    ("minecraft-folia", "minecraft/folia"),
    ("minecraft-velocity", "minecraft/velocity"),
    ("minecraft-bedrock", "minecraft/bedrock"),
    ("terraria", "standalone/terraria"),
    ("valheim", "steam/valheim"),
    ("palworld", "steam/palworld"),
    ("satisfactory", "steam/satisfactory"),
    ("project-zomboid", "steam/project-zomboid"),
    ("rust", "steam/rust"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Minecraft,
    /// Steam and other game servers.
    Games,
    Voice,
    /// Web apps, bots and tools.
    Apps,
    /// Language runtimes (Node.js, Python, …) and anything else.
    Other,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Minecraft,
        Category::Games,
        Category::Voice,
        Category::Apps,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Minecraft => "Minecraft",
            Category::Games => "Games",
            Category::Voice => "Voice",
            Category::Apps => "Apps",
            Category::Other => "Other",
        }
    }

    fn of_folder(folder: &str) -> Category {
        match folder {
            "minecraft" => Category::Minecraft,
            "steam" | "standalone" => Category::Games,
            "voice" => Category::Voice,
            "software" => Category::Apps,
            _ => Category::Other,
        }
    }
}

/// One thing the library can make.
#[derive(Debug, Clone)]
pub struct Entry {
    /// `minecraft/paper`, or `builtin/<recipe>` for a built-in with no egg.
    pub id: String,
    /// `Paper`, `Valheim` (Minecraft eggs lose their `Minecraft: ` prefix).
    pub name: String,
    /// One sentence.
    pub description: String,
    pub category: Category,
    /// A 96 px PNG.
    pub icon: Option<&'static [u8]>,
    /// CPU types it runs on (`amd64`, `arm64`); empty means any.
    pub arch: Vec<String>,
    /// Its install script runs SteamCMD (see [`uses_steamcmd`]).
    pub steamcmd: bool,
    /// The built-in recipe that makes it, instead of the egg.
    pub builtin: Option<String>,
    /// Built-in recipes: shown first.
    pub featured: bool,
    /// Sort order: built-ins, then Minecraft, then everything else by name.
    pub order: u32,
    /// Lowercase name, description and category, for searching.
    pub search: String,
}

impl Entry {
    /// Eggs run in Docker; built-in recipes don't need it.
    pub fn needs_docker(&self) -> bool {
        self.builtin.is_none()
    }

    pub fn arch_fit(&self) -> ArchFit {
        fit(&self.arch, self.steamcmd)
    }

    /// Whether every word of `query` is in its name, description or category.
    pub fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.search.contains(&word.to_lowercase()))
    }
}

/// Whether a server runs on this computer's processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchFit {
    Native,
    /// An Intel/AMD-only server on an ARM computer whose Docker emulates Intel.
    Emulated,
    Unsupported,
    /// A Steam game on Apple Silicon: SteamCMD is a 32-bit Intel program, and Docker's
    /// emulation on ARM Macs can't run it (it crashes), so the install would fail.
    SteamOnAppleSilicon,
}

impl ArchFit {
    /// A short sentence for the user, when there's something to say.
    pub fn note(self) -> Option<&'static str> {
        match self {
            ArchFit::Native => None,
            ArchFit::Emulated => Some("Runs under emulation (slower)."),
            ArchFit::Unsupported => Some("Needs an Intel/AMD computer."),
            ArchFit::SteamOnAppleSilicon => Some(
                "Steam games need an Intel/AMD computer or a Linux server; try `raptr serve` on a Linux machine.",
            ),
        }
    }

    /// A tag for its card in the library, when there's one.
    pub fn badge(self) -> Option<&'static str> {
        match self {
            ArchFit::SteamOnAppleSilicon => Some("Not on Apple Silicon"),
            _ => None,
        }
    }

    /// Whether a server can be made and run here at all.
    pub fn can_run(self) -> bool {
        matches!(self, ArchFit::Native | ArchFit::Emulated)
    }
}

/// Whether an egg's install runs SteamCMD: its installer image is a SteamCMD one, or
/// its script calls `steamcmd`.
pub fn uses_steamcmd(container: &str, script: &str) -> bool {
    container.to_ascii_lowercase().contains("steamcmd")
        || script.to_ascii_lowercase().contains("steamcmd")
}

/// Whether SteamCMD can't run here: an ARM Mac, where Docker emulates Intel with
/// Rosetta or QEMU and neither runs 32-bit programs (docs/LIBRARY-QA.md).
fn steamcmd_blocked_on(os: &str, host: &str) -> bool {
    os == "macos" && host == "arm64"
}

/// [`arch_fit`], for a server whose install may run SteamCMD.
pub fn fit(arch: &[String], steamcmd: bool) -> ArchFit {
    fit_on(
        std::env::consts::OS,
        host_arch(),
        arch,
        steamcmd,
        emulates_intel(),
    )
}

fn fit_on(os: &str, host: &str, arch: &[String], steamcmd: bool, emulates: bool) -> ArchFit {
    if steamcmd && steamcmd_blocked_on(os, host) {
        ArchFit::SteamOnAppleSilicon
    } else {
        arch_fit_on(host, arch, emulates)
    }
}

/// This computer's CPU type, as eggs name them.
pub fn host_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// Whether the Docker engine runs Intel images on this ARM computer: 0 not asked yet,
/// 1 yes, 2 no. Set by the Docker backend whenever it asks the engine.
static EMULATES_INTEL: AtomicU8 = AtomicU8::new(0);

/// Records what the Docker engine said about emulating Intel images.
pub(crate) fn set_intel_emulation(emulates: bool) {
    EMULATES_INTEL.store(if emulates { 1 } else { 2 }, Ordering::Relaxed);
}

/// Whether Intel-only servers may run under emulation here. Until Docker has been
/// asked ([`crate::runtime::docker::docker_status`]), assume the usual: Docker Desktop and
/// OrbStack on macOS and Windows can.
fn emulates_intel() -> bool {
    match EMULATES_INTEL.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => cfg!(any(target_os = "macos", target_os = "windows")),
    }
}

pub fn arch_fit(arch: &[String]) -> ArchFit {
    arch_fit_on(host_arch(), arch, emulates_intel())
}

fn arch_fit_on(host: &str, arch: &[String], emulates: bool) -> ArchFit {
    if arch.is_empty() || arch.iter().any(|a| a == host) {
        ArchFit::Native
    } else if emulates && host == "arm64" && arch.iter().any(|a| a == "amd64") {
        // The Docker backend runs these as linux/amd64 (Rosetta or QEMU).
        ArchFit::Emulated
    } else {
        ArchFit::Unsupported
    }
}

/// The packed files: (`<category>/<name>/<file>`, bytes), sorted by path.
fn files() -> &'static [(String, Vec<u8>)] {
    static FILES: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    FILES.get_or_init(|| {
        let data = zstd::decode_all(PACKED).expect("the built-in library unpacks");
        let mut out = Vec::new();
        let mut rest = &data[..];
        let take = |rest: &mut &[u8]| -> Vec<u8> {
            let len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            let bytes = rest[4..4 + len].to_vec();
            *rest = &rest[4 + len..];
            bytes
        };
        while !rest.is_empty() {
            let path = String::from_utf8(take(&mut rest)).expect("library paths are UTF-8");
            let bytes = take(&mut rest);
            out.push((path, bytes));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    })
}

fn file(id: &str, name: &str) -> Option<&'static [u8]> {
    let path = format!("{id}/{name}");
    let files = files();
    files
        .binary_search_by(|(p, _)| p.as_str().cmp(&path))
        .ok()
        .map(|i| files[i].1.as_slice())
}

/// The egg's JSON.
pub fn egg_json(id: &str) -> Option<&'static str> {
    file(id, "egg.json").and_then(|b| std::str::from_utf8(b).ok())
}

/// Every library id (`minecraft/paper`), in order.
fn ids() -> impl Iterator<Item = &'static str> {
    files()
        .iter()
        .filter_map(|(path, _)| path.strip_suffix("/egg.json"))
}

/// The first sentence of `text`.
fn first_sentence(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    match line.find(". ") {
        Some(i) => line[..=i].to_string(),
        None => line.to_string(),
    }
}

/// `arch: [amd64, arm64]` from a raptr.yaml, without parsing all of it.
fn yaml_arch(yaml: &str) -> Vec<String> {
    yaml.lines()
        .find_map(|l| l.strip_prefix("arch:"))
        .map(|list| {
            list.trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|a| a.trim().trim_matches('"').to_string())
                .filter(|a| !a.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Everything in the library, built-ins first. Built once, on first use.
pub fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(build_entries)
}

pub fn entry(id: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.id == id)
}

fn build_entries() -> Vec<Entry> {
    #[derive(serde::Deserialize)]
    struct Head {
        name: String,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        scripts: Option<Scripts>,
    }
    #[derive(serde::Deserialize)]
    struct Scripts {
        #[serde(default)]
        installation: Option<Install>,
    }
    #[derive(serde::Deserialize)]
    struct Install {
        #[serde(default)]
        container: Option<String>,
        #[serde(default)]
        script: Option<String>,
    }

    let mut out = Vec::new();
    let mut replaced: Vec<&str> = Vec::new();
    for (order, recipe) in crate::catalog::recipe::built_in().into_iter().enumerate() {
        // A custom jar is only made by importing a server.
        if !recipe.supports_this_os() || recipe.id == "custom-java" {
            continue;
        }
        let egg = BUILT_IN_FOR
            .iter()
            .find(|(r, _)| *r == recipe.id)
            .map(|(_, egg)| *egg)
            .filter(|egg| egg_json(egg).is_some());
        replaced.extend(egg);
        let category = if recipe.game.starts_with("Minecraft") {
            Category::Minecraft
        } else {
            egg.map_or(Category::Games, |e| Category::of_folder(folder(e)))
        };
        out.push(entry_from(
            egg.map_or_else(|| format!("builtin/{}", recipe.id), str::to_string),
            recipe.name.clone(),
            recipe.description.clone(),
            category,
            egg.and_then(|e| file(e, "icon.png")),
            Vec::new(),
            false,
            Some(recipe.id.clone()),
            order as u32,
        ));
    }
    for id in ids() {
        if replaced.contains(&id) {
            continue;
        }
        let Some(head) = egg_json(id).and_then(|j| serde_json::from_str::<Head>(j).ok()) else {
            continue;
        };
        let category = Category::of_folder(folder(id));
        let name = head
            .name
            .strip_prefix("Minecraft: ")
            .unwrap_or(&head.name)
            .to_string();
        let arch = file(id, "raptr.yaml")
            .and_then(|y| std::str::from_utf8(y).ok())
            .map(yaml_arch)
            .unwrap_or_default();
        let install = head.scripts.and_then(|s| s.installation);
        let steamcmd = install.is_some_and(|i| {
            uses_steamcmd(
                i.container.as_deref().unwrap_or_default(),
                i.script.as_deref().unwrap_or_default(),
            )
        });
        out.push(entry_from(
            id.to_string(),
            name,
            first_sentence(head.description.as_deref().unwrap_or_default()),
            category,
            file(id, "icon.png"),
            arch,
            steamcmd,
            None,
            if category == Category::Minecraft {
                100
            } else {
                1000
            },
        ));
    }
    out.sort_by_key(|e| (e.order, e.name.to_lowercase()));
    out
}

#[allow(clippy::too_many_arguments)]
fn entry_from(
    id: String,
    name: String,
    description: String,
    category: Category,
    icon: Option<&'static [u8]>,
    arch: Vec<String>,
    steamcmd: bool,
    builtin: Option<String>,
    order: u32,
) -> Entry {
    let search = format!("{name} {description} {}", category.label()).to_lowercase();
    Entry {
        featured: builtin.is_some(),
        id,
        name,
        description,
        category,
        icon,
        arch,
        steamcmd,
        builtin,
        order,
        search,
    }
}

fn folder(id: &str) -> &str {
    id.split('/').next().unwrap_or_default()
}

/// The port a new server from this entry suggests.
fn default_port(id: &str) -> u16 {
    let name = id.split('/').nth(1).unwrap_or_default();
    match folder(id) {
        "minecraft"
            if ["bedrock", "nukkit", "pocketmine", "endstone", "waterdog"]
                .iter()
                .any(|n| name.contains(n)) =>
        {
            19132
        }
        "minecraft" => 25565,
        "steam" | "standalone" => 27015,
        "voice" if name == "mumble" => 64738,
        "voice" if name.starts_with("teamspeak") => 9987,
        "voice" => 6667,
        _ => 8080,
    }
}

/// The recipe an egg in the library makes (always the egg's, never the built-in's).
pub fn recipe(id: &str) -> Result<Recipe, String> {
    let json = egg_json(id).ok_or_else(|| format!("{id} isn't in the server library"))?;
    let settings = file(id, "raptr.yaml")
        .map(|y| RaptrSettings::from_yaml(&String::from_utf8_lossy(y)))
        .transpose()?;
    crate::catalog::eggs::convert_with(
        json,
        Some(LibraryHints {
            id,
            settings,
            default_port: default_port(id),
        }),
    )
    .map_err(|e| format!("{id}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::recipe::{ConfigFormat, VariableKind};

    #[test]
    fn every_egg_imports() {
        let ids: Vec<&str> = ids().collect();
        assert!(ids.len() >= 350, "only {} eggs", ids.len());
        let mut failed = Vec::new();
        let mut skipped = Vec::new();
        let mut formats = std::collections::BTreeMap::new();
        let mut source_queries = 0;
        let mut patterns = 0;
        for id in &ids {
            match recipe(id) {
                Ok(recipe) => {
                    assert!(recipe.id.starts_with("lib-"), "{id}");
                    source_queries +=
                        usize::from(recipe.egg.as_ref().unwrap().source_query.is_some());
                    patterns += usize::from(!recipe.startup.done_regex.is_empty());
                    skipped.extend(recipe.egg.unwrap().skipped);
                    for file in &recipe.config_files {
                        *formats.entry(format!("{:?}", file.format)).or_insert(0) += 1;
                    }
                }
                Err(e) => failed.push(e),
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
        // Steam games' player counts (A2S): every `query: source` whose port is known.
        assert!(source_queries >= 50, "{source_queries}");
        // `regex:` ready lines (TeamSpeak, …) compile, or those servers never get Running.
        assert!(patterns >= 50, "{patterns}");
        // Only conditional rules (`if_value`) and `{{config.docker.interface}}` are
        // left out.
        assert!(skipped.len() <= 10, "{skipped:#?}");
        // Every parser the library uses is applied.
        for format in [
            ConfigFormat::Ini,
            ConfigFormat::Json,
            ConfigFormat::Yaml,
            ConfigFormat::Xml,
        ] {
            assert!(formats.contains_key(&format!("{format:?}")), "{format:?}");
        }
    }

    #[test]
    fn built_ins_replace_their_eggs() {
        let entries = entries();
        assert!(entries.len() > 330);
        // Built-ins first, then Minecraft.
        assert!(entries[0].featured);
        let paper = entry("minecraft/paper").unwrap();
        assert_eq!(paper.builtin.as_deref(), Some("minecraft-paper"));
        assert!(paper.icon.is_some() && !paper.needs_docker());
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids.iter().filter(|id| **id == "minecraft/paper").count(), 1);
        let quilt = entry("minecraft/quilt").unwrap();
        assert!(quilt.needs_docker() && quilt.name == "Quilt");
        assert_eq!(quilt.category, Category::Minecraft);
        assert!(quilt.matches("QUILT minecraft"));
        let first_other = entries.iter().position(|e| !e.featured).unwrap();
        assert_eq!(entries[first_other].category, Category::Minecraft);
    }

    #[test]
    fn library_recipes_carry_raptr_settings() {
        let quilt = recipe("minecraft/quilt").unwrap();
        assert_eq!(quilt.id, "lib-minecraft-quilt");
        assert_eq!(quilt.game, "Minecraft: Java Edition");
        assert!(!quilt.addons.is_empty());
        assert!(quilt.backup.is_some());
        let egg = quilt.egg.as_ref().unwrap();
        assert_eq!(egg.library.as_deref(), Some("minecraft/quilt"));
        let port = quilt.variables.iter().find(|v| v.key == "PORT").unwrap();
        assert_eq!(
            (port.kind, port.default.as_str()),
            (VariableKind::Port, "25565")
        );
        let valheim = recipe("steam/valheim").unwrap();
        assert_eq!(valheim.arch, ["amd64"]);
        assert_eq!(arch_fit(&["amd64".into(), "arm64".into()]), ArchFit::Native);
        let x86 = ["amd64".to_string()];
        assert_eq!(arch_fit_on("arm64", &x86, true), ArchFit::Emulated);
        assert_eq!(arch_fit_on("arm64", &x86, false), ArchFit::Unsupported);
        assert_eq!(arch_fit_on("amd64", &x86, false), ArchFit::Native);
        assert_eq!(
            ArchFit::Emulated.note(),
            Some("Runs under emulation (slower).")
        );
        // A stub saved for a server turns back into the same recipe.
        let again =
            crate::catalog::eggs::convert(&crate::catalog::eggs::library_stub("minecraft/quilt"))
                .unwrap();
        assert_eq!(again.id, quilt.id);
    }

    #[test]
    fn steam_eggs_are_refused_on_apple_silicon() {
        // From the eggs' own install scripts and images, not a list of games.
        assert!(uses_steamcmd(
            "ghcr.io/x/yolks:installer",
            "cd /tmp\n./steamcmd.sh +login anonymous"
        ));
        assert!(uses_steamcmd(
            "ghcr.io/parkervcp/installers:steamcmd_debian",
            ""
        ));
        assert!(!uses_steamcmd(
            "ghcr.io/x/yolks:installer",
            "curl -o server.zip https://x"
        ));

        let soldat = entry("steam/soldat").unwrap();
        assert!(soldat.steamcmd);
        // Assetto Corsa downloads an ARM build, no SteamCMD.
        assert!(!entry("steam/assetto-corsa").unwrap().steamcmd);
        assert!(!entry("minecraft/nanolimbo").unwrap().steamcmd);
        assert!(recipe("steam/soldat").unwrap().uses_steamcmd());

        let x86 = ["amd64".to_string()];
        let fit = fit_on("macos", "arm64", &x86, true, true);
        assert_eq!(fit, ArchFit::SteamOnAppleSilicon);
        assert!(!fit.can_run());
        assert_eq!(fit.badge(), Some("Not on Apple Silicon"));
        assert!(fit.note().unwrap().contains("raptr serve"));
        // Intel Macs and Linux/Windows PCs run SteamCMD; other eggs on ARM Macs emulate.
        assert_eq!(fit_on("macos", "amd64", &x86, true, false), ArchFit::Native);
        assert_eq!(fit_on("linux", "amd64", &x86, true, false), ArchFit::Native);
        assert_eq!(
            fit_on("windows", "amd64", &x86, true, false),
            ArchFit::Native
        );
        assert_eq!(
            fit_on("macos", "arm64", &x86, false, true),
            ArchFit::Emulated
        );
        assert!(ArchFit::Emulated.can_run() && ArchFit::Native.can_run());
        assert!(!ArchFit::Unsupported.can_run());
        assert_eq!(ArchFit::Emulated.badge(), None);
    }
}

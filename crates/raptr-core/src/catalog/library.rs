//! The server library: the eggs in `eggs/` (packed into the app by `build.rs`), one
//! entry each. An egg runs in a container (its images and install script) and, when it
//! has a `native:` block that supports this OS, on this computer too; those come first.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::Recipe;
use crate::catalog::egg::{self, Egg, LibraryHints};
use crate::catalog::recipe::Protocol;

static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/library.bin.zst"));

/// Eggs that run on this computer, in the order they're shown first. Any other egg with
/// a `native:` block follows them.
const FEATURED: &[&str] = &[
    "minecraft/paper",
    "minecraft/purpur",
    "minecraft/fabric",
    "minecraft/vanilla",
    "minecraft/forge",
    "minecraft/neoforge",
    "minecraft/folia",
    "minecraft/velocity",
    "minecraft/bedrock",
    "standalone/terraria",
    "steam/valheim",
    "steam/palworld",
    "steam/satisfactory",
    "steam/project-zomboid",
    "steam/rust",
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
    /// `minecraft/paper`.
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
    /// The server type that runs it on this computer (`minecraft-paper`), when it can.
    pub native: Option<String>,
    /// It can run in a container (it has images).
    pub container: bool,
    /// Runs on this computer: shown first.
    pub featured: bool,
    /// Sort order: native ones, then Minecraft, then everything else by name.
    pub order: u32,
    /// Lowercase name, description and category, for searching.
    pub search: String,
}

impl Entry {
    /// Only runs in a container.
    pub fn needs_docker(&self) -> bool {
        self.native.is_none()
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

/// A library egg, read from its `egg.yaml`.
pub fn egg(id: &str) -> Result<Egg, String> {
    let text = file(id, egg::EGG_FILE)
        .and_then(|b| std::str::from_utf8(b).ok())
        .ok_or_else(|| format!("{id} isn't in the server library"))?;
    Egg::from_yaml(text).map_err(|e| format!("{id}: {e}"))
}

/// A library egg's install script.
pub fn install_script(id: &str, egg: &Egg) -> Option<&'static str> {
    file(id, egg.install_file()?).and_then(|b| std::str::from_utf8(b).ok())
}

/// Every library id (`minecraft/paper`), in order.
fn ids() -> impl Iterator<Item = &'static str> {
    files()
        .iter()
        .filter_map(|(path, _)| path.strip_suffix("/egg.yaml"))
}

/// Everything in the library, built-ins first. Built once, on first use.
pub fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(build_entries)
}

pub fn entry(id: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.id == id)
}

/// Every server type that runs on this computer (all OSes), compiled from the eggs'
/// `native:` blocks: the featured ones first. Built once.
pub fn natives() -> &'static [Recipe] {
    static NATIVES: OnceLock<Vec<Recipe>> = OnceLock::new();
    NATIVES.get_or_init(|| {
        let mut out: Vec<(usize, Recipe)> = ids()
            .filter_map(|id| {
                let egg = egg(id).ok()?;
                let recipe = egg::native::compile(&egg, &egg::native::native_id(id))?
                    .unwrap_or_else(|e| panic!("{id}: {e}"));
                let rank = FEATURED
                    .iter()
                    .position(|f| *f == id)
                    .unwrap_or(FEATURED.len());
                Some((rank, recipe))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        out.into_iter().map(|(_, r)| r).collect()
    })
}

fn build_entries() -> Vec<Entry> {
    let mut out = Vec::new();
    for id in ids() {
        let Ok(head) = egg(id) else {
            continue;
        };
        if head.raptr.unlisted {
            continue;
        }
        let native_id = egg::native::native_id(id);
        let native_recipe = natives()
            .iter()
            .find(|r| r.id == native_id && r.supports_this_os());
        let native = native_recipe.map(|r| r.id.clone());
        let container = !head.docker_images.is_empty();
        if native.is_none() && !container {
            continue;
        }
        let category = Category::of_folder(folder(id));
        let steamcmd = head.scripts.installation.as_ref().is_some_and(|i| {
            uses_steamcmd(&i.container, install_script(id, &head).unwrap_or_default())
        });
        let order = match FEATURED.iter().position(|f| *f == id) {
            Some(rank) if native.is_some() => rank as u32,
            _ if native.is_some() => 50,
            _ if category == Category::Minecraft => 100,
            _ => 1000,
        };
        out.push(entry_from(
            id.to_string(),
            egg::native::short_name(&head),
            egg::native::first_sentence(head.description.as_deref().unwrap_or_default()),
            category,
            file(id, "icon.png"),
            // The CPUs of the way it runs by default: on this computer when it can.
            native_recipe.map_or_else(|| head.raptr.arch.clone(), |r| r.arch.clone()),
            steamcmd && native.is_none(),
            native,
            container,
            order,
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
    native: Option<String>,
    container: bool,
    order: u32,
) -> Entry {
    let search = format!("{name} {description} {}", category.label()).to_lowercase();
    Entry {
        featured: native.is_some(),
        id,
        name,
        description,
        category,
        icon,
        arch,
        steamcmd,
        native,
        container,
        order,
        search,
    }
}

fn folder(id: &str) -> &str {
    id.split('/').next().unwrap_or_default()
}

/// The port a new server from this entry suggests, and its protocol, when the egg
/// doesn't say (`raptr.port`).
fn default_port(id: &str) -> (u16, Protocol) {
    let name = id.split('/').nth(1).unwrap_or_default();
    match folder(id) {
        "minecraft"
            if [
                "bedrock",
                "nukkit",
                "pocketmine",
                "endstone",
                "waterdog",
                "geyser",
            ]
            .iter()
            .any(|n| name.contains(n)) =>
        {
            (19132, Protocol::Udp)
        }
        // Java servers and proxies (Geyser's own Bedrock port is in its config).
        "minecraft" => (25565, Protocol::Tcp),
        "steam" | "standalone" => (27015, Protocol::Both),
        "voice" if name == "mumble" => (64738, Protocol::Both),
        "voice" if name.starts_with("teamspeak") => (9987, Protocol::Udp),
        "voice" => (6667, Protocol::Tcp),
        // Apps: a web page.
        _ => (8080, Protocol::Tcp),
    }
}

/// The library egg that installs Steam app `app_id` (its `SRCDS_APPID`, or its
/// `native:` Steam app), for importing a Steam game's folder.
pub fn by_steam_app(app_id: u32) -> Option<&'static str> {
    let wanted = app_id.to_string();
    entries()
        .iter()
        .filter(|e| e.id.starts_with("steam/") || e.id.starts_with("standalone/"))
        .find(|e| {
            let Ok(egg) = egg(&e.id) else {
                return false;
            };
            egg.variables
                .iter()
                .any(|v| v.env_variable == "SRCDS_APPID" && v.default_value == wanted)
                || e.native
                    .as_deref()
                    .and_then(|n| natives().iter().find(|r| r.id == n))
                    .and_then(|r| r.steam.as_ref())
                    .is_some_and(|s| s.app_id == app_id)
        })
        .map(|e| e.id.as_str())
}

/// The recipe an egg in the library makes (always the egg's, never the built-in's).
pub fn recipe(id: &str) -> Result<Recipe, String> {
    let egg = egg(id)?;
    egg::compile(&egg, install_script(id, &egg), Some(hints(id))).map_err(|e| format!("{id}: {e}"))
}

/// What the library knows about its egg `id` (`minecraft/paper`) beyond the egg.
pub fn hints(id: &str) -> LibraryHints<'_> {
    let (default_port, protocol) = default_port(id);
    LibraryHints {
        id,
        default_port,
        protocol,
    }
}

/// The library id of an egg from the library: by its `raptr.source.path`
/// (`eggs/steam/valheim`), or by the folder it's in (`…/eggs/steam/valheim`).
pub fn id_of(egg: &Egg, folder: Option<&std::path::Path>) -> Option<&'static str> {
    let from_source = egg
        .raptr
        .source
        .as_ref()
        .and_then(|s| s.path.strip_prefix("eggs/"))
        .map(|p| p.trim_end_matches('/').to_string());
    let from_folder = folder.and_then(|dir| {
        let mut parts = dir
            .components()
            .rev()
            .map(|c| c.as_os_str().to_string_lossy());
        let name = parts.next()?;
        let category = parts.next()?;
        Some(format!("{category}/{name}"))
    });
    [from_source, from_folder]
        .into_iter()
        .flatten()
        .find_map(|id| ids().find(|known| *known == id))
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
        let mut dropped_queries = Vec::new();
        let mut clashes = Vec::new();
        let mut patterns = 0;
        for id in &ids {
            // Eggs that only run on this computer have no container side.
            if egg(id).unwrap().docker_images.is_empty() {
                continue;
            }
            match recipe(id) {
                Ok(recipe) => {
                    assert!(recipe.id.starts_with("lib-"), "{id}");
                    let has_query = recipe.egg.as_ref().unwrap().source_query.is_some();
                    source_queries += usize::from(has_query);
                    // An egg's player query is never silently lost.
                    if egg(id)
                        .unwrap()
                        .raptr
                        .players
                        .is_some_and(|p| p.query == "source")
                        && !has_query
                    {
                        dropped_queries.push(id.to_string());
                    }
                    // Two ports a new server listens on can't start out the same.
                    let ports = recipe.ports(&recipe.default_values());
                    for (i, (a, pa)) in ports.iter().enumerate() {
                        for (b, pb) in &ports[i + 1..] {
                            let overlap =
                                pa == pb || *pa == Protocol::Both || *pb == Protocol::Both;
                            if a == b && overlap {
                                clashes.push(format!("{id}: {a}"));
                            }
                        }
                    }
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
        assert!(dropped_queries.is_empty(), "{dropped_queries:#?}");
        assert!(clashes.is_empty(), "{clashes:#?}");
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

    /// What `raptr egg check` finds: both sides compile, start commands only use values
    /// the egg has and never hand them to a shell, images are image names, and ports
    /// don't clash.
    #[test]
    fn every_egg_passes_the_checks() {
        let mut problems = Vec::new();
        for id in ids() {
            let egg = egg(id).unwrap();
            for problem in egg::lint::problems(&egg, install_script(id, &egg), Some(hints(id))) {
                problems.push(format!("{id}: {problem}"));
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn built_ins_replace_their_eggs() {
        let entries = entries();
        assert!(entries.len() > 330);
        // Built-ins first, then Minecraft.
        assert!(entries[0].featured);
        let paper = entry("minecraft/paper").unwrap();
        assert_eq!(paper.native.as_deref(), Some("minecraft-paper"));
        assert!(paper.container, "Paper runs in a container too");
        assert!(paper.icon.is_some() && !paper.needs_docker());
        assert!(entry("minecraft/custom-java").is_none(), "unlisted");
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
            crate::catalog::egg::convert(&crate::catalog::egg::library_stub("minecraft/quilt"))
                .unwrap();
        assert_eq!(again.id, quilt.id);
    }

    #[test]
    fn other_games_get_their_own_ports_memory_and_stops() {
        let port = |r: &Recipe| {
            let v = r.variables.iter().find(|v| v.key == "PORT").unwrap();
            (v.default.clone(), v.protocol)
        };
        let memory = |r: &Recipe| {
            let v = r.variables.iter().find(|v| v.key == "MEMORY").unwrap();
            v.default.parse::<u64>().unwrap()
        };
        // Valheim: its own port, the query next to it, and time to save its world.
        let valheim = recipe("steam/valheim").unwrap();
        assert_eq!(port(&valheim), ("2456".into(), Protocol::Udp));
        let values = valheim.default_values();
        assert_eq!(valheim.source_query_port(&values), Some(2457));
        assert!(valheim.ports(&values).contains(&(2457, Protocol::Udp)));
        assert_eq!(valheim.stop_timeout().as_secs(), 90);
        // Rising World's query is the port below.
        let rising = recipe("steam/rising-world").unwrap();
        assert_eq!(
            rising.source_query_port(&rising.default_values()),
            Some(4254)
        );
        // Factorio, Terraria: their own ports and protocols.
        assert_eq!(
            port(&recipe("standalone/factorio").unwrap()),
            ("34197".into(), Protocol::Udp)
        );
        assert_eq!(
            port(&recipe("standalone/terraria").unwrap()),
            ("7777".into(), Protocol::Tcp)
        );
        // Minecraft: Java is TCP, Bedrock (and Geyser) UDP.
        assert_eq!(
            port(&recipe("minecraft/quilt").unwrap()),
            ("25565".into(), Protocol::Tcp)
        );
        assert_eq!(
            port(&recipe("minecraft/geyser").unwrap()),
            ("19132".into(), Protocol::Udp)
        );
        // Geyser's Java server is somewhere else: not a port Geyser listens on.
        let geyser = recipe("minecraft/geyser").unwrap();
        let java = geyser
            .variables
            .iter()
            .find(|v| v.key == "JAVA_PORT")
            .unwrap();
        assert_ne!(java.kind, VariableKind::Port);
        // ARK: the memory it was tested with, a long stop, and RCON kept off the router.
        let ark = recipe("steam/ark").unwrap();
        assert!(memory(&ark) >= 8192, "{}", memory(&ark));
        assert_eq!(ark.stop_timeout().as_secs(), 180);
        let values = ark.default_values();
        assert_eq!(ark.admin_ports(&values), [27020]);
        assert!(ark.ports(&values).iter().any(|(p, _)| *p == 27020));
        assert!(!ark.public_ports(&values).iter().any(|(p, _)| *p == 27020));
        // Web admin panels, remote APIs and query consoles stay on this computer too.
        for (id, admin) in [
            ("standalone/fivem", &[40120][..]),
            ("steam/killing-floor-2", &[8080]),
            ("steam/space-engineers", &[8080]),
            ("voice/teamspeak6", &[10022, 10080, 10443]),
        ] {
            let recipe = recipe(id).unwrap();
            let values = recipe.default_values();
            assert_eq!(recipe.admin_ports(&values), admin, "{id}");
            let public = recipe.public_ports(&values);
            assert!(!public.is_empty(), "{id}");
            assert!(!public.iter().any(|(p, _)| admin.contains(p)), "{id}");
        }
        // Git over SSH is for everyone who clones, like the web page.
        let gitea = recipe("software/gitea").unwrap();
        assert!(gitea.admin_ports(&gitea.default_values()).is_empty());
        // Small games keep 2 GB; anything else stops in 30 seconds.
        let terraria = recipe("standalone/terraria").unwrap();
        assert_eq!(memory(&terraria), 2048);
        assert_eq!(terraria.stop_timeout().as_secs(), 30);
    }

    #[test]
    fn backups_leave_out_the_games_own_files() {
        let native = |id: &str| natives().iter().find(|r| r.id == id).unwrap().clone();
        let ark = recipe("steam/ark").unwrap();
        for skip in ["ShooterGame/Binaries", "Engine", "steamcmd", "steamapps"] {
            assert!(ark.backup_skip.iter().any(|s| s == skip), "{skip}");
        }
        // On this computer too, from the same egg.
        let valheim = native("steam-valheim");
        assert!(
            valheim
                .backup_skip
                .iter()
                .any(|s| s == "valheim_server_Data")
        );
        assert!(valheim.backup_skip.iter().any(|s| s == "steamapps"));
        // Every Steam game skips SteamCMD's files; Minecraft keeps everything.
        assert!(
            recipe("steam/cs2")
                .unwrap()
                .backup_skip
                .iter()
                .any(|s| s == "steamcmd")
        );
        assert!(native("minecraft-paper").backup_skip.is_empty());
        assert!(recipe("minecraft/quilt").unwrap().backup_skip.is_empty());
    }

    #[test]
    fn steam_games_know_their_app() {
        let native = |id: &str| natives().iter().find(|r| r.id == id).unwrap().clone();
        let valheim = recipe("steam/valheim").unwrap();
        let mut values = valheim.default_values();
        let app = valheim.steam_app(&values).unwrap();
        assert_eq!((app.app_id, app.beta), (896_660, None));
        values.insert("SRCDS_BETAID".into(), "public-test".into());
        assert_eq!(
            valheim.steam_app(&values).unwrap().beta.as_deref(),
            Some("public-test")
        );
        let on_this_computer = native("steam-valheim");
        assert_eq!(
            on_this_computer
                .steam_app(&on_this_computer.default_values())
                .unwrap()
                .app_id,
            896_660
        );
        // Not a Steam game.
        assert!(
            recipe("minecraft/quilt")
                .unwrap()
                .steam_app(&values)
                .is_none()
        );
    }

    #[test]
    fn games_know_where_their_mods_come_from() {
        use crate::catalog::recipe::ModSource;
        let valheim = recipe("steam/valheim").unwrap();
        let mods = valheim.egg.as_ref().unwrap().mods.clone().unwrap();
        assert_eq!(mods.source, ModSource::Thunderstore);
        let mut values = valheim.default_values();
        assert_eq!(mods.dir(&valheim, &values), None, "vanilla: no mods");
        values.insert("MOD_LOADER".into(), "bepinex".into());
        assert_eq!(
            mods.dir(&valheim, &values).as_deref(),
            Some("BepInEx/plugins")
        );

        let rust = recipe("steam/rust").unwrap();
        let mods = rust.egg.as_ref().unwrap().mods.clone().unwrap();
        assert_eq!(mods.source, ModSource::Umod);
        let mut values = rust.default_values();
        values.insert("FRAMEWORK".into(), "carbon".into());
        assert_eq!(mods.dir(&rust, &values).as_deref(), Some("carbon/plugins"));

        // The Workshop games.
        for id in [
            "steam/ark",
            "steam/conan-exiles",
            "steam/cs2",
            "steam/gmod",
            "steam/squad",
        ] {
            let workshop = recipe(id).unwrap().egg.unwrap().workshop;
            assert!(workshop.is_some(), "{id}");
        }
        let cs2 = recipe("steam/cs2").unwrap().egg.unwrap().workshop.unwrap();
        assert!(cs2.collection);
        assert_eq!(cs2.app_id, 730);
    }

    #[test]
    fn consoles_follow_the_game() {
        let native = |id: &str| natives().iter().find(|r| r.id == id).unwrap().clone();
        // Valheim has no console, in a container or not.
        assert!(!recipe("steam/valheim").unwrap().takes_commands());
        assert!(!native("steam-valheim").takes_commands());
        assert_eq!(recipe("steam/valheim").unwrap().announce_line("hi"), None);
        // Palworld's container talks RCON for it; on this computer it has no console.
        assert!(recipe("steam/palworld").unwrap().takes_commands());
        assert!(!native("steam-palworld").takes_commands());
        // Each game's own way to tell players.
        assert_eq!(
            recipe("steam/ark").unwrap().announce_line("Restarting"),
            Some("ServerChat Restarting".into())
        );
        assert_eq!(
            native("standalone-terraria").announce_line("Hi"),
            Some("say Hi".into())
        );
        assert_eq!(
            native("minecraft-paper").announce_line("Hi"),
            Some("say Hi".into())
        );
        // Proxies and games Raptr doesn't know can't.
        assert_eq!(native("minecraft-velocity").announce_line("Hi"), None);
        assert_eq!(
            recipe("steam/conan-exiles").unwrap().announce_line("Hi"),
            None
        );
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

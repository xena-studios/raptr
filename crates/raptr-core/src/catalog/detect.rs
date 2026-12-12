//! "Import an existing server": what kind of server a folder holds, by its files.
//! Paper, Purpur, Folia, Spigot, Fabric, Forge, NeoForge, Vanilla, Velocity and
//! Bedrock map to their recipes; any other server jar becomes a "Custom Java server".
//! Also reads the game version, port, memory, description and EULA where it can.

use std::io::Read;
use std::path::{Path, PathBuf};

/// The kinds of server Raptr recognises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Paper,
    Purpur,
    Folia,
    Spigot,
    Fabric,
    Forge,
    NeoForge,
    Vanilla,
    Velocity,
    Bedrock,
    /// A server jar of some other kind: run as it is.
    CustomJava,
    /// Another game, made from its library egg ([`Detected::egg`]).
    Game,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Paper => "Paper",
            Kind::Purpur => "Purpur",
            Kind::Folia => "Folia",
            Kind::Spigot => "Spigot",
            Kind::Fabric => "Fabric",
            Kind::Forge => "Forge",
            Kind::NeoForge => "NeoForge",
            Kind::Vanilla => "Vanilla",
            Kind::Velocity => "Velocity",
            Kind::Bedrock => "Bedrock",
            Kind::CustomJava => "Custom Java server",
            Kind::Game => "Game server",
        }
    }

    /// The recipe that runs it. Spigot runs on Paper, which takes the same plugins.
    pub fn recipe(self) -> &'static str {
        match self {
            Kind::Paper | Kind::Spigot => "minecraft-paper",
            Kind::Purpur => "minecraft-purpur",
            Kind::Folia => "minecraft-folia",
            Kind::Fabric => "minecraft-fabric",
            Kind::Forge => "minecraft-forge",
            Kind::NeoForge => "minecraft-neoforge",
            Kind::Vanilla => "minecraft-vanilla",
            Kind::Velocity => "minecraft-velocity",
            Kind::Bedrock => "minecraft-bedrock",
            Kind::CustomJava => "minecraft-custom-java",
            // Made from its egg: see `Detected::egg`.
            Kind::Game => "",
        }
    }
}

/// What a server folder holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    pub kind: Kind,
    /// The folder the server's files are in (an archive's single top folder, say).
    pub root: PathBuf,
    /// The game version, when the files say.
    pub version: Option<String>,
    /// Fabric loader, Forge or NeoForge build.
    pub loader_version: Option<String>,
    /// The jar it starts from (Java servers).
    pub jar: Option<String>,
    pub port: Option<u16>,
    pub memory_mb: Option<u32>,
    pub motd: Option<String>,
    /// `eula.txt` says the EULA was accepted.
    pub eula: bool,
    /// Things to tell the person ("Spigot runs on Paper here").
    pub notes: Vec<String>,
    /// Another game: the library egg that runs it (`steam/valheim`) and its name.
    pub egg: Option<(String, String)>,
}

/// Folders inside a server, never a wrapper around one.
const SERVER_FOLDERS: &[&str] = &[
    "steamapps",
    "bin",
    "libraries",
    "world",
    "worlds",
    "mods",
    "plugins",
    "config",
    "versions",
    "cache",
    "logs",
];

/// The folder holding the server: `dir`, or its only subfolder when `dir` has nothing
/// else (archives often wrap everything in one folder).
pub fn server_root(dir: &Path) -> PathBuf {
    let mut root = dir.to_path_buf();
    for _ in 0..3 {
        let Ok(read) = std::fs::read_dir(&root) else {
            break;
        };
        let entries: Vec<_> = read
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                !name.starts_with('.') && name != "__MACOSX"
            })
            .collect();
        match entries.as_slice() {
            // Not a folder a server keeps its own things in.
            [only]
                if only.file_type().is_ok_and(|t| t.is_dir())
                    && !SERVER_FOLDERS.contains(&only.file_name().to_string_lossy().as_ref()) =>
            {
                root = only.path()
            }
            _ => break,
        }
    }
    root
}

/// Looks at a server folder. `None` when there's no server in it.
pub fn detect(dir: &Path) -> Option<Detected> {
    let root = server_root(dir);
    let has = |rel: &str| root.join(rel).exists();
    let jars = jars_in(&root);
    let script_jar = start_scripts(&root).find_map(|text| jar_in_script(&text, &jars));
    let properties = read(&root.join("server.properties")).unwrap_or_default();
    let prop = |key: &str| property(&properties, key);

    let mut detected = Detected {
        kind: Kind::CustomJava,
        root: root.clone(),
        version: None,
        loader_version: None,
        jar: None,
        port: prop("server-port").and_then(|p| p.parse().ok()),
        memory_mb: start_scripts(&root).find_map(|text| xmx_mb(&text)),
        motd: prop("motd").filter(|m| !m.contains('\\') && m.len() <= 200),
        eula: read(&root.join("eula.txt"))
            .is_some_and(|t| property(&t, "eula") == Some("true".into())),
        notes: Vec::new(),
        egg: None,
    };
    if let Some(game) = other_game(&root) {
        detected.kind = Kind::Game;
        detected.memory_mb = None;
        detected.notes.push(format!(
            "Raptr makes it from its {} server type, then has Steam check its files where \
             it's a Steam game.",
            game.1
        ));
        detected.egg = Some(game);
        return Some(detected);
    }
    let named = |prefix: &str| {
        jars.iter()
            .find(|j| j.to_lowercase().starts_with(prefix))
            .cloned()
    };

    if has("bedrock_server") || has("bedrock_server.exe") {
        detected.kind = Kind::Bedrock;
        detected.memory_mb = None;
        return Some(detected);
    }
    if let Some(build) = newest_dir(&root.join("libraries/net/neoforged/neoforge")) {
        detected.kind = Kind::NeoForge;
        detected.version = crate::catalog::providers::forge::neoforge_mc(&build);
        detected.loader_version = Some(build);
        return Some(detected);
    }
    if let Some(full) = newest_dir(&root.join("libraries/net/minecraftforge/forge")) {
        // "1.20.1-47.3.0": Minecraft, then the Forge build.
        let (mc, build) = full.split_once('-').unwrap_or((full.as_str(), ""));
        detected.kind = Kind::Forge;
        detected.version = Some(mc.to_string());
        detected.loader_version = (!build.is_empty()).then(|| build.to_string());
        return Some(detected);
    }
    // Forge before 1.17 starts from its own jar, which Raptr runs as it is.
    if let Some(jar) = named("forge-") {
        detected.kind = Kind::CustomJava;
        detected.version = mc_version_in(&jar);
        detected.jar = Some(jar);
        detected
            .notes
            .push("This is an older Forge server; Raptr runs its jar as it is.".into());
        return Some(detected);
    }
    let fabric_jar = named("fabric-server");
    if fabric_jar.is_some() || has(".fabric") || has("fabric-server-launcher.properties") {
        detected.kind = Kind::Fabric;
        if let Some(name) = &fabric_jar {
            // fabric-server-mc.1.21.4-loader.0.16.10-launcher.1.0.1.jar
            detected.version = between(name, "mc.", "-loader");
            detected.loader_version = between(name, "loader.", "-launcher");
        }
        if detected.version.is_none() {
            let vanilla = std::fs::read_to_string(root.join("fabric-server-launcher.properties"))
                .ok()
                .and_then(|t| property(&t, "serverJar"))
                .unwrap_or_else(|| "server.jar".into());
            detected.version = jar_version(&root.join(vanilla)).or_else(|| versions_dir(&root));
        }
        return Some(detected);
    }

    let kind = if has("velocity.toml") || named("velocity").is_some() {
        Kind::Velocity
    } else if has("purpur.yml") || named("purpur").is_some() {
        Kind::Purpur
    } else if named("folia").is_some() {
        Kind::Folia
    } else if has("config/paper-global.yml") || has("paper.yml") || named("paper").is_some() {
        Kind::Paper
    } else if has("spigot.yml") || named("spigot").is_some() || named("craftbukkit").is_some() {
        Kind::Spigot
    } else {
        let main = script_jar
            .clone()
            .or_else(|| jars.iter().find(|j| *j == "server.jar").cloned())
            .or_else(|| (jars.len() == 1).then(|| jars[0].clone()));
        match main.as_deref().map(|j| main_class(&root.join(j))) {
            Some(Some(class)) if class.starts_with("io.papermc.paperclip") => Kind::Paper,
            Some(Some(class)) if class.starts_with("net.minecraft.") => Kind::Vanilla,
            _ if named("minecraft_server").is_some() => Kind::Vanilla,
            _ if jars.is_empty() => return None,
            _ => Kind::CustomJava,
        }
    };
    detected.kind = kind;
    let jar = script_jar
        .or_else(|| {
            let prefix = match kind {
                Kind::Velocity => "velocity",
                Kind::Purpur => "purpur",
                Kind::Folia => "folia",
                Kind::Paper => "paper",
                Kind::Spigot => "spigot",
                Kind::Vanilla => "minecraft_server",
                _ => "server",
            };
            named(prefix)
        })
        .or_else(|| jars.iter().find(|j| *j == "server.jar").cloned())
        .or_else(|| biggest(&root, &jars));
    if kind == Kind::Velocity {
        // velocity-3.4.0-SNAPSHOT-500.jar → 3.4.0-SNAPSHOT
        detected.version = jar.as_deref().and_then(velocity_version);
        detected.port = std::fs::read_to_string(root.join("velocity.toml"))
            .ok()
            .and_then(|t| velocity_port(&t));
    } else {
        detected.version = jar
            .as_deref()
            .and_then(|j| jar_version(&root.join(j)).or_else(|| mc_version_in(j)))
            .or_else(|| versions_dir(&root));
    }
    if kind == Kind::Spigot {
        detected
            .notes
            .push("Spigot servers run on Paper here: it takes the same plugins.".into());
    }
    detected.jar = jar;
    Some(detected)
}

fn read(path: &Path) -> Option<String> {
    // Config files are small; never read a big file by mistake.
    let meta = std::fs::metadata(path).ok()?;
    (meta.len() < 1024 * 1024).then(|| std::fs::read_to_string(path).ok())?
}

/// A `key=value` line's value.
fn property(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

fn jars_in(root: &Path) -> Vec<String> {
    let mut jars: Vec<String> = std::fs::read_dir(root)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.to_lowercase().ends_with(".jar") && !n.contains("installer"))
                .collect()
        })
        .unwrap_or_default();
    jars.sort();
    jars
}

fn biggest(root: &Path, jars: &[String]) -> Option<String> {
    jars.iter()
        .max_by_key(|j| {
            std::fs::metadata(root.join(j))
                .map(|m| m.len())
                .unwrap_or(0)
        })
        .cloned()
}

/// The texts of the start scripts people (and Pterodactyl's eggs) leave next to a server.
fn start_scripts(root: &Path) -> impl Iterator<Item = String> + '_ {
    [
        "user_jvm_args.txt",
        "start.sh",
        "run.sh",
        "launch.sh",
        "start.command",
        "start.bat",
        "run.bat",
        "start.cmd",
    ]
    .into_iter()
    .filter_map(|name| read(&root.join(name)))
}

/// The jar a start script runs (`-jar paper.jar`), if it's one of `jars`.
fn jar_in_script(text: &str, jars: &[String]) -> Option<String> {
    let mut words = text.split_whitespace();
    while let Some(word) = words.next() {
        if word == "-jar" {
            let jar = words.next()?.trim_matches(['"', '\'']);
            return jars.iter().find(|j| *j == jar).cloned();
        }
    }
    None
}

/// The largest `-Xmx` in a script, in MB.
fn xmx_mb(text: &str) -> Option<u32> {
    text.split_whitespace()
        .filter_map(|word| {
            let value = word.trim_matches(['"', '\'']).strip_prefix("-Xmx")?;
            let unit = value.chars().last()?.to_ascii_lowercase();
            let number: u32 = value[..value.len() - 1].parse().ok()?;
            match unit {
                'g' => number.checked_mul(1024),
                'm' => Some(number),
                _ => None,
            }
        })
        .max()
}

/// The text between `start` and `end` in `name`.
fn between(name: &str, start: &str, end: &str) -> Option<String> {
    let rest = &name[name.find(start)? + start.len()..];
    Some(rest[..rest.find(end)?].to_string()).filter(|s| !s.is_empty())
}

/// The first Minecraft-looking version in a file name: "paper-1.21.4-232.jar" → 1.21.4.
fn mc_version_in(name: &str) -> Option<String> {
    let re = regex::Regex::new(
        r"(?:^|[-_.])((?:1\.\d+(?:\.\d+)?)|(?:2\d\.\d+(?:\.\d+)?))(?:[-_]|\.jar$)",
    )
    .expect("valid");
    re.captures(name).map(|c| c[1].to_string())
}

fn velocity_version(jar: &str) -> Option<String> {
    let rest = jar.strip_prefix("velocity-")?.strip_suffix(".jar")?;
    // Drop a trailing build number.
    let version = match rest.rsplit_once('-') {
        Some((head, build)) if build.chars().all(|c| c.is_ascii_digit()) => head,
        _ => rest,
    };
    Some(version.to_string()).filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
}

fn velocity_port(toml_text: &str) -> Option<u16> {
    let bind = toml_text
        .lines()
        .find_map(|l| l.trim().strip_prefix("bind").map(str::trim))?
        .strip_prefix('=')?
        .trim()
        .trim_matches('"');
    bind.rsplit_once(':')?.1.parse().ok()
}

/// The newest subfolder by version order (`libraries/…/forge/<version>`).
fn newest_dir(dir: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_by_key(|n| crate::catalog::providers::version_key(n));
    names.pop()
}

/// Paper and Vanilla (1.18+) unpack the game into `versions/<version>/`.
fn versions_dir(root: &Path) -> Option<String> {
    newest_dir(&root.join("versions")).filter(|v| mc_version_in(&format!("-{v}-")).is_some())
}

/// Opens a jar and reads a small file in it.
fn jar_file(jar: &Path, name: &str) -> Option<String> {
    let file = std::fs::File::open(jar).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let entry = zip.by_name(name).ok()?;
    let mut text = String::new();
    entry.take(256 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

/// The game version from a server jar's `version.json` (Vanilla and Paper have one).
fn jar_version(jar: &Path) -> Option<String> {
    let text = jar_file(jar, "version.json")?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    json.get("id")
        .or_else(|| json.get("name"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// The jar's `Main-Class`.
fn main_class(jar: &Path) -> Option<String> {
    let text = jar_file(jar, "META-INF/MANIFEST.MF")?;
    text.lines()
        .find_map(|l| l.strip_prefix("Main-Class:"))
        .map(|c| c.trim().to_string())
}

/// The Java a Minecraft version needs: 8 before 1.17, 16, 17 from 1.18, 21 from
/// 1.20.5, 25 for the year-numbered versions.
pub fn java_for(mc: &str) -> u32 {
    let key = crate::catalog::providers::version_key(mc);
    match (
        key.first().copied(),
        key.get(1).copied(),
        key.get(2).copied(),
    ) {
        (Some(major), _, _) if major >= 26 => 25,
        (Some(1), Some(minor), patch) => match minor {
            0..=16 => 8,
            17 => 16,
            18..=19 => 17,
            20 if patch.unwrap_or(0) < 5 => 17,
            _ => 21,
        },
        _ => 21,
    }
}

#[cfg(test)]
mod tests;

/// A game other than Minecraft, by its files: a Steam game by SteamCMD's manifest
/// (matched to the library egg with that app), Terraria, tModLoader, tShock and
/// Factorio by their programs. Its library egg id and name.
fn other_game(root: &Path) -> Option<(String, String)> {
    let has = |rel: &str| root.join(rel).exists();
    let id = if has("ServerPlugins/TShockAPI.dll")
        || has("TShock.Server")
        || has("TShock.Server.dll")
    {
        Some("standalone/tshock".to_string())
    } else if has("tModLoader.dll") || has("tModLoaderServer") || has("start-tModLoaderServer.sh") {
        Some("standalone/tmodloader".to_string())
    } else if has("TerrariaServer.exe") || has("TerrariaServer.bin.x86_64") || has("TerrariaServer")
    {
        Some("standalone/terraria".to_string())
    } else if has("bin/x64/factorio") || has("bin/x64/factorio.exe") {
        Some("standalone/factorio".to_string())
    } else {
        steam_app(root)
            .and_then(crate::catalog::library::by_steam_app)
            .map(str::to_string)
    }?;
    let name = crate::catalog::library::entry(&id)?.name.clone();
    Some((id, name))
}

/// The Steam app a folder holds, from SteamCMD's `steamapps/appmanifest_<id>.acf`.
fn steam_app(root: &Path) -> Option<u32> {
    std::fs::read_dir(root.join("steamapps"))
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("appmanifest_")?
                .strip_suffix(".acf")?
                .parse()
                .ok()
        })
        // Steamworks SDK Redist (1007) rides along with many games.
        .find(|id| *id != 1007)
}

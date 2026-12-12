//! The crash rules: what to look for in the logs, and what to say when it's found.
//!
//! [`RULES`] is checked in order; the first rule with a matching line wins. To add
//! one, add an entry with its patterns (regexes, checked line by line) and a `say`
//! function that turns the matching line into a [`Diagnosis`].

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::catalog::recipe::AddonKind;

use super::{Diagnosis, Evidence, Fix};

/// One kind of problem.
struct Rule {
    /// Regexes, any of which marks the problem.
    patterns: &'static [&'static str],
    /// What to say, given the evidence and the matching line's captures. `None` lets
    /// the next rule try.
    say: fn(&Evidence, &Captures) -> Option<Diagnosis>,
}

const RULES: &[Rule] = &[
    Rule {
        patterns: &[r"(?i)you need to agree to the eula"],
        say: eula,
    },
    Rule {
        patterns: &[
            r"(?i)port (\d+) is already in use",
            r"(?i)failed to bind to port",
            r"(?i)address already in use",
            r"(?i)only one usage of each socket address",
        ],
        say: port_in_use,
    },
    Rule {
        patterns: &[
            r"Docker is installed but not running",
            r"runs in Docker, which isn't installed",
            r"(?i)cannot connect to the docker daemon",
        ],
        say: docker_not_running,
    },
    Rule {
        patterns: &[
            r"(?i)exec format error",
            r"(?i)no matching manifest for",
            r"(?i)image's platform .* does not match",
        ],
        say: wrong_cpu,
    },
    Rule {
        patterns: &[
            r"couldn't download (\S+): ",
            r"(?i)pull access denied",
            r"(?i)manifest (?:for \S+ )?(?:not found|unknown)",
        ],
        say: image_pull,
    },
    Rule {
        // SteamCMD's 0x202: not enough room for the game.
        patterns: &[
            r"(?i)no space left on device",
            r"(?i)not enough (?:free )?disk space",
            r"state is 0x202",
        ],
        say: disk_full,
    },
    Rule {
        patterns: &[
            r"(?i)no subscription",
            r"(?i)Invalid Password",
            r"(?i)Login Failure",
        ],
        say: steam_needs_account,
    },
    Rule {
        // "Error! App '896660' state is 0x602 after update job." and the like.
        patterns: &[
            r"Error! App '(\d+)' state is (0x[0-9a-fA-F]+)",
            r"(?i)ERROR! Failed to install app '(\d+)' \(([^)]+)\)",
            r"SteamCMD didn't finish installing",
        ],
        say: steamcmd_failed,
    },
    Rule {
        patterns: &[r"error while loading shared libraries: (\S+?):"],
        say: missing_library,
    },
    Rule {
        patterns: &[
            r"class file version (\d+)",
            r"(?i)requires (?:version )?(\d+) or (?:later|above) of '?java",
            r"(?i)requires (?:at least )?java (\d+)",
            r"(?i)only supports java (\d+)",
        ],
        say: wrong_java,
    },
    Rule {
        // Java refused to start with this memory setting (too small for the JVM or its
        // flags, or larger than the computer can reserve).
        patterns: &[
            r"(?i)too small (?:initial|maximum) heap",
            r"(?i)initial heap size set to a larger value than the maximum",
            r"(?i)invalid (?:initial|maximum) heap size",
            r"(?i)SurvivorRatio \(\d+\) must be less than",
            r"(?i)could not reserve enough space for (?:the )?(?:object heap|\d+KB object heap)",
        ],
        say: memory_setting,
    },
    Rule {
        patterns: &[
            r"java\.lang\.OutOfMemoryError",
            r"OOMKilled",
            r"(?i)out of memory: killed process",
        ],
        say: out_of_memory,
    },
    Rule {
        // Fabric: "Mod 'Sodium Extra' (sodium-extra) 0.5.4 requires any version of
        // 'Sodium' (sodium), which is missing!"
        patterns: &[
            r"Mod '([^']+)' \(([^)]+)\).*? requires .*? of (?:'([^']+)' \(([^)]+)\)|([\w.-]+)), which is missing",
        ],
        say: fabric_missing,
    },
    Rule {
        // Forge: "Mod ID: 'architectury', Requested by: 'rei', … Actual version: '[MISSING]'"
        patterns: &[r"Mod ID: '([^']+)', Requested by: '([^']+)'.*\[MISSING\]"],
        say: forge_missing,
    },
    Rule {
        // Paper/Spigot: "Unknown/missing dependency plugins: [Vault]. Please download
        // and install these plugins to run 'Essentials'."
        patterns: &[
            r"(?i)unknown/missing dependency plugins: \[([^\]]+)\](?:.*?to run '([^']+)')?",
            r"UnknownDependencyException: (?:Unknown dependency )?([\w.-]+)",
        ],
        say: plugin_missing,
    },
    Rule {
        patterns: &[
            r"Mixin apply for mod ([\w-]+) failed",
            r"\.mixins\.json:\S+ from mod ([\w-]+)",
            r"Mod '[^']+' \(([^)]+)\).*?(?:is incompatible with|but only the wrong version is present)",
            r"Mod '[^']+' \(([^)]+)\).*?which is incompatible",
        ],
        say: incompatible_mod,
    },
    Rule {
        patterns: &[
            r"(?i)(?:exception reading|failed to (?:load|read)|couldn't load|error loading).*level\.dat",
            r"(?i)level\.dat.*(?:corrupt|invalid|unexpected end|eof)",
            r"(?i)failed to (?:load|read) (?:level|world) data",
            r"(?i)(?:world|region file|chunk).* is (?:corrupt|truncated)",
        ],
        say: corrupt_world,
    },
    Rule {
        patterns: &[
            r"AccessDeniedException: (\S+)",
            r"(\S+[/\\][^\s:]*):? \(?[Pp]ermission denied",
            r"(?i)permission denied",
            r"(?i)operation not permitted",
        ],
        say: permission_denied,
    },
    Rule {
        patterns: &[r"exit code 137\b"],
        say: out_of_memory,
    },
];

static COMPILED: LazyLock<Vec<Vec<Regex>>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|r| {
            r.patterns
                .iter()
                .map(|p| Regex::new(p).expect("valid rule pattern"))
                .collect()
        })
        .collect()
});

/// What went wrong, from the evidence. Always says something: when no rule matches,
/// the last error lines.
pub fn analyse(ev: &Evidence) -> Diagnosis {
    let owned = ev.all_lines();
    let lines: Vec<&str> = owned.iter().map(|l| l.as_ref()).collect();
    for (rule, patterns) in RULES.iter().zip(COMPILED.iter()) {
        // The newest matching line is the most relevant.
        for (i, line) in lines.iter().enumerate().rev() {
            let Some(caps) = patterns.iter().find_map(|p| p.captures(line)) else {
                continue;
            };
            if let Some(mut d) = (rule.say)(ev, &caps) {
                if d.details.is_empty() {
                    d.details = around(&lines, i);
                }
                return d;
            }
        }
    }
    fallback(ev, &lines)
}

/// The matching line and a few after it (a stack trace's first frames).
fn around(lines: &[&str], i: usize) -> Vec<String> {
    let start = i.saturating_sub(2);
    lines[start..lines.len().min(i + 6)]
        .iter()
        .map(|l| l.to_string())
        .collect()
}

fn diag(title: impl Into<String>, explanation: impl Into<String>, fix: Option<Fix>) -> Diagnosis {
    Diagnosis {
        title: title.into(),
        explanation: explanation.into(),
        fix,
        details: Vec::new(),
        log_tail: Vec::new(),
    }
}

fn eula(ev: &Evidence, _: &Captures) -> Option<Diagnosis> {
    Some(diag(
        "The EULA isn't accepted",
        "Minecraft won't start until you accept its EULA (aka.ms/MinecraftEULA).",
        ev.eula.then_some(Fix::AcceptEula),
    ))
}

fn port_in_use(ev: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let port = caps
        .get(1)
        .and_then(|m| m.as_str().parse().ok())
        .or(ev.port);
    let which = port.map_or("Its port".to_string(), |p| format!("Port {p}"));
    Some(diag(
        "Its port is taken",
        format!(
            "{which} is already used by another program, maybe another server. \
             Pick a free port, or stop the other program."
        ),
        port.map(|port| Fix::PickFreePort { port }),
    ))
}

fn docker_not_running(_: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let line = caps.get(0)?.as_str();
    let installed = !line.contains("isn't installed");
    Some(diag(
        if installed {
            "Docker isn't running"
        } else {
            "Docker isn't installed"
        },
        if installed {
            "This server runs in Docker, and Docker isn't running. Open Docker (or OrbStack), \
             wait until it has started, and try again."
        } else {
            "This server runs in Docker, which isn't installed. Install Docker Desktop or \
             OrbStack, open it, and try again."
        },
        None,
    ))
}

fn wrong_cpu(_: &Evidence, _: &Captures) -> Option<Diagnosis> {
    Some(diag(
        "Built for a different CPU",
        "This server's program or image is built for another kind of processor (Intel vs \
         ARM) and can't run on this computer.",
        None,
    ))
}

fn image_pull(_: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let image = caps.get(1).map(|m| format!(" ({})", m.as_str()));
    Some(diag(
        "Couldn't download its image",
        format!(
            "Docker couldn't download the server's image{}. Check your internet connection \
             and that Docker is signed in if the image is private, then try again.",
            image.unwrap_or_default()
        ),
        None,
    ))
}

fn wrong_java(ev: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let line = caps.get(0)?.as_str();
    let n: u32 = caps.get(1)?.as_str().parse().ok()?;
    // "class file version 65" is Java 21; the other patterns name Java itself.
    let major = if line.starts_with("class file") {
        crate::runtime::supervisor::needed_java(&format!("UnsupportedClassVersionError {line}"))?
    } else {
        n
    };
    if !(8..=25).contains(&major) {
        return None;
    }
    Some(diag(
        format!("It needs Java {major}"),
        format!(
            "This version of the server needs Java {major}, but it was started with another \
             one. Raptr can download Java {major} and use it."
        ),
        ev.java.then_some(Fix::UseJava { major }),
    ))
}

fn memory_setting(ev: &Evidence, _: &Captures) -> Option<Diagnosis> {
    // A sensible size for a Java game server, capped by what the computer has.
    let target = ev
        .machine_mb
        .map_or(2048, |total| (total / 4).clamp(1024, 4096) / 512 * 512);
    let current = ev.memory_mb;
    let too_small = current.is_none_or(|mb| mb < target);
    let explanation = match current {
        Some(mb) if too_small => format!(
            "Java couldn't start with only {} of memory. Give it {}.",
            human_mb(mb),
            human_mb(target)
        ),
        Some(mb) => format!(
            "Java couldn't reserve {} of memory on this computer. Give it {}.",
            human_mb(mb),
            human_mb(target)
        ),
        None => "Java couldn't start with this memory setting.".to_string(),
    };
    let fix = current
        .filter(|mb| *mb != target)
        .map(|mb| Fix::RaiseMemory {
            mb: target,
            more_mb: target.saturating_sub(mb),
        });
    Some(diag("Its memory setting doesn't work", explanation, fix))
}

fn out_of_memory(ev: &Evidence, _: &Captures) -> Option<Diagnosis> {
    let Some(current) = ev.memory_mb else {
        return Some(diag(
            "It ran out of memory",
            "The server used all the memory it was allowed and stopped.",
            None,
        ));
    };
    let step = if current < 4096 { 1024 } else { 2048 };
    let mb = current + step;
    let fits = ev.machine_mb.is_none_or(|total| mb + 1024 <= total);
    let gb = step / 1024;
    Some(if fits {
        diag(
            "It ran out of memory",
            format!(
                "The server used all of its {} and stopped. Give it {gb} GB more.",
                human_mb(current)
            ),
            Some(Fix::RaiseMemory { mb, more_mb: step }),
        )
    } else {
        diag(
            "It ran out of memory",
            format!(
                "The server used all of its {} and this computer has no more to spare. {}",
                human_mb(current),
                if ev.eula || !ev.kinds.is_empty() {
                    "Remove some mods or plugins, or lower the view distance."
                } else {
                    "Stop another server first, or play with fewer players or a smaller world."
                }
            ),
            None,
        )
    })
}

fn disk_full(_: &Evidence, _: &Captures) -> Option<Diagnosis> {
    Some(diag(
        "The disk is full",
        "There wasn't room on the disk for the server's files. Free some space (old \
         backups, other servers), then start or reinstall it again.",
        None,
    ))
}

fn steam_needs_account(_: &Evidence, _: &Captures) -> Option<Diagnosis> {
    Some(diag(
        "Steam won't hand it out anonymously",
        "This game's server can only be downloaded by a Steam account that owns the game, \
         and Raptr signs in to Steam anonymously. Use a game whose server is free to \
         download, or install its files by hand into the server's folder.",
        None,
    ))
}

fn steamcmd_failed(_: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let code = caps.get(2).map(|m| m.as_str().to_string());
    let why = match code.as_deref() {
        Some("0x602" | "0x402" | "0x6") => {
            "it lost its connection to Steam partway through. Check the internet connection, \
             then reinstall."
                .to_string()
        }
        Some("0x206") => "Steam's servers are busy. Wait a little, then reinstall.".to_string(),
        Some(code) if code.starts_with("0x") => {
            format!("SteamCMD stopped with state {code}. Reinstall to try again.")
        }
        Some(reason) => format!("SteamCMD said \"{reason}\". Reinstall to try again."),
        None => "SteamCMD stopped before it was done. Reinstall to try again.".to_string(),
    };
    Some(diag(
        "Steam couldn't install the game",
        format!("The download didn't finish: {why}"),
        None,
    ))
}

fn missing_library(_: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let lib = caps.get(1).map_or("a library", |m| m.as_str());
    Some(diag(
        "A system library is missing",
        format!(
            "The server needs {lib}, which isn't on this computer (or in its container \
             image). Run it in a container if it can, or install the package that has \
             {lib}."
        ),
        None,
    ))
}

fn human_mb(mb: u32) -> String {
    if mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

/// The Modrinth slug most likely to be this mod or plugin id.
fn slug_for(id: &str) -> String {
    match id.to_lowercase().as_str() {
        "fabric" => "fabric-api".into(),
        other => other.replace([' ', '_'], "-"),
    }
}

fn missing(
    ev: &Evidence,
    kind: AddonKind,
    needed_by: &str,
    missing_name: &str,
    missing_id: &str,
) -> Option<Diagnosis> {
    // Not something to install: the game or the loader itself.
    if matches!(
        missing_id.to_lowercase().as_str(),
        "minecraft" | "java" | "fabricloader" | "forge" | "neoforge"
    ) {
        return None;
    }
    let fix = ev.kinds.contains(&kind).then(|| Fix::InstallAddon {
        kind,
        project: slug_for(missing_id),
        name: missing_name.to_string(),
    });
    Some(diag(
        format!("{needed_by} needs {missing_name}"),
        format!(
            "The {} {needed_by} needs {missing_name}, which isn't installed. Install it, \
             or remove {needed_by}.",
            kind.singular()
        ),
        fix,
    ))
}

fn fabric_missing(ev: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let needed_by = caps.get(1)?.as_str();
    let (name, id) = match (caps.get(3), caps.get(4), caps.get(5)) {
        (Some(name), Some(id), _) => (name.as_str(), id.as_str()),
        (_, _, Some(id)) => (id.as_str(), id.as_str()),
        _ => return None,
    };
    missing(ev, AddonKind::Mod, needed_by, name, id)
}

fn forge_missing(ev: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let id = caps.get(1)?.as_str();
    missing(ev, AddonKind::Mod, caps.get(2)?.as_str(), id, id)
}

fn plugin_missing(ev: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let first = caps.get(1)?.as_str().split(',').next()?.trim();
    let needed_by = caps.get(2).map_or("A plugin", |m| m.as_str());
    let mut d = missing(ev, AddonKind::Plugin, needed_by, first, first)?;
    if caps.get(2).is_none() {
        d.title = format!("A plugin needs {first}");
        d.explanation = format!(
            "A plugin needs {first}, which isn't installed. Install it, or remove the \
             plugin that needs it."
        );
    }
    Some(d)
}

fn incompatible_mod(ev: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let id = caps.get(1)?.as_str();
    if matches!(id, "minecraft" | "java" | "fabricloader") {
        return None;
    }
    let file = ev.addon_file(AddonKind::Mod, id);
    Some(diag(
        format!("The mod {id} doesn't work here"),
        format!(
            "The mod {id} isn't compatible with this version of the game or with another \
             mod. Turn it off (or update it) and start again."
        ),
        file.map(|file| Fix::DisableAddon {
            kind: AddonKind::Mod,
            file,
        }),
    ))
}

fn corrupt_world(ev: &Evidence, _: &Captures) -> Option<Diagnosis> {
    Some(diag(
        "The world looks damaged",
        match &ev.latest_backup {
            Some(_) => {
                "The server couldn't read its world files. Restoring the latest backup \
                        usually fixes this (your current files are backed up first)."
            }
            None => {
                "The server couldn't read its world files, and there's no backup to \
                     restore. A world editor like MCA Selector may be able to repair it."
            }
        },
        ev.latest_backup
            .clone()
            .map(|name| Fix::RestoreBackup { name }),
    ))
}

fn permission_denied(_: &Evidence, caps: &Captures) -> Option<Diagnosis> {
    let path = caps
        .get(1)
        .map(|m| m.as_str().trim_end_matches(':'))
        .filter(|p| p.contains(['/', '\\', '.']));
    Some(diag(
        "It isn't allowed to use its files",
        match path {
            Some(p) => format!(
                "The server couldn't open {p}: permission denied. Make sure your user owns \
                 the server's folder (and that no other program has the file locked)."
            ),
            None => "The server was denied access to a file. Make sure your user owns the \
                     server's folder (and that no other program has it locked)."
                .to_string(),
        },
        None,
    ))
}

fn fallback(ev: &Evidence, lines: &[&str]) -> Diagnosis {
    static ERRORS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)error|exception|fatal|caused by|failed|couldn't").expect("valid")
    });
    let mut details: Vec<String> = lines
        .iter()
        .rev()
        .filter(|l| ERRORS.is_match(l))
        .take(8)
        .map(|l| l.to_string())
        .collect();
    details.reverse();
    if details.is_empty() {
        details = lines[lines.len().saturating_sub(8)..]
            .iter()
            .map(|l| l.to_string())
            .collect();
    }
    let (title, plain) = if ev.install {
        ("The install failed", "The install stopped with an error.")
    } else {
        (
            "It stopped unexpectedly",
            "The server stopped with an error.",
        )
    };
    diag(
        title,
        match &ev.error {
            Some(e) => e.clone(),
            None => format!("{plain} The last error lines are in the details."),
        },
        None,
    )
    .with_details(details)
}

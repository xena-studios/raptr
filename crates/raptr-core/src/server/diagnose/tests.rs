use super::*;

/// Evidence from a log, for a Minecraft-like server with sensible settings.
fn ev(log: &str) -> Evidence {
    Evidence {
        lines: log.lines().map(str::to_string).collect(),
        memory_mb: Some(2048),
        machine_mb: Some(16384),
        port: Some(25565),
        eula: true,
        java: true,
        kinds: vec![AddonKind::Mod, AddonKind::Plugin],
        addons: vec![
            (AddonKind::Mod, "sodium-fabric-0.5.8+mc1.20.4.jar".into()),
            (
                AddonKind::Mod,
                "Xaeros_Minimap_24.0.3_Fabric_1.20.4.jar".into(),
            ),
        ],
        latest_backup: Some("2026-12-06_21-30-05".into()),
        ..Evidence::default()
    }
}

#[test]
fn out_of_memory_offers_more() {
    let log = "\
[12:01:44] [Server thread/INFO]: Preparing spawn area: 83%
Exception in thread \"Server thread\" java.lang.OutOfMemoryError: Java heap space
\tat java.base/java.util.Arrays.copyOf(Arrays.java:3537)
\tat net.minecraft.world.level.chunk.storage.RegionFile.write(RegionFile.java:212)";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "It ran out of memory");
    assert_eq!(
        d.fix,
        Some(Fix::RaiseMemory {
            mb: 3072,
            more_mb: 1024
        })
    );
    assert_eq!(d.fix.unwrap().label(), "Give it 1 GB more");
    assert!(d.details.iter().any(|l| l.contains("OutOfMemoryError")));
}

#[test]
fn exit_137_is_out_of_memory_but_not_past_the_machine() {
    let mut e = ev("[12:00:00] [Server thread/INFO]: Done (4.2s)!");
    e.exit_code = Some(137);
    e.memory_mb = Some(8192);
    assert_eq!(
        analyse(&e).fix,
        Some(Fix::RaiseMemory {
            mb: 10240,
            more_mb: 2048
        })
    );
    e.machine_mb = Some(8192);
    let d = analyse(&e);
    assert_eq!(d.title, "It ran out of memory");
    assert_eq!(d.fix, None);
}

#[test]
fn wrong_java_from_class_version_and_from_fabric() {
    let log = "\
Error: LinkageError occurred while loading main class io.papermc.paperclip.Main
\tjava.lang.UnsupportedClassVersionError: io/papermc/paperclip/Main has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "It needs Java 21");
    assert_eq!(d.fix, Some(Fix::UseJava { major: 21 }));

    let fabric = "\
[main/ERROR]: Incompatible mods found!
net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!
 - Mod 'Minecraft' (minecraft) 1.20.5 requires version 21 or later of 'Java' (java), but only the wrong version is present: 17!";
    assert_eq!(analyse(&ev(fabric)).fix, Some(Fix::UseJava { major: 21 }));
}

#[test]
fn fabric_missing_dependency_names_both() {
    let log = "\
[main/INFO]: Loading Minecraft 1.20.4 with Fabric Loader 0.15.7
[main/ERROR]: Incompatible mods found!
net.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!
A potential solution has been determined:
\t - Install fabric-api, any version.
Unmet dependency listing:
\t - Mod 'Sodium Extra' (sodium-extra) 0.5.4+mc1.20.4-build.116 requires any version of 'Fabric API' (fabric-api), which is missing!";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "Sodium Extra needs Fabric API");
    assert_eq!(
        d.fix,
        Some(Fix::InstallAddon {
            kind: AddonKind::Mod,
            project: "fabric-api".into(),
            name: "Fabric API".into()
        })
    );
}

#[test]
fn forge_missing_dependency() {
    let log = "\
[main/ERROR] [net.minecraftforge.fml.loading.ModSorter/LOADING]: Missing or unsupported mandatory dependencies:
\tMod ID: 'architectury', Requested by: 'roughlyenoughitems', Expected range: '[9.1.12,)', Actual version: '[MISSING]'";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "roughlyenoughitems needs architectury");
    assert!(
        matches!(d.fix, Some(Fix::InstallAddon { ref project, .. }) if project == "architectury")
    );
}

#[test]
fn paper_missing_plugin_dependency() {
    let log = "\
[12:00:01 ERROR]: [DirectoryProviderSource] Error loading plugin: Could not load plugin 'EssentialsChat'
org.bukkit.plugin.UnknownDependencyException: Unknown/missing dependency plugins: [Essentials]. Please download and install these plugins to run 'EssentialsChat'.";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "EssentialsChat needs Essentials");
    assert!(matches!(
        d.fix,
        Some(Fix::InstallAddon { kind: AddonKind::Plugin, ref project, .. }) if project == "essentials"
    ));
    // A server without plugins gets the explanation but no button.
    let mut e = ev(log);
    e.kinds.clear();
    assert_eq!(analyse(&e).fix, None);
}

#[test]
fn mixin_failure_offers_to_turn_the_mod_off() {
    let log = "\
[main/ERROR]: Mixin apply for mod sodium failed sodium.mixins.json:core.MinecraftClientMixin from mod sodium -> net.minecraft.class_310: org.spongepowered.asm.mixin.injection.throwables.InvalidInjectionException Critical injection failure
org.spongepowered.asm.mixin.transformer.throwables.MixinTransformerError: An unexpected critical error was encountered";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "The mod sodium doesn't work here");
    assert_eq!(
        d.fix,
        Some(Fix::DisableAddon {
            kind: AddonKind::Mod,
            file: "sodium-fabric-0.5.8+mc1.20.4.jar".into()
        })
    );
}

#[test]
fn port_in_use_from_minecraft_and_from_raptr() {
    let log = "\
[12:00:00] [Server thread/INFO]: Starting Minecraft server on *:25565
[12:00:00] [Server thread/WARN]: **** FAILED TO BIND TO PORT!
[12:00:00] [Server thread/WARN]: The exception was: java.net.BindException: Address already in use";
    let d = analyse(&ev(log));
    assert_eq!(d.fix, Some(Fix::PickFreePort { port: 25565 }));

    let mut e = ev("");
    e.error = Some(
        "Port 25570 is already in use by another program (maybe another server). Stop that \
         program, or change this server's port in Settings."
            .into(),
    );
    assert_eq!(analyse(&e).fix, Some(Fix::PickFreePort { port: 25570 }));
}

#[test]
fn eula_not_accepted() {
    let log = "\
[12:00:00] [ServerMain/WARN]: Failed to load eula.txt
[12:00:00] [ServerMain/INFO]: You need to agree to the EULA in order to run the server. Go to eula.txt for more info.";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "The EULA isn't accepted");
    assert_eq!(d.fix, Some(Fix::AcceptEula));
}

#[test]
fn corrupt_world_suggests_the_latest_backup() {
    let log = "\
[12:00:00] [Server thread/ERROR]: Exception reading ./world/level.dat
java.util.zip.ZipException: invalid distance too far back
\tat java.base/java.util.zip.InflaterInputStream.read(InflaterInputStream.java:165)";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "The world looks damaged");
    assert_eq!(
        d.fix,
        Some(Fix::RestoreBackup {
            name: "2026-12-06_21-30-05".into()
        })
    );
    let mut e = ev(log);
    e.latest_backup = None;
    assert_eq!(analyse(&e).fix, None);
}

#[test]
fn docker_problems_are_explained() {
    let mut e = ev("");
    e.install = true;
    e.error = Some(
        "Docker is installed but not running. Open Docker Desktop and try again once it has \
         started."
            .into(),
    );
    assert_eq!(analyse(&e).title, "Docker isn't running");

    e.error = Some(
        "couldn't download ghcr.io/pterodactyl/yolks:java_21: Docker responded with status \
         code 500: Get \"https://ghcr.io/v2/\": dial tcp: lookup ghcr.io: no such host"
            .into(),
    );
    let d = analyse(&e);
    assert_eq!(d.title, "Couldn't download its image");
    assert!(d.explanation.contains("ghcr.io/pterodactyl/yolks:java_21"));

    let log = "exec /entrypoint.sh: exec format error";
    assert_eq!(analyse(&ev(log)).title, "Built for a different CPU");
}

#[test]
fn permission_denied_names_the_file() {
    let log = "\
[12:00:00] [Server thread/ERROR]: Failed to check session lock for world located at ./world
java.nio.file.AccessDeniedException: ./world/session.lock
\tat java.base/sun.nio.fs.UnixException.translateToIOException(UnixException.java:90)";
    let d = analyse(&ev(log));
    assert_eq!(d.title, "It isn't allowed to use its files");
    assert!(d.explanation.contains("./world/session.lock"));

    let shell = "./bedrock_server: line 1: ./bedrock_server: Permission denied";
    assert_eq!(
        analyse(&ev(shell)).title,
        "It isn't allowed to use its files"
    );
}

#[test]
fn unknown_crashes_show_the_last_error_lines() {
    let log = "\
[12:00:00] [Server thread/INFO]: Loading properties
[12:00:01] [Server thread/ERROR]: Encountered an unexpected exception
java.lang.IllegalStateException: Something nobody has seen before
[12:00:01] [Server thread/INFO]: Stopping server";
    let mut e = ev(log);
    e.error = Some("The server stopped unexpectedly (exit code 1).".into());
    e.exit_code = Some(1);
    let d = analyse(&e);
    assert_eq!(d.title, "It stopped unexpectedly");
    assert_eq!(d.fix, None);
    assert!(
        d.details
            .iter()
            .any(|l| l.contains("IllegalStateException"))
    );
    assert!(d.explanation.contains("exit code 1"));
}

#[test]
fn crash_reports_count_too() {
    let mut e = ev("[12:00:00] [Server thread/INFO]: Stopping server");
    e.files = "\
---- Minecraft Crash Report ----
// Who set us up the TNT?

Description: Exception in server tick loop

java.lang.OutOfMemoryError: Java heap space"
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(analyse(&e).title, "It ran out of memory");
}

#[test]
fn the_prompt_has_the_diagnosis_and_the_log() {
    let mut d = analyse(&ev("java.lang.OutOfMemoryError: Java heap space"));
    d.log_tail = vec!["line one".into(), "line two".into()];
    let prompt = d.ai_prompt("Friends SMP");
    assert!(prompt.contains("\"Friends SMP\""));
    assert!(prompt.contains("It ran out of memory"));
    assert!(prompt.contains("Give it 1 GB more"));
    assert!(prompt.ends_with("line one\nline two\n"));
}

#[test]
fn reads_only_the_end_of_a_big_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("latest.log");
    let mut text = String::new();
    while text.len() < 2 * MAX_FILE_BYTES as usize {
        text.push_str("[12:00:00] [Server thread/INFO]: filler line\n");
    }
    text.push_str("the end\n");
    std::fs::write(&path, &text).unwrap();
    let read = read_bounded(&path, true).unwrap();
    assert!(read.len() <= MAX_FILE_BYTES as usize);
    assert!(read.starts_with("[12:00:00]"));
    assert!(read.ends_with("the end\n"));
    assert!(fresh(&path).is_some());
}

#[test]
fn the_tail_is_kept_per_run() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(crate::storage::paths::Paths::at(dir.path().to_path_buf())).unwrap();
    let say = |n: usize| {
        core.inner.emit(Event::Console {
            id: "s".into(),
            line: crate::ConsoleLine {
                source: crate::LineSource::Stdout,
                text: format!("line {n}"),
            },
        })
    };
    for n in 0..TAIL_LINES + 10 {
        say(n);
    }
    {
        let recent = core.inner.recent.lock().unwrap();
        let lines = &recent["s"].lines;
        assert_eq!(lines.len(), TAIL_LINES);
        assert_eq!(lines.front().unwrap(), "line 10");
    }
    core.inner.clear_diagnosis("s");
    assert!(core.inner.recent.lock().unwrap()["s"].lines.is_empty());
}

#[test]
fn a_crash_gets_one_diagnosis_until_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::storage::paths::Paths::at(dir.path().to_path_buf());
    let config = crate::ServerConfig {
        extra: Default::default(),
        id: "s".into(),
        name: "S".into(),
        recipe: "missing".into(),
        ..toml::from_str("name = 'S'\nrecipe = 'missing'").unwrap()
    };
    crate::storage::store::save(&paths, &config).unwrap();
    let core = Core::new(paths).unwrap();
    core.inner.say("s", "Starting S…".into());
    core.inner.set_state(
        "s",
        ServerState::Crashed,
        Some("Port 25570 is already in use by another program.".into()),
    );
    core.inner.diagnose("s", None);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let diagnosis = loop {
        if let Some(d) = core.server("s").unwrap().diagnosis {
            break d;
        }
        assert!(std::time::Instant::now() < deadline, "no diagnosis");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(diagnosis.fix, Some(Fix::PickFreePort { port: 25570 }));
    assert_eq!(diagnosis.log_tail, vec!["Starting S…".to_string()]);
    core.inner.clear_diagnosis("s");
    assert!(core.server("s").unwrap().diagnosis.is_none());
}

#[test]
fn a_memory_setting_java_rejects_is_explained() {
    let log = "\
Starting QA Survival…
SurvivorRatio (32) must be less than or equal to ergonomic SurvivorRatio maximum (5)
Error: Could not create the Java Virtual Machine.
Error: A fatal exception has occurred. Program will exit.";
    let mut e = ev(log);
    e.memory_mb = Some(40);
    let d = analyse(&e);
    assert_eq!(d.title, "Its memory setting doesn't work");
    assert_eq!(
        d.fix,
        Some(Fix::RaiseMemory {
            mb: 4096,
            more_mb: 4056
        })
    );
    assert_eq!(d.fix.unwrap().label(), "Use 4 GB");
    e.memory_mb = Some(4096);
    assert_eq!(
        analyse(&ev("Invalid maximum heap size: -Xmx99999999M")).title,
        "Its memory setting doesn't work"
    );
}

#[test]
fn steam_and_system_problems_are_explained() {
    let steam = |log: &str| {
        analyse(&Evidence {
            lines: log.lines().map(str::to_string).collect(),
            install: true,
            ..Evidence::default()
        })
    };
    assert_eq!(
        steam("Error! App '896660' state is 0x202 after update job.").title,
        "The disk is full"
    );
    let d = steam("Error! App '896660' state is 0x602 after update job.");
    assert_eq!(d.title, "Steam couldn't install the game");
    assert!(
        d.explanation.contains("lost its connection"),
        "{}",
        d.explanation
    );
    assert_eq!(
        steam("ERROR! Failed to install app '376030' (No subscription)").title,
        "Steam won't hand it out anonymously"
    );
    let d = steam(
        "./RustDedicated: error while loading shared libraries: libgdiplus.so: cannot open shared object file",
    );
    assert_eq!(d.title, "A system library is missing");
    assert!(d.explanation.contains("libgdiplus.so"));
    assert_eq!(
        steam("write failed: No space left on device").title,
        "The disk is full"
    );
}

#[test]
fn memory_advice_fits_the_game() {
    let d = analyse(&Evidence {
        lines: vec!["OOMKilled".into()],
        memory_mb: Some(8192),
        machine_mb: Some(8192),
        ..Evidence::default()
    });
    assert!(
        !d.explanation.contains("view distance"),
        "{}",
        d.explanation
    );
    assert!(d.explanation.contains("fewer players"), "{}", d.explanation);
}

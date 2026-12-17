//! Runs one server process: prepare, spawn, console in and out, readiness, and exit.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, broadcast, mpsc};

use crate::catalog::recipe::{Recipe, RuntimeKind, StopSignal, TemplateContext};
use crate::databases::servers::Prepared;
use crate::model::BackendKind;
use crate::runtime::backend::{Backend, Launch};
use crate::server::{Inner, ensure_java};
use crate::storage::files;
use crate::{ConsoleLine, Error, Event, LineSource, Result, ServerConfig, ServerState};

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Written while a server runs, so a crash of Raptr itself can be noticed.
const PID_FILE: &str = "raptr.pid";

/// The running process, as the rest of the core sees it.
#[derive(Clone)]
pub(crate) struct ProcessHandle {
    /// Lines to type into the console.
    pub stdin: mpsc::UnboundedSender<String>,
    pub kill: Arc<Notify>,
    /// Sends the recipe's stop signal (for servers whose stop is `^C`, `^SIGTERM`, …).
    pub signal: Arc<Notify>,
    /// Tells this run apart from the next one, so a late stop timeout can't kill it.
    pub generation: u64,
    pub pid: Option<u32>,
    /// Set on the Docker backend: where to read stats from.
    pub container: Option<(bollard::Docker, String)>,
    /// Every console line, for code that waits for one (backups wait for "Saved the game").
    pub lines: broadcast::Sender<String>,
}

/// Starts the server and supervises it until it exits. The caller has already moved it
/// to `Starting`. Without `databases`, its linked databases are left out of this start.
pub(crate) async fn run(inner: Arc<Inner>, id: String, databases: bool) {
    if let Err(e) = run_inner(&inner, &id, databases).await {
        inner.attach_process(&id, None);
        inner.say(&id, format!("Couldn't start: {e}"));
        inner.set_state(&id, ServerState::Crashed, Some(e.to_string()));
        inner.diagnose(&id, None);
    }
    if databases {
        crate::databases::servers::release_all(&inner, &id);
    }
}

/// The environment a server gets: its variables plus what Pterodactyl images expect.
pub(crate) fn server_env(recipe: &Recipe, config: &ServerConfig) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = config
        .values
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if let Some(memory) = config.values.get("MEMORY") {
        env.push(("SERVER_MEMORY".into(), memory.clone()));
    }
    if let Some(port) = recipe.main_port(&config.values) {
        env.push(("SERVER_PORT".into(), port.to_string()));
    }
    if recipe.egg.is_some() {
        env.push(("STARTUP".into(), recipe.startup.command.clone()));
    }
    env
}

/// The Docker image for a server: the image picked from an egg's list, or the
/// recipe's with `{{java_major}}` filled in.
pub(crate) fn docker_image(
    recipe: &Recipe,
    config: &ServerConfig,
    java_major: Option<u32>,
) -> Result<String> {
    recipe.docker_image(&config.values, java_major)
}

/// Fills in templates and writes config files, returning what to launch.
async fn prepare(
    inner: &Arc<Inner>,
    id: &str,
    config: &ServerConfig,
    recipe: &Recipe,
    dbs: Option<Prepared>,
) -> Result<Launch> {
    let folder = inner.paths.server(id);
    let (templates, dbs) = match dbs {
        Some(p) => (Some(p.templates), Some((p.env, p.networks))),
        None => (None, None),
    };
    let installed = config.installed.clone().unwrap_or_default();
    let java = match (recipe.runtime, config.backend) {
        (RuntimeKind::Java, BackendKind::Native) => Some(
            ensure_java(inner, id, installed.java_major.unwrap_or(21))
                .await?
                .to_string_lossy()
                .into_owned(),
        ),
        // Java images have it on the PATH.
        (RuntimeKind::Java, BackendKind::Docker) => Some("java".to_string()),
        (RuntimeKind::None, _) => None,
    };
    // Java's heap, when it's set apart from the memory, and extra flags.
    let tuning = config.java.clone().unwrap_or_default();
    let mut values = config.values.clone();
    if let Some(heap) = tuning.heap_mb {
        values.insert("MEMORY".into(), heap.to_string());
    }
    let mut jvm_flags = installed.jvm_flags.clone();
    jvm_flags.extend(tuning.flags.iter().cloned());
    let ctx = TemplateContext {
        values: &values,
        java: java.as_deref(),
        java_major: installed.java_major,
        jvm_flags: &jvm_flags,
        // Inside a container it's always Linux.
        args_file: installed.args_dir.as_ref().map(|dir| {
            let file = if cfg!(windows) && config.backend == BackendKind::Native {
                "win_args.txt"
            } else {
                "unix_args.txt"
            };
            format!("{dir}/{file}")
        }),
        server_dir: Some(match config.backend {
            BackendKind::Native => folder.to_string_lossy().into_owned(),
            BackendKind::Docker => crate::runtime::docker::CONTAINER_HOME.to_string(),
        }),
        db: templates.as_ref(),
    };

    for file in &recipe.config_files {
        let path = folder.join(&file.path);
        if !path.starts_with(&folder) || file.path.contains("..") {
            return Err(Error::Other(format!(
                "the recipe writes outside the server folder: {}",
                file.path
            )));
        }
        let pairs: Vec<(&str, String)> = file
            .set
            .iter()
            .map(|(k, v)| ctx.render(v).map(|v| (k.as_str(), v)))
            .collect::<Result<_>>()?;
        crate::catalog::configfile::write(file.format, &folder, &path, &pairs)?;
    }
    if recipe.eula.is_some() && config.eula_accepted {
        let eula = folder.join("eula.txt");
        files::write_inside(&folder, &eula, b"# Accepted in Raptr\neula=true\n")?;
    }
    let mut env = server_env(recipe, config);
    if let Some(heap) = tuning.heap_mb {
        for (key, value) in env.iter_mut() {
            if key == "MEMORY" || key == "SERVER_MEMORY" {
                *value = heap.to_string();
            }
        }
    }
    // An egg builds its own command line: Java reads extra flags from here itself.
    if recipe.egg.is_some() && !tuning.flags.is_empty() {
        env.push(("JDK_JAVA_OPTIONS".into(), tuning.flags.join(" ")));
    }
    for (key, value) in &recipe.env {
        env.push((key.clone(), ctx.render(value)?));
    }
    // Eggs' images fill in `STARTUP` themselves, but not `{{db.…}}`. They also show it
    // in the console, so a password never goes in it: the environment has it.
    for (key, value) in &mut env {
        if key == "STARTUP" {
            crate::databases::servers::refuse_secrets_in_startup(value)?;
            *value = ctx.render_db(value)?;
        }
    }
    let networks = match dbs {
        Some((extra, networks)) => {
            crate::databases::servers::merge_env(&mut env, extra);
            networks
        }
        None => Vec::new(),
    };
    // Eggs: the image's entrypoint runs `STARTUP` itself.
    let argv = if recipe.egg.is_some() {
        Vec::new()
    } else {
        ctx.argv(&recipe.startup.command)?
    };
    Ok(Launch {
        argv,
        cwd: folder,
        env,
        ports: recipe.ports(&config.values),
        local_ports: recipe.admin_ports(&config.values),
        memory_mb: config.values.get("MEMORY").and_then(|m| m.parse().ok()),
        networks,
    })
}

async fn run_inner(inner: &Arc<Inner>, id: &str, databases: bool) -> Result<()> {
    let config = inner.config(id)?;
    let recipe = inner
        .recipe(&config.recipe)
        .ok_or_else(|| Error::Other(format!("the recipe {} isn't installed", config.recipe)))?;
    if let Some(problem) = crate::server::settings_problem(&recipe, &config) {
        return Err(Error::InvalidState(problem));
    }
    let folder = inner.paths.server(id);
    // Its databases first: no point starting a server whose database isn't there.
    let dbs = if databases {
        let say = |line: String| inner.say(id, line);
        Some(crate::databases::servers::prepare(inner, id, &say).await?)
    } else {
        if !inner.dbs.snapshot().links_of(id).is_empty() {
            inner.say(id, "Starting without its databases this time.".into());
        }
        None
    };
    let launch = prepare(inner, id, &config, &recipe, dbs).await?;
    let backend = match config.backend {
        BackendKind::Native => Backend::Native,
        BackendKind::Docker => {
            let docker = crate::runtime::docker::connect().await?;
            let container = format!("raptr-{id}");
            // Raptr may have closed while it ran, and the check at startup may not have
            // got to it yet: never end a running container here, let the user decide.
            if crate::runtime::docker::is_running(&docker, &container).await {
                inner.mark_leftover(id);
                return Err(Error::InvalidState(
                    "Raptr closed while this server was running, and its Docker container is \
                     still running. End it before starting the server again."
                        .into(),
                ));
            }
            let image = docker_image(
                &recipe,
                &config,
                config.installed.as_ref().and_then(|i| i.java_major),
            )?;
            let platform = crate::runtime::docker::platform_for(&docker, &recipe.arch).await?;
            crate::runtime::docker::ensure_image(
                &docker,
                &image,
                platform.as_deref(),
                crate::runtime::docker::Pull::InBackground,
                |line| inner.say(id, line),
            )
            .await?;
            Backend::Docker {
                docker,
                image,
                platform,
                container,
            }
        }
    };

    // Stop was pressed while Java or the image was downloading.
    if inner.state(id)? == ServerState::Stopping {
        inner.set_state(id, ServerState::Offline, None);
        return Ok(());
    }

    // Another program (or another server) holding the port would make the server
    // fail in a confusing way; say so plainly instead.
    for (port, protocol) in &launch.ports {
        if let Some(problem) = port_in_use(*port, *protocol) {
            return Err(Error::InvalidState(problem));
        }
    }
    inner.set_java_hint(id, None);
    inner.say(id, format!("Starting {}…", config.name));
    let spawned = backend.spawn(&launch).await?;
    let mut child = spawned.child;
    let pid_file = folder.join(PID_FILE);
    if let Some(pid) = child.pid() {
        let _ = files::write_inside(&folder, &pid_file, pid.to_string().as_bytes());
    }

    let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<String>();
    let kill = Arc::new(Notify::new());
    let signal = Arc::new(Notify::new());
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
    let (lines, _) = broadcast::channel(256);
    let stop_pressed = inner.attach_process(
        id,
        Some(ProcessHandle {
            stdin: stdin_tx,
            kill: kill.clone(),
            signal: signal.clone(),
            generation,
            pid: child.pid(),
            container: child.container(),
            lines: lines.clone(),
        }),
    );
    // Stop was pressed after the check above but before the process existed: that
    // press found nothing to send to, so send it now.
    if stop_pressed {
        inner.deliver_stop(id);
    }

    let mut stdin = spawned.stdin;
    tokio::spawn(async move {
        while let Some(line) = stdin_rx.recv().await {
            if stdin
                .write_all(format!("{line}\n").as_bytes())
                .await
                .is_err()
                || stdin.flush().await.is_err()
            {
                break;
            }
        }
    });
    let stop_signal = StopSignal::of(&recipe.startup.stop).unwrap_or(StopSignal::Interrupt);
    // Counted from the console: nobody's on until someone joins.
    if recipe.console_players.is_some() {
        inner.set_players(
            id,
            Some(crate::model::Players {
                online: 0,
                max: inner.console_players_max(id),
                names: Vec::new(),
            }),
        );
    }
    let recipe = Arc::new(recipe);
    let readers = [
        spawn_reader(
            inner.clone(),
            id,
            recipe.clone(),
            spawned.stdout,
            LineSource::Stdout,
            lines.clone(),
        ),
        spawn_reader(
            inner.clone(),
            id,
            recipe.clone(),
            spawned.stderr,
            LineSource::Stderr,
            lines,
        ),
    ];
    let forwarding = config.upnp.then(|| {
        let ports = recipe.public_ports(&config.values);
        tokio::spawn(keep_forwarded(
            inner.clone(),
            id.to_string(),
            config.name.clone(),
            ports.clone(),
        ));
        ports
    });

    // Nothing to wait for: running as soon as it starts (eggs: after a few seconds).
    match recipe.ready_fallback() {
        Some(delay) if delay.is_zero() => {
            inner.transition(id, ServerState::Starting, ServerState::Running);
        }
        Some(delay) => {
            let (inner, id) = (inner.clone(), id.to_string());
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                if inner.is_same_process(&id, generation) {
                    inner.transition(&id, ServerState::Starting, ServerState::Running);
                }
            });
        }
        None => {}
    }

    let status = loop {
        tokio::select! {
            status = child.wait() => break status,
            _ = kill.notified() => {
                inner.say(id, "Killing the server…".into());
                child.kill_tree();
                break child.wait().await;
            }
            _ = signal.notified() => child.signal(stop_signal),
        }
    };
    // Anything the server left behind in its process group goes too.
    child.kill_tree();
    // A process that escaped the group can still hold the console open: don't wait
    // on it forever.
    for mut reader in readers {
        if tokio::time::timeout(std::time::Duration::from_secs(5), &mut reader)
            .await
            .is_err()
        {
            reader.abort();
        }
    }
    let _ = std::fs::remove_file(&pid_file);
    inner.attach_process(id, None);
    inner.set_stats(id, None);
    inner.set_players(id, None);

    let was_stopping = inner.state(id)? == ServerState::Stopping;
    match status {
        Ok(status) if status.success() || was_stopping => {
            inner.say(id, "Server stopped.".into());
            inner.set_state(id, ServerState::Offline, None);
        }
        Ok(status) => {
            let detail = match status.code {
                // "Can't execute" on an Apple Silicon Mac: almost always an Intel-only server.
                Some(126) if cfg!(all(target_os = "macos", target_arch = "aarch64")) => {
                    "The server couldn't run. It's probably built for Intel Macs: install Rosetta \
                     by running `softwareupdate --install-rosetta` in Terminal, then start it again."
                        .to_string()
                }
                Some(code) => format!("The server stopped unexpectedly (exit code {code})."),
                None => "The server was ended by the system.".to_string(),
            };
            inner.say(id, detail.clone());
            inner.set_state(id, ServerState::Crashed, Some(detail));
            inner.diagnose(id, status.code);
            maybe_restart(inner, id);
        }
        Err(e) => {
            let detail = format!("Lost track of the server process: {e}");
            inner.say(id, detail.clone());
            inner.set_state(id, ServerState::Crashed, Some(detail));
        }
    }
    // Taking the router mapping away can take seconds; the state above is already final.
    if let Some(ports) = forwarding {
        tokio::spawn(async move {
            for (port, protocol) in ports {
                crate::integrations::network::unforward(port, protocol).await;
            }
        });
    }
    Ok(())
}

/// The longest console line kept, in bytes. Anything past it is cut and ends with "…".
const MAX_LINE_BYTES: usize = 8 * 1024;

/// Reads one line into `buf` (without reading more than `max` bytes of it into memory;
/// the rest of a longer line is skipped). Returns false at the end of the stream.
async fn read_capped_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max: usize,
) -> std::io::Result<bool> {
    let mut any = false;
    let mut cut = false;
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            break;
        }
        any = true;
        let (used, end) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        let room = max.saturating_sub(buf.len());
        let take = used.min(room);
        buf.extend_from_slice(&chunk[..take]);
        cut |= take < used && !(end && take == used - 1);
        reader.consume(used);
        if end {
            break;
        }
    }
    if cut {
        buf.extend_from_slice("…".as_bytes());
    }
    Ok(any)
}

fn spawn_reader(
    inner: Arc<Inner>,
    id: &str,
    recipe: Arc<Recipe>,
    stream: Box<dyn AsyncRead + Send + Unpin>,
    source: LineSource,
    lines: broadcast::Sender<String>,
) -> tokio::task::JoinHandle<()> {
    let id = id.to_string();
    let edition = crate::minecraft::players::Edition::of(&recipe);
    let console_players = recipe.console_players.as_ref().and_then(|c| c.patterns());
    tokio::spawn(async move {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::with_capacity(256);
        loop {
            buf.clear();
            match read_capped_line(&mut reader, &mut buf, MAX_LINE_BYTES).await {
                Ok(false) | Err(_) => break,
                Ok(true) => {}
            }
            let text = String::from_utf8_lossy(&buf);
            let text = text.trim_end_matches(['\n', '\r']).to_string();
            // Docker merges some servers' output into one stream, so check both.
            let done = source != LineSource::Raptr && recipe.is_done_line(&text);
            if let Some(major) = needed_java(&text) {
                inner.set_java_hint(&id, Some(major));
            }
            if let Some(edition) = edition
                && source != LineSource::Raptr
                && let Some(presence) = crate::minecraft::players::presence(edition, &text)
            {
                if console_players.is_none() {
                    inner.minecraft_presence(&id, &presence);
                }
                note_presence(&inner, &id, presence);
            }
            if let Some(patterns) = &console_players
                && source != LineSource::Raptr
                && let Some((joined, name)) =
                    crate::catalog::recipe::ConsolePlayers::read(patterns, &text)
            {
                use crate::minecraft::players::Presence;
                inner.console_player(&id, &name, joined);
                note_presence(
                    &inner,
                    &id,
                    if joined {
                        Presence::Joined(name)
                    } else {
                        Presence::Left(name)
                    },
                );
            }
            let _ = lines.send(text.clone());
            inner.emit(Event::Console {
                id: id.clone(),
                line: ConsoleLine { source, text },
            });
            // After the line itself, so whatever "running" sets off (a schedule's next
            // step) shows up in the console below the line that started it.
            if done {
                inner.transition(&id, ServerState::Starting, ServerState::Running);
            }
        }
    })
}

/// A player joined or left: the activity log says so.
fn note_presence(inner: &Inner, id: &str, presence: crate::minecraft::players::Presence) {
    use crate::minecraft::players::Presence;
    use crate::storage::activity::{Event, Kind};
    let (event, name, text) = match presence {
        Presence::Joined(name) => ("join", name.clone(), format!("{name} joined")),
        Presence::Left(name) => ("leave", name.clone(), format!("{name} left")),
    };
    inner.log(
        id,
        Event::new(Kind::Players, text)
            .event(event)
            .subject(name)
            .actor(None),
    );
}

/// Forwards the ports while this run lasts, renewing before the router's lease ends.
async fn keep_forwarded(
    inner: Arc<Inner>,
    id: String,
    name: String,
    ports: Vec<(u16, crate::catalog::recipe::Protocol)>,
) {
    let Some(generation) = inner.process(&id).map(|p| p.generation) else {
        return;
    };
    let mut first = true;
    // What the activity log last said, so it only hears about changes.
    let mut last_ok: Option<bool> = None;
    while inner.is_same_process(&id, generation) {
        let mut failure = None;
        for (port, protocol) in &ports {
            match crate::integrations::network::forward(*port, *protocol, &format!("Raptr: {name}"))
                .await
            {
                Ok(()) if first => {
                    inner.say(&id, format!("Port {port} is forwarded on your router."))
                }
                Ok(()) => {}
                Err(e) => {
                    inner.say(&id, format!("Port forwarding failed: {e}"));
                    failure.get_or_insert(e.to_string());
                }
            }
        }
        if last_ok != Some(failure.is_none()) {
            last_ok = Some(failure.is_none());
            use crate::storage::activity::{Actor, Event, Kind};
            let event = match failure {
                None => Event::new(Kind::Network, "Ports forwarded on the router")
                    .event("forward")
                    .detail(
                        ports
                            .iter()
                            .map(|(p, _)| p.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                Some(e) => Event::new(Kind::Network, "Port forwarding failed")
                    .event("forward_failed")
                    .detail(e),
            };
            inner.log(&id, event.actor(Some(Actor::Auto)));
        }
        first = false;
        tokio::time::sleep(std::time::Duration::from_secs(30 * 60)).await;
    }
}

/// Auto-restart: try again in 5 seconds, unless it crashed more than 3 times in 10
/// minutes (then it's a crash loop and a person needs to look).
fn maybe_restart(inner: &Arc<Inner>, id: &str) {
    if !inner.record_crash(id) {
        if inner.config(id).is_ok_and(|c| c.auto_restart) {
            inner.say(
                id,
                "It crashed 3 times in 10 minutes, so it won't restart by itself.".into(),
            );
        }
        return;
    }
    // A job holding the server (a safe update rolling back) decides what happens next.
    if inner.check_not_busy(id).is_err() {
        return;
    }
    inner.say(
        id,
        "Auto-restart is on: starting again in 5 seconds…".into(),
    );
    let inner = inner.clone();
    let id = id.to_string();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        // Only if nobody started, deleted or changed it meanwhile.
        if inner.state(&id).is_ok_and(|s| s == ServerState::Crashed)
            && inner.check_not_busy(&id).is_ok()
            && let Err(e) = crate::storage::activity::acting_as_sync(
                crate::storage::activity::Actor::Auto,
                || inner.start(&id),
            )
        {
            inner.say(&id, format!("Couldn't restart: {e}"));
        }
    });
}

/// Ends a process left behind by a previous run (and its process group), then clears
/// the record. Does nothing if it's already gone.
pub(crate) fn end_leftover_process(folder: &Path, recipe: Option<&Recipe>) -> Result<()> {
    let Some(pid) = leftover_process(folder, recipe) else {
        return Ok(());
    };
    #[cfg(unix)]
    // SAFETY: plain syscalls; a negative pid targets the process group the server made.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
        libc::kill(pid as i32, libc::SIGKILL);
    }
    for _ in 0..50 {
        if !is_alive(pid) {
            let _ = std::fs::remove_file(folder.join(PID_FILE));
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(Error::Other(format!(
        "couldn't end the process (PID {pid})"
    )))
}

/// A process recorded by a previous run that is still alive and still looks like
/// the server (see [`looks_like_ours`]), if any. Clears stale records.
pub(crate) fn leftover_process(folder: &Path, recipe: Option<&Recipe>) -> Option<u32> {
    let path = folder.join(PID_FILE);
    let pid: u32 = match files::read_inside(folder, &path) {
        Ok(text) => text?.trim().parse().ok()?,
        // A symlink out of the folder: not something Raptr wrote.
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return None;
        }
    };
    let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let program = recipe.and_then(expected_program);
    if is_alive(pid) && looks_like_ours(pid, program.as_deref(), written) {
        Some(pid)
    } else {
        let _ = std::fs::remove_file(&path);
        None
    }
}

/// The name the recipe's process runs as: `java`, or the file name of the start
/// command's program. `None` when it can't be told from the recipe.
fn expected_program(recipe: &Recipe) -> Option<String> {
    if recipe.runtime == RuntimeKind::Java {
        return Some("java".into());
    }
    let command = recipe.startup.command.trim();
    let program = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command.split_whitespace().next()?,
    };
    let name = program.rsplit(['/', '\\']).next()?;
    (!name.is_empty() && !name.contains("{{")).then(|| name.to_string())
}

/// Whether the process with this PID could be the one the PID file was written for:
/// it started before the file was written (a PID reused later can't have), and its
/// name or command line mentions `program`.
fn looks_like_ours(
    pid: u32,
    program: Option<&str>,
    written: Option<std::time::SystemTime>,
) -> bool {
    use std::time::{Duration, UNIX_EPOCH};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_exe(UpdateKind::Always),
    );
    let Some(process) = system.process(pid) else {
        return false;
    };
    if let Some(written) = written {
        let started = UNIX_EPOCH + Duration::from_secs(process.start_time());
        // Start times are whole seconds.
        if started > written + Duration::from_secs(1) {
            return false;
        }
    }
    let Some(program) = program else {
        return true;
    };
    let program = program.to_lowercase();
    let mentions =
        |text: &std::ffi::OsStr| text.to_string_lossy().to_lowercase().contains(&program);
    mentions(process.name())
        || process.exe().is_some_and(|e| mentions(e.as_os_str()))
        || process.cmd().iter().take(2).any(|a| mentions(a))
}

#[cfg(unix)]
fn is_alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// On Windows the job object ends every server when Raptr exits, crash or not.
#[cfg(windows)]
fn is_alive(_pid: u32) -> bool {
    false
}

/// "UnsupportedClassVersionError … class file version 65.0" means the server needs the
/// Java whose class file version that is (65 → Java 21).
pub(crate) fn needed_java(line: &str) -> Option<u32> {
    if !line.contains("UnsupportedClassVersionError")
        && !line.contains("compiled by a more recent version")
    {
        return None;
    }
    let after = line.split("class file version ").nth(1)?;
    let version: f32 = after
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?
        .parse()
        .ok()?;
    let major = version as u32;
    (major >= 52).then(|| major - 44)
}

/// A sentence saying why `port` can't be used, or `None` if it's free.
fn port_in_use(port: u16, protocol: crate::catalog::recipe::Protocol) -> Option<String> {
    use crate::catalog::recipe::Protocol;
    let tcp = matches!(protocol, Protocol::Tcp | Protocol::Both)
        && std::net::TcpListener::bind(("0.0.0.0", port)).is_err();
    let udp = matches!(protocol, Protocol::Udp | Protocol::Both)
        && std::net::UdpSocket::bind(("0.0.0.0", port)).is_err();
    (tcp || udp).then(|| {
        format!(
            "Port {port} is already in use by another program (maybe another server). \
             Stop that program, or change this server's port in Settings."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_java_a_server_needs() {
        let line = "java.lang.UnsupportedClassVersionError: io/papermc/paperclip/Main has been compiled by a more \
                    recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime \
                    only recognizes class file versions up to 61.0";
        assert_eq!(needed_java(line), Some(21));
        assert_eq!(needed_java("[INFO] Done"), None);
    }

    fn read_all(input: &[u8], max: usize) -> Vec<String> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let mut reader = BufReader::new(input);
                let mut lines = Vec::new();
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    if !read_capped_line(&mut reader, &mut buf, max).await.unwrap() {
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf);
                    lines.push(text.trim_end_matches(['\n', '\r']).to_string());
                }
                lines
            })
    }

    #[test]
    fn long_console_lines_are_cut() {
        let mut input = vec![b'a'; 100];
        input.extend_from_slice(b"\nshort\r\nexact-ten\nlast");
        let lines = read_all(&input, 10);
        assert_eq!(lines, ["aaaaaaaaaa…", "short", "exact-ten", "last"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_leftover_must_match_the_program_and_predate_its_pid_file() {
        use std::time::{Duration, SystemTime};
        // This test process stands in for the server.
        let pid = std::process::id();
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let now = SystemTime::now();
        assert!(looks_like_ours(pid, Some(&name), Some(now)));
        assert!(!looks_like_ours(pid, Some("java"), Some(now)));
        // Started after the file was written: the PID was reused.
        let hour_ago = now - Duration::from_secs(3600);
        assert!(!looks_like_ours(pid, Some(&name), Some(hour_ago)));
    }

    #[test]
    fn busy_ports_are_reported() {
        let held = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(port_in_use(port, crate::catalog::recipe::Protocol::Tcp).is_some());
        drop(held);
        assert!(port_in_use(port, crate::catalog::recipe::Protocol::Tcp).is_none());
    }
}

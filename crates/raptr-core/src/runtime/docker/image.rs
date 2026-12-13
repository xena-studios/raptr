//! Images: picking the platform (including Intel images under emulation), pulling
//! with retries and progress, and checking what was pulled.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use bollard::Docker;
use bollard::models::ProgressDetail;
use bollard::query_parameters::CreateImageOptionsBuilder;
use futures_util::StreamExt;

use crate::{Error, Result};

use super::PULL_ATTEMPTS;

/// Whether this Docker engine runs Intel (amd64) images on an ARM computer: Docker
/// Desktop and OrbStack do (Rosetta or QEMU).
pub(super) fn engine_emulates_intel(info: &bollard::models::SystemInfo) -> bool {
    let daemon = info.operating_system.as_deref().unwrap_or_default();
    daemon.contains("Docker Desktop") || daemon.contains("OrbStack")
}

/// The platform an egg's containers (install and server) must run as. `arch` is the
/// egg's CPU types (`raptr.arch`): an Intel-only egg on an ARM computer runs as
/// `linux/amd64` under emulation where Docker can, since otherwise Docker would pick the
/// ARM build of a multi-arch image and the server's own x86 download would fail.
/// `None` lets Docker pick.
pub(crate) async fn platform_for(docker: &Docker, arch: &[String]) -> Result<Option<String>> {
    if arch.is_empty() {
        return Ok(None);
    }
    let Ok(info) = docker.info().await else {
        return Ok(None);
    };
    let emulates = engine_emulates_intel(&info);
    crate::catalog::library::set_intel_emulation(emulates);
    let Some(host) = info.architecture.as_deref().map(normalize_arch) else {
        return Ok(None);
    };
    egg_platform(&host, arch, emulates).map_err(Error::Other)
}

/// [`platform_for`], given what Docker said.
pub(super) fn egg_platform(
    host: &str,
    arch: &[String],
    emulates: bool,
) -> std::result::Result<Option<String>, String> {
    if arch.is_empty() || arch.iter().any(|a| a == host) {
        Ok(None)
    } else if host == "arm64" && emulates && arch.iter().any(|a| a == "amd64") {
        Ok(Some("linux/amd64".into()))
    } else {
        Err(format!(
            "This server only runs on {} computers, and this Docker can't emulate that.",
            arch.join(", ")
        ))
    }
}

/// `name:tag@sha256:…` → `name@sha256:…`: a digest pins the image, so the tag is only
/// a label, and Docker's API takes one or the other.
pub(crate) fn canonical_image(image: &str) -> String {
    match image.split_once('@') {
        Some((name, digest)) => format!("{}@{digest}", split_image(name).0),
        None => image.to_string(),
    }
}

/// When [`ensure_image`] pulls an image that's already here. Images are named by tags
/// that are rebuilt (Raptr's yolks every week, for security fixes), so the copy here
/// gets old.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    /// Only when it's missing.
    IfMissing,
    /// Every time: installs and updates get the tag's newest build. When the pull fails
    /// (offline, the registry is down), the copy here is used.
    Always,
    /// For a start, which never waits on a download when there's a copy here: it's used
    /// straight away, and when it was built over a week ago the tag is pulled again in
    /// the background, for the next start.
    InBackground,
}

/// How old a copy may be before a start looks for a newer one.
const STALE_AFTER: chrono::TimeDelta = chrono::TimeDelta::days(7);
/// How often a start looks again for an image that stays old (one nobody rebuilds).
const RECHECK_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Pulls `image` when `pull` says, reporting progress in words. With a `platform`
/// (`linux/amd64`), that build is pulled, even over another build already here;
/// without one, it checks first that the image has a build for this CPU. Retries a
/// pull that breaks off. An image pinned by digest is never pulled again.
pub async fn ensure_image(
    docker: &Docker,
    image: &str,
    platform: Option<&str>,
    pull_when: Pull,
    mut say: impl FnMut(String),
) -> Result<()> {
    let image = &canonical_image(image);
    let pinned = image.contains('@');
    // With containerd's image store, an image holding several builds inspects as the
    // native one even when the wanted build is there too: then the pull below only
    // checks the registry, and when that fails (offline) the image here is used.
    let mut here = None;
    if let Ok(local) = docker
        .inspect_image(
            image,
            None::<bollard::query_parameters::InspectImageOptions>,
        )
        .await
    {
        let wanted = platform.and_then(|p| p.split('/').nth(1));
        let have = local.architecture.as_deref().map(normalize_arch);
        if wanted.is_none_or(|w| have.as_deref() == Some(w)) {
            match pull_when {
                _ if pinned => return Ok(()),
                Pull::IfMissing => return Ok(()),
                Pull::InBackground => {
                    if is_stale(local.created.as_deref(), chrono::Utc::now())
                        && due_for_recheck(image)
                    {
                        refresh_in_background(docker.clone(), image.clone(), platform);
                    }
                    return Ok(());
                }
                Pull::Always => {}
            }
        }
        here = Some(local.id.unwrap_or_default());
    }
    let platform = match platform {
        Some(platform) => {
            if here.is_none() {
                say(format!(
                    "{image} runs as {platform} under emulation on this computer, which is slower."
                ));
            }
            Some(platform.to_string())
        }
        // It's here and runs: only its newer build is wanted.
        None if here.is_some() => None,
        None => check_platform(docker, image, &mut say).await?,
    };
    if here.is_none() {
        say(format!("Downloading {image}…"));
    }
    let mut attempt = 1;
    loop {
        match pull(docker, image, platform.as_deref(), &mut say).await {
            Ok(()) => {
                if let Some(old) = &here {
                    forget_old_build(docker, image, old).await;
                }
                return Ok(());
            }
            Err(e) if here.is_some() => {
                tracing::info!("using the copy of {image} here: {e}");
                return Ok(());
            }
            Err(e) if attempt < PULL_ATTEMPTS && retryable(&e) => {
                say(format!("Downloading {image} failed ({e}); trying again…"));
                tokio::time::sleep(Duration::from_secs(3 * u64::from(attempt))).await;
                attempt += 1;
            }
            Err(e) => return Err(Error::Other(format!("couldn't download {image}: {e}"))),
        }
    }
}

/// Whether an image built at `created` (Docker's RFC 3339 time) is over a week old.
/// An image whose age is unknown is left alone.
pub(super) fn is_stale(created: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> bool {
    created
        .and_then(|c| chrono::DateTime::parse_from_rfc3339(c).ok())
        .is_some_and(|built| now.signed_duration_since(built) > STALE_AFTER)
}

/// Whether a start should look for a newer `image`: once a day at most, so an image
/// nobody rebuilds doesn't ask the registry at every start.
fn due_for_recheck(image: &str) -> bool {
    static CHECKED: std::sync::Mutex<Option<HashMap<String, Instant>>> =
        std::sync::Mutex::new(None);
    let mut checked = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
    let checked = checked.get_or_insert_with(HashMap::new);
    if checked
        .get(image)
        .is_some_and(|at| at.elapsed() < RECHECK_AFTER)
    {
        return false;
    }
    checked.insert(image.to_string(), Instant::now());
    true
}

/// Pulls `image` again without holding up the start; the next start uses it.
fn refresh_in_background(docker: Docker, image: String, platform: Option<&str>) {
    let platform = platform.map(str::to_string);
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    rt.spawn(async move {
        let old = docker
            .inspect_image(
                &image,
                None::<bollard::query_parameters::InspectImageOptions>,
            )
            .await
            .ok()
            .and_then(|i| i.id);
        match pull(&docker, &image, platform.as_deref(), &mut |_| {}).await {
            Ok(()) => {
                if let Some(old) = old {
                    forget_old_build(&docker, &image, &old).await;
                }
            }
            Err(e) => tracing::info!("couldn't look for a newer {image}: {e}"),
        }
    });
}

/// After a pull brought a newer build of `image`, removes the build it replaced
/// (`old`, an image id) so old builds don't pile up. One a container still uses stays.
async fn forget_old_build(docker: &Docker, image: &str, old: &str) {
    let new = docker
        .inspect_image(
            image,
            None::<bollard::query_parameters::InspectImageOptions>,
        )
        .await
        .ok()
        .and_then(|i| i.id);
    if old.is_empty() || new.as_deref().is_none_or(|new| new == old) {
        return;
    }
    if docker
        .remove_image(
            old,
            None::<bollard::query_parameters::RemoveImageOptions>,
            None,
        )
        .await
        .is_ok()
    {
        tracing::info!("removed the older build of {image}");
    }
}

/// Pull errors that another try won't fix.
pub(super) fn retryable(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    ![
        "not found",
        "manifest unknown",
        "unauthorized",
        "denied",
        "invalid reference",
        "no matching manifest",
    ]
    .iter()
    .any(|permanent| error.contains(permanent))
}

pub(super) async fn pull(
    docker: &Docker,
    image: &str,
    platform: Option<&str>,
    say: &mut impl FnMut(String),
) -> std::result::Result<(), String> {
    let (from_image, tag) = split_image(image);
    let mut options = CreateImageOptionsBuilder::default()
        .from_image(from_image)
        .tag(tag);
    if let Some(platform) = platform {
        options = options.platform(platform);
    }
    let mut stream = docker.create_image(Some(options.build()), None, None);
    let mut progress = PullProgress::default();
    let mut last_report = Instant::now();
    while let Some(item) = stream.next().await {
        let item = item.map_err(|e| e.to_string())?;
        if let Some(error) = item.error_detail.and_then(|d| d.message) {
            return Err(error);
        }
        progress.update(
            item.id.as_deref(),
            item.status.as_deref().unwrap_or_default(),
            item.progress_detail.as_ref(),
        );
        if last_report.elapsed() >= Duration::from_secs(3)
            && let Some(line) = progress.line()
        {
            say(line);
            last_report = Instant::now();
        }
    }
    if let Some(line) = progress.line() {
        say(line);
    }
    Ok(())
}

/// A pull's layers summed up into one line, instead of Docker's line per layer.
#[derive(Default)]
pub(super) struct PullProgress {
    /// Layer → (bytes downloaded, size), once its download has started.
    sizes: HashMap<String, (u64, u64)>,
    layers: HashSet<String>,
    finished: HashSet<String>,
    last_line: Option<String>,
}

impl PullProgress {
    pub(super) fn update(
        &mut self,
        id: Option<&str>,
        status: &str,
        detail: Option<&ProgressDetail>,
    ) {
        let Some(id) = id else {
            return;
        };
        // Lines about the whole image carry the tag as their id, and with containerd
        // the manifest and config show up as bare "Download complete"s: only count
        // what Docker reports as layers.
        let layer_status = [
            "Pulling fs layer",
            "Waiting",
            "Downloading",
            "Extracting",
            "Pull complete",
            "Already exists",
        ];
        if layer_status.contains(&status) {
            self.layers.insert(id.to_string());
        } else if !self.layers.contains(id) {
            return;
        }
        match status {
            "Downloading" => {
                if let Some(ProgressDetail {
                    current: Some(done),
                    total: Some(total),
                }) = detail
                {
                    let size = (*done).max(0) as u64;
                    self.sizes
                        .insert(id.to_string(), (size, (*total).max(0) as u64));
                }
            }
            "Verifying Checksum" | "Download complete" => self.downloaded(id),
            "Pull complete" | "Already exists" => {
                self.downloaded(id);
                self.finished.insert(id.to_string());
            }
            _ => {}
        }
    }

    fn downloaded(&mut self, id: &str) {
        if let Some((done, total)) = self.sizes.get_mut(id) {
            *done = *total;
        }
    }

    /// "Downloading image: 120 of 450 MB, 2 of 7 layers done", when it changed.
    pub(super) fn line(&mut self) -> Option<String> {
        const MB: u64 = 1024 * 1024;
        if self.layers.is_empty() {
            return None;
        }
        let (done, total) = self
            .sizes
            .values()
            .fold((0, 0), |(d, t), (done, total)| (d + done, t + total));
        let line = format!(
            "Downloading image: {} of {} MB, {} of {} layers done",
            done / MB,
            total.div_ceil(MB),
            self.finished.len(),
            self.layers.len()
        );
        if self.last_line.as_ref() == Some(&line) {
            return None;
        }
        self.last_line = Some(line.clone());
        Some(line)
    }
}

/// Docker's and registries' names for CPUs, made one: "amd64" or "arm64".
pub(super) fn normalize_arch(arch: &str) -> String {
    match arch {
        "x86_64" | "amd64" => "amd64".into(),
        "aarch64" | "arm64" => "arm64".into(),
        other => other.to_string(),
    }
}

/// Asks the registry which CPUs `image` is built for, without pulling it. `Some` is the
/// platform to pull when it has to run emulated. When the registry can't be asked, the
/// pull decides.
async fn check_platform(
    docker: &Docker,
    image: &str,
    say: &mut impl FnMut(String),
) -> Result<Option<String>> {
    let Ok(info) = docker.info().await else {
        return Ok(None);
    };
    let Some(host) = info.architecture.as_deref().map(normalize_arch) else {
        return Ok(None);
    };
    let Ok(Ok(dist)) = tokio::time::timeout(
        Duration::from_secs(20),
        docker.inspect_registry_image(image, None),
    )
    .await
    else {
        return Ok(None);
    };
    let available: Vec<String> = dist
        .platforms
        .iter()
        .filter(|p| p.os.as_deref().is_none_or(|os| os == "linux"))
        .filter_map(|p| p.architecture.as_deref())
        .filter(|a| *a != "unknown") // build attestations
        .map(normalize_arch)
        .collect();
    let emulates = engine_emulates_intel(&info);
    crate::catalog::library::set_intel_emulation(emulates);
    let platform = choose_platform(image, &host, &available, emulates).map_err(Error::Other)?;
    if platform.is_some() {
        say(format!(
            "{image} is only made for x86 (amd64) computers; it will run under emulation, \
             which is slower."
        ));
    }
    Ok(platform)
}

/// `Ok(None)`: the image runs natively (or we can't tell). `Ok(Some(platform))`: it
/// runs emulated as `platform`. `Err`: it can't run here, and why.
pub(super) fn choose_platform(
    image: &str,
    host: &str,
    available: &[String],
    emulates: bool,
) -> std::result::Result<Option<String>, String> {
    if available.is_empty() || available.iter().any(|a| a == host) {
        return Ok(None);
    }
    let has_x86 = available.iter().any(|a| a == "amd64");
    if host == "arm64" && has_x86 && emulates {
        return Ok(Some("linux/amd64".into()));
    }
    let mut message = format!(
        "{image} isn't made for this computer's CPU ({host}); it's only built for {}.",
        available.join(", ")
    );
    if host == "arm64" && has_x86 {
        message.push_str(
            " Docker Desktop and OrbStack can run x86 images under emulation on Apple Silicon; \
             use one of them to run this server.",
        );
    }
    Err(message)
}

/// "ghcr.io/pterodactyl/yolks:java_21" → ("ghcr.io/pterodactyl/yolks", "java_21"), and
/// "img:tag@sha256:…" → ("img", "sha256:…"): Docker pulls by digest given it as the tag.
pub(super) fn split_image(image: &str) -> (&str, &str) {
    if let Some((name, digest)) = image.split_once('@') {
        return (split_image(name).0, digest);
    }
    match image.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => (name, tag),
        _ => (image, "latest"),
    }
}

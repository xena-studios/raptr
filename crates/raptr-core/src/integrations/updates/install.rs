//! Installing an update the person asked for: download the file the signed manifest
//! names, check its SHA-256, then put it in place for this kind of install and start
//! the new version once this process has exited.
//!
//! - macOS (.dmg): copy the new `Raptr.app` out of the mounted disk image next to the
//!   running one, then swap the two in one rename.
//! - Windows (NSIS): run the installer in passive mode (`/P`: a progress bar, no
//!   questions) once Raptr has exited; `/R` opens Raptr again when it's done.
//! - Linux AppImage: write the new AppImage beside the old one and rename it over it.
//! - Anything else (the .deb, a build from source): no self-update; the app opens the
//!   release page instead, since a .deb needs root.

use std::path::{Path, PathBuf};

use crate::runtime::download::{Checksum, download};
use crate::storage::paths::Paths;
use crate::{Error, Result};

use super::manifest::{Asset, Package, platform_key};

/// How this copy of Raptr updates itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// The `.app` bundle the app runs from.
    MacApp(PathBuf),
    /// An NSIS install (`uninstall.exe` beside the program).
    WindowsInstaller,
    /// The AppImage file (`$APPIMAGE`).
    AppImage(PathBuf),
    /// The .deb, or a build Raptr didn't install: open the release page.
    Page,
}

impl Method {
    fn package(&self) -> Option<Package> {
        match self {
            Method::MacApp(_) => Some(Package::Dmg),
            Method::WindowsInstaller => Some(Package::Nsis),
            Method::AppImage(_) => Some(Package::AppImage),
            Method::Page => None,
        }
    }
}

/// Works out how this process was installed.
pub fn method() -> Method {
    let Ok(exe) = std::env::current_exe() else {
        return Method::Page;
    };
    if cfg!(target_os = "macos")
        && let Some(app) = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        return Method::MacApp(app.to_path_buf());
    }
    if cfg!(windows)
        && exe
            .parent()
            .is_some_and(|d| d.join("uninstall.exe").is_file())
    {
        return Method::WindowsInstaller;
    }
    if cfg!(target_os = "linux")
        && let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from)
        && image.is_file()
    {
        return Method::AppImage(image);
    }
    Method::Page
}

/// The manifest key for this install, or `None` when it can't update itself.
pub fn platform() -> Option<String> {
    platform_key(method().package()?, std::env::consts::ARCH)
}

/// Checks Raptr may replace itself, before anything is stopped: the folder the app
/// lives in must be writable.
pub fn preflight(method: &Method) -> Result<()> {
    let folder = match method {
        Method::MacApp(app) | Method::AppImage(app) => app.parent().map(Path::to_path_buf),
        Method::WindowsInstaller => return Ok(()),
        Method::Page => {
            return Err(Error::Other(
                "this copy of Raptr can't update itself".into(),
            ));
        }
    };
    let folder = folder.ok_or_else(|| Error::Other("couldn't find Raptr's folder".into()))?;
    let probe = folder.join(".raptr-update-check");
    std::fs::write(&probe, b"")
        .map_err(|e| Error::Other(format!("can't write to {}: {e}", folder.display())))?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

/// Downloads the update into `<data>/cache/updates` and checks its SHA-256.
pub async fn fetch(http: &reqwest::Client, paths: &Paths, asset: &Asset) -> Result<PathBuf> {
    let name = asset
        .file_name()
        .ok_or_else(|| Error::Other("the update has an odd file name".into()))?;
    let dest = super::cache_dir(paths).join(name);
    let checksum = Checksum::Sha256(asset.sha256.clone());
    download(http, &asset.url, Some(&checksum), &dest, |_| {}).await?;
    Ok(dest)
}

/// Puts the downloaded update in place and arranges for the new version to start once
/// this process exits. The caller quits right after.
pub fn apply(method: &Method, file: &Path) -> Result<()> {
    match method {
        Method::MacApp(app) => {
            mac::replace_app(app, file)?;
            relaunch_after_exit(&[OsArg::from("/usr/bin/open"), app.as_os_str().into()])
        }
        Method::WindowsInstaller => run_installer_after_exit(file),
        Method::AppImage(image) => {
            replace_file(image, file)?;
            relaunch_after_exit(&[image.as_os_str().into()])
        }
        Method::Page => Err(Error::Other(
            "this copy of Raptr can't update itself".into(),
        )),
    }
}

type OsArg = std::ffi::OsString;

/// Copies `new` beside `target` and renames it over it, keeping it executable.
pub fn replace_file(target: &Path, new: &Path) -> Result<()> {
    let mut staged = target.as_os_str().to_owned();
    staged.push(".new");
    let staged = PathBuf::from(staged);
    std::fs::copy(new, &staged).map_err(Error::io("copy", &staged))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
            .map_err(Error::io("make executable", &staged))?;
    }
    std::fs::rename(&staged, target).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        Error::io("replace", target)(e)
    })
}

/// Waits (in a small shell that outlives us) for this process to exit, then runs
/// `command`.
#[cfg(unix)]
fn relaunch_after_exit(command: &[OsArg]) -> Result<()> {
    use std::os::unix::process::CommandExt as _;
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while kill -0 "$0" 2>/dev/null; do sleep 0.2; done; exec "$@""#)
        .arg(std::process::id().to_string())
        .args(command)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| Error::Other(format!("couldn't arrange the restart: {e}")))?;
    Ok(())
}

#[cfg(not(unix))]
fn relaunch_after_exit(_: &[OsArg]) -> Result<()> {
    Err(Error::Other("not supported here".into()))
}

#[cfg(windows)]
fn run_installer_after_exit(installer: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Paths travel in environment variables, so nothing needs quoting.
    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "try { Wait-Process -Id $env:RAPTR_PID -ErrorAction Stop } catch {}; \
             Start-Process -FilePath $env:RAPTR_INSTALLER -ArgumentList '/P','/R'",
        ])
        .env("RAPTR_PID", std::process::id().to_string())
        .env("RAPTR_INSTALLER", installer)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| Error::Other(format!("couldn't start the installer: {e}")))?;
    Ok(())
}

#[cfg(not(windows))]
fn run_installer_after_exit(_: &Path) -> Result<()> {
    Err(Error::Other("not supported here".into()))
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use crate::{Error, Result};

    fn run(command: &mut Command) -> Result<()> {
        let output = command
            .output()
            .map_err(|e| Error::Other(format!("couldn't run {command:?}: {e}")))?;
        if output.status.success() {
            return Ok(());
        }
        Err(Error::Other(format!(
            "{:?} failed: {}",
            command.get_program(),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }

    /// Copies the app out of `dmg` beside `app`, then swaps the two.
    pub fn replace_app(app: &Path, dmg: &Path) -> Result<()> {
        let folder = app
            .parent()
            .ok_or_else(|| Error::Other("couldn't find the app's folder".into()))?;
        let mount = dmg.with_extension("mount");
        let _ = std::fs::create_dir_all(&mount);
        run(Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount)
            .arg(dmg))?;
        let staged = folder.join(".Raptr-update.app");
        let copied = copy_app(&mount, &staged);
        let _ = run(Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&mount));
        let _ = std::fs::remove_dir(&mount);
        copied?;
        let swapped = swap(&staged, app);
        // `staged` now holds the old app (or the new one, if the swap failed).
        let _ = std::fs::remove_dir_all(&staged);
        swapped
    }

    fn copy_app(mount: &Path, staged: &PathBuf) -> Result<()> {
        let new_app = std::fs::read_dir(mount)
            .map_err(Error::io("read", mount))?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .ok_or_else(|| Error::Other("the update's disk image has no app in it".into()))?;
        if staged.exists() {
            std::fs::remove_dir_all(staged).map_err(Error::io("remove", staged))?;
        }
        // `ditto` keeps the bundle's signature, links and attributes intact.
        run(Command::new("/usr/bin/ditto").arg(&new_app).arg(staged))
    }

    /// Exchanges two paths in one step (`renamex_np` with `RENAME_SWAP`), so there is no
    /// moment without an app.
    fn swap(a: &Path, b: &Path) -> Result<()> {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt as _;
        let c = |p: &Path| {
            CString::new(p.as_os_str().as_bytes()).map_err(|e| Error::Other(e.to_string()))
        };
        let (ca, cb) = (c(a)?, c(b)?);
        // SAFETY: both are valid NUL-terminated paths that live across the call.
        let rc = unsafe { libc::renamex_np(ca.as_ptr(), cb.as_ptr(), libc::RENAME_SWAP) };
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::io("replace", b)(std::io::Error::last_os_error()))
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod mac {
    use std::path::Path;

    use crate::{Error, Result};

    pub fn replace_app(_: &Path, _: &Path) -> Result<()> {
        Err(Error::Other("not supported here".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_replaced_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Raptr.AppImage");
        let new = dir.path().join("download");
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        replace_file(&target, &new).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(!dir.path().join("Raptr.AppImage.new").exists());
    }
}

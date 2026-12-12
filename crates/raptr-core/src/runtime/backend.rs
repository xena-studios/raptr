//! How a server's process runs: [`Backend::Native`] (a normal process) or
//! [`Backend::Docker`] (a container). The supervisor sees the same calls for both.

use std::path::PathBuf;
use std::process::Stdio;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::catalog::recipe::{Protocol, StopSignal};
use crate::{Error, Result};

/// What to run.
pub(crate) struct Launch {
    /// The command line, already templated into separate arguments. Empty when a
    /// Docker image runs the command itself from `STARTUP` (Pterodactyl eggs).
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    /// Extra environment: the recipe's variables, plus `STARTUP`, `SERVER_PORT`, …
    pub env: Vec<(String, String)>,
    pub ports: Vec<(u16, Protocol)>,
    /// Of `ports`, the admin ones (RCON): Docker publishes them on this computer only.
    pub local_ports: Vec<u16>,
    pub memory_mb: Option<u64>,
    /// Docker: the database hosts' networks to join, besides the default one.
    pub networks: Vec<String>,
}

pub(crate) enum Backend {
    Native,
    Docker {
        docker: bollard::Docker,
        image: String,
        /// `linux/amd64` for an Intel-only egg run under emulation.
        platform: Option<String>,
        container: String,
    },
}

pub(crate) struct Spawned {
    pub stdin: Box<dyn AsyncWrite + Send + Unpin>,
    pub stdout: Box<dyn AsyncRead + Send + Unpin>,
    pub stderr: Box<dyn AsyncRead + Send + Unpin>,
    pub child: ServerChild,
}

/// How the server exited. `code` is `None` when a signal ended it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Exit {
    pub code: Option<i64>,
}

impl Exit {
    pub fn success(self) -> bool {
        self.code == Some(0)
    }
}

/// Windows: run a console program with a hidden console instead of a console window
/// (the app itself has none).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A command for a helper program (SteamCMD, an installer, `java -version`). On
/// Windows it runs without popping up a console window.
pub(crate) fn helper_command(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

impl Backend {
    pub async fn spawn(self, launch: &Launch) -> Result<Spawned> {
        match self {
            Backend::Native => native::spawn(launch),
            Backend::Docker {
                docker,
                image,
                platform,
                container,
            } => {
                crate::runtime::docker::spawn(
                    docker,
                    &image,
                    platform.as_deref(),
                    &container,
                    launch,
                )
                .await
            }
        }
    }
}

pub(crate) enum ServerChild {
    Native(native::NativeChild),
    Docker(crate::runtime::docker::DockerChild),
}

impl ServerChild {
    pub fn pid(&self) -> Option<u32> {
        match self {
            ServerChild::Native(c) => c.pid(),
            ServerChild::Docker(_) => None,
        }
    }

    /// The container, for stats.
    pub fn container(&self) -> Option<(bollard::Docker, String)> {
        match self {
            ServerChild::Native(_) => None,
            ServerChild::Docker(c) => Some((c.docker.clone(), c.name.clone())),
        }
    }

    pub async fn wait(&mut self) -> std::io::Result<Exit> {
        match self {
            ServerChild::Native(c) => c.wait().await.map(|s| Exit {
                code: s.code().map(i64::from),
            }),
            ServerChild::Docker(c) => c.wait().await,
        }
    }

    /// Ends the server and everything it started.
    pub fn kill_tree(&mut self) {
        match self {
            ServerChild::Native(c) => c.kill_tree(),
            ServerChild::Docker(c) => c.kill("SIGKILL"),
        }
    }

    /// A stop signal: how some servers (eggs with `stop: ^C` or `^SIGTERM`) want to be
    /// stopped.
    pub fn signal(&mut self, signal: StopSignal) {
        match self {
            ServerChild::Native(c) => c.signal(signal),
            ServerChild::Docker(c) => c.kill(signal.name()),
        }
    }
}

mod native {
    use super::*;
    use tokio::process::Command;

    pub(crate) struct NativeChild {
        child: tokio::process::Child,
        /// Taken at spawn: tokio forgets the PID once the process has been waited on,
        /// but its process group can outlive it.
        #[cfg_attr(not(unix), allow(dead_code))]
        group: Option<u32>,
        /// Every process the server starts is in this job, and closing the job's last
        /// handle (including when Raptr itself crashes) ends them all.
        #[cfg(windows)]
        job: Option<windows_job::Job>,
    }

    pub(super) fn spawn(launch: &Launch) -> Result<Spawned> {
        let (program, args) = launch
            .argv
            .split_first()
            .ok_or_else(|| Error::Other("the server has no start command".into()))?;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .envs(launch.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&launch.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        {
            // Its own process group, so killing the group gets any children too.
            cmd.process_group(0);
            #[cfg(target_os = "linux")]
            // SAFETY: prctl is async-signal-safe; this runs between fork and exec.
            unsafe {
                cmd.pre_exec(|| {
                    // If Raptr dies, the kernel ends the server too.
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                    Ok(())
                });
            }
        }
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().map_err(Error::io("start", program))?;

        #[cfg(windows)]
        let job = match windows_job::Job::for_child(&child) {
            Ok(job) => Some(job),
            Err(e) => {
                tracing::warn!("couldn't put the server in a job object: {e}");
                None
            }
        };

        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        Ok(Spawned {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
            child: ServerChild::Native(NativeChild {
                group: child.id(),
                child,
                #[cfg(windows)]
                job,
            }),
        })
    }

    impl NativeChild {
        pub fn pid(&self) -> Option<u32> {
            self.child.id()
        }

        pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
            self.child.wait().await
        }

        pub fn signal(&mut self, signal: StopSignal) {
            #[cfg(unix)]
            if let Some(pid) = self.group {
                // SAFETY: plain syscall to our own child process group.
                unsafe {
                    libc::kill(-(pid as i32), signal.number());
                }
            }
            // Windows has no signals: Ctrl-C (the gentlest) goes to the server's hidden
            // console. If that fails, it's killed.
            #[cfg(windows)]
            if signal == StopSignal::Kill {
                self.kill_tree();
            } else if let Some(pid) = self.child.id()
                && let Err(e) = windows_job::send_ctrl_c(pid)
            {
                tracing::warn!("couldn't send Ctrl-C to the server: {e}");
                self.kill_tree();
            }
        }

        pub fn kill_tree(&mut self) {
            #[cfg(unix)]
            if let Some(pid) = self.group {
                // SAFETY: plain syscall; a negative pid targets the process group we made.
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGKILL);
                }
            }
            #[cfg(windows)]
            if let Some(job) = &self.job {
                job.terminate();
            }
            let _ = self.child.start_kill();
        }
    }

    #[cfg(windows)]
    mod windows_job {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Mutex, Once};

        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, CTRL_C_EVENT, FreeConsole,
            GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
        };
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        };
        use windows_sys::core::BOOL;

        pub struct Job(HANDLE);

        // SAFETY: a job handle can be used from any thread.
        unsafe impl Send for Job {}
        // SAFETY: the job API is thread-safe; `Job` only terminates and closes the handle.
        unsafe impl Sync for Job {}

        impl Job {
            pub fn for_child(child: &tokio::process::Child) -> std::io::Result<Job> {
                let process = child
                    .raw_handle()
                    .ok_or_else(|| std::io::Error::other("the process already exited"))?;
                // SAFETY: standard job object setup; every handle is checked.
                unsafe {
                    let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                    if job.is_null() {
                        return Err(std::io::Error::last_os_error());
                    }
                    let job = Job(job);
                    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    if SetInformationJobObject(
                        job.0,
                        JobObjectExtendedLimitInformation,
                        &info as *const _ as *const _,
                        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    ) == 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                    if AssignProcessToJobObject(job.0, process as HANDLE) == 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(job)
                }
            }

            pub fn terminate(&self) {
                // SAFETY: the handle is valid for the life of `self`.
                unsafe {
                    TerminateJobObject(self.0, 1);
                }
            }
        }

        /// Set while we raise Ctrl-C in a server's console, so our own handler swallows
        /// the copy we get from being attached to it.
        static SENDING: AtomicBool = AtomicBool::new(false);

        unsafe extern "system" fn swallow_ours(_ctrl: u32) -> BOOL {
            BOOL::from(SENDING.swap(false, Ordering::SeqCst))
        }

        /// Sends Ctrl-C to `pid`. A console program started with `CREATE_NO_WINDOW`
        /// still has a (hidden) console: attach to it, raise Ctrl-C there, and go
        /// back to our own console, if we had one (the CLI does, the app doesn't).
        pub fn send_ctrl_c(pid: u32) -> std::io::Result<()> {
            static LOCK: Mutex<()> = Mutex::new(());
            static HANDLER: Once = Once::new();
            let _one_at_a_time = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            // SAFETY: plain console API calls; the lock keeps them from interleaving.
            unsafe {
                HANDLER.call_once(|| {
                    SetConsoleCtrlHandler(Some(swallow_ours), 1);
                });
                let had_console = FreeConsole() != 0;
                let result = if AttachConsole(pid) == 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    SENDING.store(true, Ordering::SeqCst);
                    let sent = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0;
                    let result = if sent {
                        Ok(())
                    } else {
                        SENDING.store(false, Ordering::SeqCst);
                        Err(std::io::Error::last_os_error())
                    };
                    FreeConsole();
                    result
                };
                if had_console {
                    AttachConsole(ATTACH_PARENT_PROCESS);
                }
                result
            }
        }

        impl Drop for Job {
            fn drop(&mut self) {
                // SAFETY: closing our own handle once.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }
}

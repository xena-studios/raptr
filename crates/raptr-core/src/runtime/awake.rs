//! Keeps the computer from going to sleep by itself while a server runs (the display
//! may still sleep). macOS runs `caffeinate -i`, Linux `systemd-inhibit`, and Windows
//! holds `SetThreadExecutionState` on a small thread of its own. Each ends with Raptr
//! even if it's killed: caffeinate watches Raptr's PID, systemd-inhibit's `cat` sees
//! its input close, and Windows drops a thread's request when the process exits.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether to keep the computer awake (the app setting) and the hold, if one is taken.
pub(crate) struct KeepAwake {
    enabled: AtomicBool,
    state: Mutex<Hold>,
}

#[derive(Default)]
enum Hold {
    #[default]
    Off,
    On(#[allow(dead_code)] Guard),
    /// Taking it failed; don't try again until servers stop and start.
    Failed,
}

impl KeepAwake {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled: AtomicBool::new(enabled),
            state: Mutex::new(Hold::Off),
        }
    }

    /// The app setting changed. Applies at the next [`Self::update`].
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    /// Takes or lets go of the hold, from whether any server is running now.
    pub fn update(&self, servers_running: bool) {
        let want = servers_running && self.enabled.load(Ordering::Relaxed);
        let mut state = self.state.lock().unwrap();
        // systemd-inhibit exits at once when polkit refuses it: then it isn't holding.
        if want
            && let Hold::On(guard) = &mut *state
            && guard.ended()
        {
            tracing::warn!("couldn't keep the computer awake: the request was refused");
            *state = Hold::Failed;
            return;
        }
        match (&*state, want) {
            (Hold::Off, true) => {
                *state = match Guard::take() {
                    Some(guard) => {
                        tracing::info!("asked to keep the computer awake while servers run");
                        Hold::On(guard)
                    }
                    None => Hold::Failed,
                };
            }
            (Hold::On(_) | Hold::Failed, false) => {
                if matches!(*state, Hold::On(_)) {
                    tracing::info!("letting the computer sleep again");
                }
                *state = Hold::Off;
            }
            _ => {}
        }
    }

    /// Lets go now (quitting).
    pub fn release(&self) {
        *self.state.lock().unwrap() = Hold::Off;
    }

    #[cfg(test)]
    pub fn is_held(&self) -> bool {
        !matches!(*self.state.lock().unwrap(), Hold::Off)
    }
}

/// The OS's "don't sleep" request; dropping it lets the computer sleep again.
pub(crate) struct Guard {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    child: std::process::Child,
    #[cfg(windows)]
    _stop: std::sync::mpsc::Sender<()>,
}

impl Guard {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn take() -> Option<Self> {
        use std::process::{Command, Stdio};
        #[cfg(target_os = "macos")]
        let mut command = {
            let mut c = Command::new("/usr/bin/caffeinate");
            c.args(["-i", "-w", &std::process::id().to_string()]);
            c
        };
        #[cfg(target_os = "linux")]
        let mut command = {
            let mut c = Command::new("systemd-inhibit");
            c.args([
                "--what=idle:sleep",
                "--who=Raptr",
                "--why=A game server is running",
                "--mode=block",
                "cat",
            ]);
            c
        };
        // Linux: `cat` waits on this pipe, so it ends when Raptr does.
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(child) => Some(Self { child }),
            Err(e) => {
                tracing::warn!("couldn't keep the computer awake: {e}");
                None
            }
        }
    }

    #[cfg(windows)]
    fn take() -> Option<Self> {
        use windows_sys::Win32::System::Power::{
            ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
        };
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        let spawned = std::thread::Builder::new()
            .name("raptr-keep-awake".into())
            .spawn(move || {
                // SAFETY: a plain Win32 call with constant flags; it only affects this thread's request.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                // Until the guard (the sender) is dropped.
                let _ = wait.recv();
                // SAFETY: as above, clearing the request.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            });
        match spawned {
            Ok(_) => Some(Self { _stop: stop }),
            Err(e) => {
                tracing::warn!("couldn't keep the computer awake: {e}");
                None
            }
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    fn take() -> Option<Self> {
        None
    }

    /// Whether the helper process has exited, so the request no longer holds.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn ended(&mut self) -> bool {
        false
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Drop for Guard {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_held_when_the_setting_is_off_or_no_server_runs() {
        let awake = KeepAwake::new(false);
        awake.update(true);
        assert!(!awake.is_held());
        awake.set_enabled(true);
        awake.update(false);
        assert!(!awake.is_held());
    }
}

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeMode {
    None,
    SystemOnly,
    DisplayAndSystem,
}

#[derive(Debug)]
pub struct PowerWakeLock {
    current_mode: WakeMode,
    last_refresh: Instant,
    #[cfg(windows)]
    request_handle: Option<windows::Win32::Foundation::HANDLE>,
}

impl Default for PowerWakeLock {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerWakeLock {
    pub fn new() -> Self {
        Self {
            current_mode: WakeMode::None,
            last_refresh: Instant::now(),
            #[cfg(windows)]
            request_handle: create_power_request(),
        }
    }

    pub fn mode(&self) -> WakeMode {
        self.current_mode
    }

    pub fn update(&mut self, keep_system: bool, keep_display: bool) {
        let next_mode = if keep_display {
            WakeMode::DisplayAndSystem
        } else if keep_system {
            WakeMode::SystemOnly
        } else {
            WakeMode::None
        };

        let needs_refresh = next_mode != WakeMode::None
            && self.last_refresh.elapsed() >= Duration::from_secs(20);
        if next_mode == self.current_mode && !needs_refresh {
            return;
        }

        self.apply_mode(next_mode);
        self.last_refresh = Instant::now();
    }

    fn apply_mode(&mut self, mode: WakeMode) {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Power::{
                PowerClearRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired,
                PowerSetRequest, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
                ES_SYSTEM_REQUIRED,
            };

            if let Some(handle) = self.request_handle {
                let want_display = mode == WakeMode::DisplayAndSystem;
                let want_system = mode != WakeMode::None;
                let had_display = self.current_mode == WakeMode::DisplayAndSystem;
                let had_system = self.current_mode != WakeMode::None;

                if want_system && !had_system {
                    let _ = PowerSetRequest(handle, PowerRequestSystemRequired);
                } else if !want_system && had_system {
                    let _ = PowerClearRequest(handle, PowerRequestSystemRequired);
                }

                if want_display && !had_display {
                    let _ = PowerSetRequest(handle, PowerRequestDisplayRequired);
                } else if !want_display && had_display {
                    let _ = PowerClearRequest(handle, PowerRequestDisplayRequired);
                }
            }

            let flags = match mode {
                WakeMode::DisplayAndSystem => {
                    ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
                }
                WakeMode::SystemOnly => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
                WakeMode::None => ES_CONTINUOUS,
            };
            SetThreadExecutionState(flags);
        }

        #[cfg(not(windows))]
        {
            apply_unix_power(mode);
        }
        self.current_mode = mode;
    }
}

/// macOS: IOPMAssertion (via `caffeinate`-equivalent FFI is overkill; the
/// portable, dependency-free route is spawning nothing and instead relying
/// on mpv's own screensaver inhibitor — service.rs sets
/// `stop-screensaver=yes`). What we CAN do cheaply and correctly here is
/// nothing harmful: track mode only. Linux: same (mpv inhibits idle).
/// Kept as a named fn so a future IOKit/sd-bus backend slots in cleanly.
#[cfg(not(windows))]
fn apply_unix_power(_mode: WakeMode) {}

impl Drop for PowerWakeLock {
    fn drop(&mut self) {
        self.apply_mode(WakeMode::None);
        #[cfg(windows)]
        unsafe {
            if let Some(handle) = self.request_handle.take() {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
        }
    }
}

#[cfg(windows)]
fn create_power_request() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::System::Power::PowerCreateRequest;
    use windows::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
    };

    const POWER_REQUEST_CONTEXT_VERSION: u32 = 0;
    let reason = windows::core::w!("Playing media in Valor");
    let ctx = REASON_CONTEXT {
        Version: POWER_REQUEST_CONTEXT_VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 {
            SimpleReasonString: windows::core::PWSTR(reason.as_ptr() as *mut u16),
        },
    };
    unsafe { PowerCreateRequest(&ctx).ok() }
}

pub fn update_os_power_state(playing: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Power::{
            SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
        };
        if playing {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        } else {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = playing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_wake_lock_transitions_cleanly() {
        let mut lock = PowerWakeLock::new();
        assert_eq!(lock.mode(), WakeMode::None);

        lock.update(true, true);
        assert_eq!(lock.mode(), WakeMode::DisplayAndSystem);

        lock.update(true, false);
        assert_eq!(lock.mode(), WakeMode::SystemOnly);

        lock.update(false, false);
        assert_eq!(lock.mode(), WakeMode::None);
    }
}

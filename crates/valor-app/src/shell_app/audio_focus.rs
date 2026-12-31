use super::{egui, PlaybackState, PlayerCommand, ValorShellApp};
use std::collections::HashSet;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

// AudioHardware.h: AudioObjectPropertyAddress, global scope, main element.
#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32, address: *const Address, qualifier_size: u32,
        qualifier: *const std::ffi::c_void, bytes: *mut u32, data: *mut std::ffi::c_void,
    ) -> i32;
}

fn read(object: u32, property: &[u8; 4], output: &mut [u32]) -> Result<usize, i32> {
    let address = Address {
        selector: u32::from_be_bytes(*property),
        scope: u32::from_be_bytes(*b"glob"),
        element: 0,
    };
    let mut bytes = std::mem::size_of_val(output) as u32;
    // SAFETY: the selectors below return UInt32 arrays, UInt32 or pid_t (32 bits).
    // Core Audio receives the exact writable capacity and retains no pointers.
    let status = unsafe {
        AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut bytes,
            output.as_mut_ptr().cast())
    };
    if status != 0 { return Err(status); }
    if bytes % 4 != 0 || bytes as usize > std::mem::size_of_val(output) { return Err(-1); }
    Ok(bytes as usize / 4)
}

fn outputs() -> Result<HashSet<u32>, i32> {
    let mut objects = [0; 4096];
    let count = read(1, b"prs#", &mut objects)?;
    let mut active = HashSet::new();
    for &object in &objects[..count] {
        let mut value = [0];
        // A process can disappear during enumeration. Discard incomplete
        // samples so a transient lookup failure cannot create a false start.
        if read(object, b"piro", &mut value)? != 1 { return Err(-1); }
        if value[0] == 0 { continue; }
        if read(object, b"ppid", &mut value)? != 1 { return Err(-1); }
        if value[0] > 0 && value[0] != std::process::id() {
            active.insert(value[0]);
        }
    }
    Ok(active)
}

#[derive(Default)]
struct Activity(Option<HashSet<u32>>);

impl Activity {
    fn started(&mut self, current: HashSet<u32>) -> bool {
        let started = self.0.as_ref().is_some_and(|old| !current.is_subset(old));
        self.0 = Some(current);
        started
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Target {
    Player(u64),
    Music,
}

#[derive(Default)]
pub(super) struct Monitor {
    target: Option<Target>,
    pending: Arc<AtomicBool>,
}

impl Monitor {
    fn poll(&mut self, target: Option<Target>, ctx: &egui::Context) -> bool {
        if self.target == target {
            return target.is_some() && self.pending.swap(false, Ordering::Acquire);
        }
        self.target = target;
        // Replacing the signal retires the old worker and any late pause.
        self.pending = Arc::default();
        let Some(token) = target else { return false };
        let signal = Arc::downgrade(&self.pending);
        let wake = ctx.clone();
        tracing::debug!(?token, "Watching for other audio output");
        let result = std::thread::Builder::new().name("valor-audio-focus".into()).spawn(move || {
            let mut activity = Activity::default();
            let mut failed = false;
            while signal.strong_count() != 0 {
                match outputs() {
                    Ok(current) => {
                        failed = false;
                        if activity.started(current) {
                            if let Some(flag) = signal.upgrade() {
                                flag.store(true, Ordering::Release);
                                wake.request_repaint();
                            }
                        }
                    }
                    Err(status) => {
                        if !failed {
                            tracing::warn!(?token, status, "Core Audio output activity unavailable");
                        }
                        failed = true;
                    }
                }
                std::thread::sleep(if failed { Duration::from_secs(5) } else { Duration::from_millis(400) });
            }
        });
        if let Err(error) = result {
            tracing::warn!(?token, %error, "Could not start audio activity monitor");
        }
        false
    }
}

impl ValorShellApp {
    pub(super) fn check_other_audio(&mut self, ctx: &egui::Context) {
        let target = if self.state.settings.vlc_defaults.pause_other_audio {
            let snapshot = self.player.snapshot();
            let snap = snapshot.read();
            if snap.state == PlaybackState::Playing {
                Some(Target::Player(snap.token))
            } else {
                self.music.playing().then_some(Target::Music)
            }
        } else { None };
        if !self.audio_focus.poll(target, ctx) { return; }
        tracing::debug!(?target, "Pausing for other audio output");
        match target {
            Some(Target::Player(token)) => {
                if let Err(error) = self.player.send(PlayerCommand::Pause { token }) {
                    tracing::warn!(token, %error, "Could not pause for other audio output");
                }
            }
            Some(Target::Music) => self.music.toggle(),
            None => {}
        }
    }
}

#[test]
fn vlc_audio_focus_transitions() {
    let mut activity = Activity::default();
    assert!(!activity.started(HashSet::from([1])));
    assert!(activity.started(HashSet::from([1, 2])));
    assert!(!activity.started(HashSet::from([1, 2])));
    assert!(!activity.started(HashSet::from([2])));
    assert!(activity.started(HashSet::from([1])));
    let mut prefs: valor_core::settings::PlaybackDefaults = serde_json::from_str("{}").unwrap();
    assert!(!prefs.pause_other_audio);
    prefs.pause_other_audio = true;
    let saved = serde_json::to_string(&prefs).unwrap();
    assert_eq!(serde_json::from_str::<valor_core::settings::PlaybackDefaults>(&saved).unwrap(), prefs);
    let ctx = egui::Context::default();
    let mut monitor = Monitor { target: Some(Target::Player(7)), ..Default::default() };
    monitor.pending.store(true, Ordering::Release);
    assert!(monitor.poll(Some(Target::Player(7)), &ctx));
    assert!(!monitor.poll(Some(Target::Player(7)), &ctx));
    monitor.pending.store(true, Ordering::Release);
    assert!(!monitor.poll(None, &ctx));
    assert!(!monitor.pending.load(Ordering::Acquire));
}

#[test]
fn vlc_audio_focus_native_query() {
    assert!(!outputs().unwrap().contains(&std::process::id()));
}

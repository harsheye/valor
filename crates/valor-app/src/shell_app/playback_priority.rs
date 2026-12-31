use std::{cell::RefCell, ffi::c_void, ptr::NonNull};
use valor_core::settings::Settings;
use valor_player::PlaybackState;

unsafe extern "C" {
    fn valor_begin_playback_priority() -> *mut c_void;
    fn valor_end_playback_priority(token: *mut c_void);
}

struct Activity(NonNull<c_void>);

impl Drop for Activity {
    fn drop(&mut self) {
        // The retained Foundation token has exactly one owner.
        unsafe { valor_end_playback_priority(self.0.as_ptr()) };
        tracing::debug!("Released playback latency priority");
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Activity>> = const { RefCell::new(None) };
}

pub(super) fn stop() {
    ACTIVE.with_borrow_mut(|slot| *slot = None);
}

pub(super) fn update(settings: &Settings, state: PlaybackState, music: bool) {
    if settings.skin_id != "vlc" || !settings.vlc_window.playback_latency_critical
        || !(music || state == PlaybackState::Playing)
    {
        stop();
        return;
    }
    ACTIVE.with_borrow_mut(|slot| {
        if slot.is_none() {
            // The bridge transfers a retained token on success.
            *slot = NonNull::new(unsafe { valor_begin_playback_priority() }).map(Activity);
            if slot.is_some() {
                tracing::debug!("Requested playback latency priority");
            } else {
                tracing::warn!("macOS returned no playback activity token");
            }
        }
    });
}

#[test]
fn vlc_native_playback_latency_lifecycle() {
    use PlaybackState::*;
    let token = || ACTIVE.with_borrow(|slot| slot.as_ref().map(|activity| activity.0));
    let mut prefs = Settings::default();
    prefs.skin_id = "vlc".into();
    update(&prefs, Playing, false);
    assert!(token().is_none());
    prefs.vlc_window.playback_latency_critical = true;
    update(&prefs, Playing, false);
    let first = token().unwrap();
    update(&prefs, Playing, false);
    assert_eq!(token(), Some(first));
    update(&prefs, Paused, false);
    assert!(token().is_none());
    update(&prefs, Idle, true);
    assert!(token().is_some());
    prefs.skin_id = "default".into();
    update(&prefs, Idle, true);
    assert!(token().is_none());
}

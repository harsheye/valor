use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{NSScreen, NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use valor_core::settings::Settings;

fn window(frame: &eframe::Frame) -> Option<Retained<NSWindow>> {
    let _main = MainThreadMarker::new()?;
    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else { return None };
    // The borrowed handle keeps eframe's NSView alive for this main-thread call.
    let view = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

fn alpha(settings: &Settings, pip: bool) -> f64 {
    if settings.skin_id == "vlc" && !pip {
        f64::from(settings.vlc_window.opacity.clamp(10, 100)) / 100.
    } else { 1. }
}

pub(super) fn opacity(frame: &eframe::Frame, settings: &Settings, pip: bool) {
    let Some(window) = window(frame) else { return };
    let value = alpha(settings, pip);
    if (window.alphaValue() - value).abs() > 0.001 {
        window.setAlphaValue(value);
    }
}

pub(super) fn prepare_fullscreen(frame: &eframe::Frame, settings: &Settings) {
    if settings.skin_id != "vlc" || !settings.vlc_window.primary_fullscreen { return; }
    let Some(main) = MainThreadMarker::new() else { return };
    let Some(window) = window(frame) else {
        tracing::warn!("Primary fullscreen requested without a native window");
        return;
    };
    let Some(primary) = NSScreen::screens(main).firstObject() else { return };
    if window.screen().is_some_and(|screen| std::ptr::eq(&*screen, &*primary)) { return; }
    let bounds = primary.visibleFrame();
    let mut rect = window.frame();
    rect.size.width = rect.size.width.min(bounds.size.width);
    rect.size.height = rect.size.height.min(bounds.size.height);
    rect.origin.x = bounds.origin.x + (bounds.size.width - rect.size.width) / 2.;
    rect.origin.y = bounds.origin.y + (bounds.size.height - rect.size.height) / 2.;
    tracing::debug!("Moving playback window to primary display");
    window.setFrame_display(rect, true);
}

#[test]
fn vlc_window_opacity_is_bounded_and_scoped() {
    let mut settings = Settings::default();
    settings.skin_id = "vlc".into();
    settings.vlc_window.opacity = 0;
    assert_eq!(alpha(&settings, false), 0.1);
    settings.vlc_window.opacity = 55;
    assert_eq!(alpha(&settings, false), 0.55);
    assert_eq!(alpha(&settings, true), 1.);
    settings.skin_id = "netflix".into();
    assert_eq!(alpha(&settings, false), 1.);
}

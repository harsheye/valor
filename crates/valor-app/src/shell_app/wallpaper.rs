use egui_glow::glow::{self, HasContext};
use std::cell::Cell;
use valor_core::settings::Settings;
use valor_player::{PlaybackState, PlayerSnapshot};

#[derive(Clone, Copy)]
struct Frame {
    token: u64,
    fbo: glow::NativeFramebuffer,
    width: i32,
    height: i32,
}

// eframe's immediate viewports share one GL context on the UI thread.
// Borrow the last completed player frame, never a library preview or UI texture.
thread_local! {
    static FRAME: Cell<Option<Frame>> = const { Cell::new(None) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
    static PAUSED_TOKEN: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(super) fn clear() {
    FRAME.set(None);
}

pub(super) fn remember(token: u64, name: i32, width: i32, height: i32) {
    FRAME.set(std::num::NonZeroU32::new(name as u32).map(|name| Frame {
        token, fbo: glow::NativeFramebuffer(name), width, height,
    }));
}

fn eligible(settings: &Settings, snap: &PlayerSnapshot) -> bool {
    settings.skin_id == "vlc" && settings.vlc_window.desktop_wallpaper
        && settings.vlc_output.video && snap.video_width > 0 && snap.video_height > 0
        && matches!(snap.state, PlaybackState::Playing | PlaybackState::Paused)
}

fn current(token: u64) -> Option<Frame> {
    FRAME.get().filter(|frame| frame.token == token)
}

pub(super) fn show(ctx: &egui::Context, settings: &Settings, snap: &PlayerSnapshot) {
    if ctx.embed_viewports() || !eligible(settings, snap) {
        PAUSED_TOKEN.set(None);
        FAILED.set(false);
        return;
    }
    if FAILED.get() { return; }
    let token = snap.token;
    if snap.state == PlaybackState::Paused {
        // The desktop pass precedes player paint. Allow one more pass to
        // present the last frame even when the playback clock just stopped.
        if PAUSED_TOKEN.replace(Some(token)) != Some(token) { ctx.request_repaint(); }
    } else {
        PAUSED_TOKEN.set(None);
    }
    if current(token).is_none() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let builder = egui::ViewportBuilder::default()
        .with_title("Valor Desktop Video")
        .with_decorations(false).with_active(false).with_mouse_passthrough(true)
        .with_resizable(false).with_window_level(egui::WindowLevel::AlwaysOnBottom);
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("valor_desktop_video"), builder, |ui, _| {
        let rect = ui.max_rect();
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            let Some(frame) = current(token) else { return };
            unsafe extern "C" { fn valor_place_wallpaper() -> bool; }
            // AppKit checks both the main thread and the current GL window.
            if !unsafe { valor_place_wallpaper() } {
                if !FAILED.replace(true) {
                    tracing::warn!(token, "Desktop video disabled: native wallpaper window unavailable");
                }
                return;
            }
            let vp = info.viewport_in_pixels();
            let (w, h) = (vp.width_px, vp.height_px);
            if w <= 0 || h <= 0 { return; }
            let scale = (w as f64 / frame.width as f64).min(h as f64 / frame.height as f64);
            let x = (w - (scale * frame.width as f64).round() as i32) / 2;
            let y = (h - (scale * frame.height as f64).round() as i32) / 2;
            let gl = painter.gl();
            // The draw target is the current desktop viewport. Restore the read
            // binding before returning control to egui's painter.
            unsafe {
                let old = gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(frame.fbo));
                gl.blit_framebuffer(0, 0, frame.width, frame.height, x, y, w-x, h-y,
                    glow::COLOR_BUFFER_BIT, glow::LINEAR);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER,
                    std::num::NonZeroU32::new(old as u32).map(glow::NativeFramebuffer));
            }
        });
        ui.painter().add(egui::PaintCallback { rect, callback: std::sync::Arc::new(callback) });
    });
}

#[test]
fn vlc_wallpaper_only_mirrors_current_video() {
    let mut settings = Settings::default();
    settings.skin_id = "vlc".into();
    let mut snap = PlayerSnapshot { token: 7, video_width: 640, video_height: 360,
        state: PlaybackState::Playing, ..Default::default() };
    assert!(!eligible(&settings, &snap));
    settings.vlc_window.desktop_wallpaper = true;
    assert!(eligible(&settings, &snap));
    remember(7, 42, 640, 360);
    assert!(current(7).is_some());
    assert!(current(8).is_none());
    clear();
    assert!(current(7).is_none());
    snap.state = PlaybackState::Paused;
    assert!(eligible(&settings, &snap));
    snap.state = PlaybackState::Idle;
    assert!(!eligible(&settings, &snap));
    snap.state = PlaybackState::Playing;
    snap.video_width = 0;
    assert!(!eligible(&settings, &snap));
    snap.video_width = 640;
    settings.skin_id = "netflix".into();
    assert!(!eligible(&settings, &snap));
}

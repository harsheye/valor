use super::{fit_window, PlayerCommand, PlayerService, PlaybackState};
use valor_core::settings::{Settings, VlcWindow};
use valor_player::PlayerSnapshot;

pub(super) fn id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("valor_vlc_playback")
}

pub(super) fn enabled(ctx: &egui::Context, settings: &Settings) -> bool {
    settings.skin_id == "vlc" && settings.vlc_window.detached_video && !ctx.embed_viewports()
}

// The synchronous callback borrows the same player, render bridge and queue.
// Only one viewport submits a video paint callback in each frame.
pub(super) fn show(
    ui: &mut egui::Ui,
    separate: bool,
    decorations: bool,
    mut draw: impl FnMut(&mut egui::Ui),
) {
    if !separate {
        draw(ui);
        return;
    }
    let builder = egui::ViewportBuilder::default()
        .with_title("Valor Player")
        .with_inner_size([1280., 720.])
        .with_min_inner_size([260., 146.])
        .with_decorations(decorations);
    ui.ctx().show_viewport_immediate(id(), builder, |child, _| draw(child));
}

pub(super) fn window_events(
    ctx: &egui::Context,
    window: &VlcWindow,
    snap: &PlayerSnapshot,
    player: &PlayerService,
) {
    let vp = ctx.input(|i| i.viewport().clone());
    let minimized = vp.minimized == Some(true);
    let key = egui::Id::unique("vlc_player_minimized");
    let was_minimized = ctx.data_mut(|d| {
        let old = d.get_temp::<bool>(key).unwrap_or(false);
        d.insert_temp(key, minimized);
        old
    });
    let token = snap.token;
    let video = snap.video_width > 0 && snap.video_height > 0;
    if minimized && !was_minimized && window.pause_minimized && video && snap.state == PlaybackState::Playing {
        if let Err(error) = player.send(PlayerCommand::Pause { token }) {
            tracing::warn!(token, %error, "Could not pause detached video");
        }
    }
    if minimized { return; }
    let focus = egui::Id::unique("vlc_player_focus");
    if snap.state == PlaybackState::Playing && window.focus_mode < 2 && (video || window.focus_mode != 0)
        && ctx.data(|d| d.get_temp::<u64>(focus)) != Some(token) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.data_mut(|d| d.insert_temp(focus, token));
    }
    let fit = egui::Id::unique("vlc_player_fit");
    if !window.fit_video {
        ctx.data_mut(|d| d.remove::<u64>(fit));
    } else if video && vp.fullscreen != Some(true) && vp.maximized != Some(true)
        && ctx.data(|d| d.get_temp::<u64>(fit)) != Some(token) {
        let pixels = egui::vec2(snap.video_width as f32, snap.video_height as f32);
        if let Some(size) = vp.monitor_size.and_then(|s| fit_window(pixels / ctx.pixels_per_point(), s)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.data_mut(|d| d.insert_temp(fit, token));
        }
    }
}

#[test]
fn vlc_detached_window_routes_one_shared_session() {
    let ctx = egui::Context::default();
    let mut settings = Settings::default();
    settings.skin_id = "vlc".into();
    ctx.set_embed_viewports(false);
    assert!(!enabled(&ctx, &settings));
    settings.vlc_window.detached_video = true;
    assert!(enabled(&ctx, &settings));
    settings.skin_id = "netflix".into();
    assert!(!enabled(&ctx, &settings));
    settings.skin_id = "vlc".into();
    // Simulate the native backend with a nested egui pass on the same thread.
    egui::Context::set_immediate_viewport_renderer(|ctx, mut viewport| {
        assert_eq!(viewport.ids.parent, egui::ViewportId::ROOT);
        let mut input = egui::RawInput::default();
        input.viewport_id = viewport.ids.this;
        input.viewports.entry(input.viewport_id).or_default().parent = Some(viewport.ids.parent);
        let mut out = ctx.run_ui(input, |child| (viewport.viewport_ui_cb)(child));
        out.textures_delta.clear();
    });
    let mut seen = Vec::new();
    for separate in [false, true, false] {
        let mut out = ctx.run_ui(Default::default(), |root| {
            show(root, separate, true, |ui| seen.push(ui.ctx().viewport_id()));
            assert_eq!(root.ctx().viewport_id(), egui::ViewportId::ROOT);
        });
        out.textures_delta.clear();
    }
    assert_eq!(seen, [egui::ViewportId::ROOT, id(), egui::ViewportId::ROOT]);
    ctx.set_embed_viewports(true);
    assert!(!enabled(&ctx, &settings));
}

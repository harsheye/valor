mod bar;
pub mod components;
mod customize;
pub mod data;
pub mod fonts;
pub mod gallery;
mod icon_data;
pub mod icons;
pub mod mini;
mod menus;
mod panels;
mod quick;
pub(crate) mod shortcuts;
pub(crate) mod catalog;
pub mod settings;
pub mod settings_pages;
pub mod languages;
mod slider_bar;
pub mod tokens;

use self::icons::{draw_vlc_icon, VlcIcon};
use self::tokens::{VlcPalette, VlcTokens};
use crate::player_controller::PlayerController;
use crate::player_ui::PlayerPanel;
use crate::skins::PlayerSkin;
use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Key, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use std::time::{Duration, Instant};

const ORANGE: Color32 = Color32::from_rgb(211, 121, 24);

#[derive(Clone, Default)]
struct VlcState {
    active_view: Option<(u64, Id, bool)>,
    prefs_synced: bool,
    start_compact: bool,
    seek_hold: Option<(f64, Instant)>,
    is_dragging_seek: bool,
    seek_preview: Option<f64>,
    seek_points_last_hover: Option<Instant>,
    last_mouse_move: Option<Instant>,
    pending_click: Option<(u64, Instant)>,
    wheel_delta: Vec2,
    wheel_volume: Option<(u64, f64, Instant)>,
    fs_top_bar_last_hover: Option<Instant>,
    playlist_open: bool,
    right_panel_tab: u8,
    selected_bookmark: Option<String>,
    queue_sort: Option<usize>,
    collapsed_folders: std::collections::HashSet<egui::Id>,
    quick_panel_open: bool,
    quick_panel_tab: u8,
    quick_advanced: Option<u8>,
    sleep_timer: Option<(usize, std::time::Instant)>,
    visualizer: usize,
    quick_options: quick::Options,
    quick_preset: Option<usize>,
    local_video_track: Option<Option<i64>>,
    local_audio_off: bool,
    editing_external: bool,
    queue_picker_open: bool,
    sidebar_open: bool,
    sidebar_section: u8,
    sidebar_folder: Option<std::path::PathBuf>,
    sidebar_playlist: Option<(String, String)>,
    properties_playlist_id: Option<String>,
    sidebar_music_view: Option<u8>,
    sidebar_music_group: Option<String>,
    sidebar_nav_back: Vec<(u8, Option<std::path::PathBuf>, Option<u8>)>,
    sidebar_nav_fwd: Vec<(u8, Option<std::path::PathBuf>, Option<u8>)>,
    sidebar_search_open: bool,
    sidebar_sort: u8,
    sidebar_grid: bool,
    profile_name: String,
    hide_chrome: bool,
    show_remaining: bool,
    playlist_filter: String,
    new_playlist: Option<String>,
    new_playlist_files: Vec<String>,
    preferences_tab: Option<usize>,
    color_grading_open: bool,
    meter: bool,
    status: bool,
    compact: bool,
    advanced: bool,
    custom_controls: Option<Vec<String>>,
    custom_controls_draft: Vec<String>,
    dialog: Option<menus::Dialog>,
    destination: f64,
    delays: [f64; 2],
    url: String,
    network_playlist_name: String,
    network_enqueue: bool,
    shortcut_editor: Option<shortcuts::Editor>,
    welcome_step: u8,
    last_tracks: Option<(u64, Option<i64>, Option<i64>)>,
    last_playing: Option<bool>,
    play_osd: Option<(bool, Instant)>,
    skipped: Option<(f64, Instant)>,
    osd: Option<(String, Instant)>,
    shortcut_osd: Option<(String, Instant)>,
    filename_osd: Option<(String, Instant)>,
    started_video: Option<u64>,
}

impl VlcState {
    fn toggle_chrome(&mut self, c: &mut PlayerController<'_>) {
        self.hide_chrome = !self.hide_chrome;
        self.playlist_open = false;
        self.quick_panel_open = false;
        self.color_grading_open = false;
        c.ui_state_mut().panel = None;
        c.ui_state_mut().subtitles_popup_open = false;
    }

    fn osd_push(&mut self, text: impl Into<String>) {
        self.osd = Some((text.into(), Instant::now()));
    }

    fn scroll_volume(&mut self, c: &mut PlayerController<'_>, amount: f32) {
        if !amount.is_finite() || amount == 0. { return; }
        let prefs = &c.ui_state().vlc_preferences;
        let direction = if prefs.input.reverse { -1. } else { 1. };
        let delta = f64::from(amount).clamp(-120., 120.) / 24.
            * f64::from(prefs.input.volume_step) * direction;
        let token = c.snapshot().token;
        // Player snapshots can lag several frames behind a trackpad gesture.
        let base = self.wheel_volume
            .filter(|(id, _, at)| *id == token && at.elapsed() < Duration::from_millis(200))
            .map_or(c.volume, |(_, v, _)| v);
        let target = (base + delta).clamp(0., f64::from(prefs.volume_limit).min(valor_player::MAX_VOLUME));
        let now = Instant::now();
        self.wheel_volume = Some((token, target, now));
        self.shortcut_osd = prefs.sub_style.osd_shortcuts
            .then(|| (format!("Volume {target:.0}%"), now));
        if target != base { c.set_volume(target); }
        if c.muted && target > 0. { c.set_muted(false); }
    }

    fn active_controls(&self) -> Vec<String> {
        let mut controls = self
            .custom_controls
            .as_ref()
            .filter(|list| !is_legacy_partial_controls(list))
            .cloned()
            .unwrap_or_else(bar::default_custom_controls);
        if !controls.iter().any(|id| id == "seek") {
            let pos = controls
                .iter()
                .position(|id| id == "mute" || id == "volume")
                .unwrap_or(controls.len() / 2);
            controls.insert(pos, "seek".to_string());
        }
        controls
            .into_iter()
            .take(bar::MAX_CUSTOM_CONTROLS)
            .collect()
    }
}

fn is_legacy_partial_controls(list: &[String]) -> bool {
    if list.is_empty() {
        return true;
    }
    const CORE: &[&str] = &["play", "prev", "next", "volume", "mute", "audio", "subtitles", "fullscreen"];
    !list.iter().any(|id| CORE.contains(&id.as_str()))
}

pub struct VlcSkin;

impl PlayerSkin for VlcSkin {
    fn id(&self) -> &'static str {
        "vlc"
    }

    fn name(&self) -> &'static str {
        "VLC Classic"
    }

    fn mount(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.insert_temp(Id::unique("vlc_skin_state"), VlcState::default());
        });
    }

    fn unmount(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.remove::<VlcState>(Id::unique("vlc_skin_state"));
        });
        ctx.set_cursor_icon(CursorIcon::Default);
    }

    fn render(&self, container: &mut Ui, controller: &mut PlayerController<'_>) {
        render_vlc(container, controller);
    }
}

use super::fmt_time;

pub(crate) fn palette_from_ctx(ctx: &egui::Context) -> VlcPalette {
    ctx.data(|data| data.get_temp(Id::unique("vlc_palette")))
        .unwrap_or_else(|| VlcPalette::resolve(ctx, "dark", ORANGE))
}

pub(crate) fn palette(ui: &Ui) -> VlcPalette {
    palette_from_ctx(ui.ctx())
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileView {
    zoom: f64,
    crop: String,
    aspect: String,
    panscan: f64,
    rotate: i64,
    hflip: bool,
    vflip: bool,
}

impl FileView {
    pub fn seed(&self, ctx: &egui::Context, path: &std::path::Path) {
        let mut view = self.clone();
        view.zoom = view.zoom.clamp(-1., 2.);
        view.panscan = view.panscan.clamp(0., 1.);
        if !matches!(view.rotate, 0 | 90 | 180 | 270) { view.rotate = 0; }
        for ratio in [&mut view.aspect, &mut view.crop] {
            if !matches!(ratio.as_str(), "auto" | "fill")
                && valor_core::settings::FramingDefaults::ratio(ratio).is_none() {
                *ratio = "auto".into();
            }
        }
        ctx.data_mut(|d| d.insert_temp(Id::unique(("vlc_file_view", path)), view));
    }

    pub fn capture(p: &crate::player_ui::PlayerUiState) -> Self {
        Self { zoom: p.view_zoom, crop: p.view_crop.clone(), aspect: p.view_aspect.clone(),
            panscan: p.view_panscan, rotate: p.view_rotate, hflip: p.view_hflip, vflip: p.view_vflip }
    }

    fn restore(self, p: &mut crate::player_ui::PlayerUiState) {
        p.view_zoom = self.zoom;
        p.view_crop = self.crop;
        p.view_aspect = self.aspect;
        p.view_panscan = self.panscan;
        p.view_rotate = self.rotate;
        p.view_hflip = self.hflip;
        p.view_vflip = self.vflip;
    }
}

fn sync_file_view(ctx: &egui::Context, state: &mut VlcState, c: &mut PlayerController<'_>) {
    let snap = c.snapshot();
    let Some(path) = snap.path.as_ref() else {
        state.active_view = None;
        return;
    };
    let token = snap.token;
    let key = Id::unique(("vlc_file_view", path));
    let ready = snap.video_width > 16 && snap.video_height > 16
        && matches!(snap.state, valor_player::PlaybackState::Playing | valor_player::PlaybackState::Paused);
    if !matches!(state.active_view, Some((t, k, _)) if t == token && k == key) {
        let view = ctx.data(|d| d.get_temp::<FileView>(key))
            .unwrap_or_else(|| FileView::capture(&crate::player_ui::PlayerUiState::default()));
        view.restore(c.ui_state_mut());
        state.active_view = Some((token, key, false));
    }
    if ready && state.active_view == Some((token, key, false)) {
        c.raw_command(valor_player::PlayerCommand::SetCrop { token, crop: c.ui_state().view_crop.clone() });
        c.raw_command(c.ui_state().viewing_options_command(c.snapshot()));
        state.active_view = Some((token, key, true));
    }
}

fn render_vlc(ui: &mut Ui, controller: &mut PlayerController<'_>) {
    let ctx = ui.ctx().clone();
    fonts::install_vlc_fonts(&ctx);
    let win_rect = ui.max_rect();
    let accent = controller
        .ui_state()
        .vlc_preferences
        .accent
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(ORANGE);
    let pal = VlcPalette::custom(
        &ctx,
        &controller.ui_state().vlc_preferences.appearance,
        accent,
        &controller.ui_state().vlc_preferences.skin,
    );
    let accent = pal.accent;
    ctx.data_mut(|data| {
        data.insert_temp(Id::unique("vlc_palette"), pal);
        data.insert_temp(Id::unique("vlc_player_accent"), accent);
    });

    let mut tk = VlcTokens::for_viewport(win_rect, accent);
    tk.track_bg = pal.input_bg;
    tk.seek_h = 10.;
    tk.seek_hover_h = 12.;

    let mut state = ctx
        .data(|d| d.get_temp::<VlcState>(Id::unique("vlc_skin_state")))
        .unwrap_or_default();

    sync_file_view(&ctx, &mut state, controller);
    let initial_view = FileView::capture(controller.ui_state());
    if let Some((_, deadline)) = state.sleep_timer {
        if let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) {
            ctx.request_repaint_after(remaining);
        } else {
            state.sleep_timer = None;
            if controller.playing {
                controller.pause();
            }
        }
    }

    state.status = controller.ui_state().vlc_preferences.stats_overlay;
    if !state.prefs_synced || state.start_compact != controller.ui_state().vlc_preferences.start_compact {
        state.start_compact = controller.ui_state().vlc_preferences.start_compact;
        state.prefs_synced = true;
        state.compact = controller.ui_state().vlc_preferences.start_compact;
        state.custom_controls = controller
            .ui_state()
            .vlc_preferences
            .custom_controls
            .clone();
        if !state.compact {
            state.advanced = true;
        }
    }

    let editing = state.dialog == Some(menus::Dialog::Customize);
    let saved_layout = (state.advanced, state.compact);
    if editing {
        state.advanced = true;
        state.compact = false;
    }
    let mut opened = false;
    if !state.quick_panel_open {
        state.quick_advanced = None;
    }
    let options = state.quick_panel_open
        || controller.ui_state().panel == Some(PlayerPanel::Viewing)
        || controller.ui_state().subtitles_popup_open
        || state.color_grading_open;
    let expanded = ctx.animate_bool_with_time(
        Id::unique("vlc_expanded"),
        !state.compact,
        if controller.ui_state().prefers_reduced_motion {
            0.
        } else {
            0.18
        },
    );
    let inline_seek = !state.compact && state.active_controls().iter().any(|id| id == "seek");
    tk.bar_h = 44. + expanded * if state.advanced && !inline_seek { 46. } else { 12. };
    if win_rect.width() >= 900. && !state.compact {
        tk.bar_h = if state.advanced && !inline_seek { 108. } else { 54. };
    }
    controller.fullscreen = crate::player_ui::fullscreen_layout(&ctx, controller.fullscreen);
    let fullscreen = controller.fullscreen;
    let lift = 0.;
    let width = win_rect.width();
    let bar_rect = Rect::from_center_size(
        Pos2::new(
            win_rect.center().x,
            win_rect.bottom() - lift - tk.bar_h / 2.,
        ),
        Vec2::new(width, tk.bar_h),
    );
    if width > 900. && !state.compact {
        tk.seek_h = 28.;
        tk.seek_hover_h = 28.;
    }
    let mut canvas = if fullscreen || state.hide_chrome {
        win_rect
    } else {
        Rect::from_min_max(win_rect.min + egui::vec2(0., 40.), bar_rect.right_top())
    };
    let sidebar = if state.sidebar_open && !state.hide_chrome {
        let width = (win_rect.width() * 0.26)
            .clamp(288., 380.)
            .min(win_rect.width() * 0.58);
        let rect = Rect::from_min_max(
            Pos2::new(canvas.left(), win_rect.top() + 40.),
            Pos2::new(canvas.left() + width, bar_rect.top().max(win_rect.top() + 40.)),
        );
        canvas.min.x = rect.right();
        Some(rect)
    } else {
        None
    };

    let video = ui.interact(canvas, Id::unique("vlc_video"), Sense::click());
    let menu_open = egui::Popup::is_any_open(&ctx) || state.dialog.is_some();
    let input = controller.ui_state().vlc_preferences.input;
    let token = controller.snapshot().token;
    if menu_open || options || ctx.memory(|m| m.top_modal_layer().is_some()) {
        state.pending_click = None;
        state.wheel_delta = Vec2::ZERO;
    } else {
        if video.double_clicked() {
            state.pending_click = None;
            if input.double_pause { controller.toggle(); } else { controller.toggle_fullscreen(); }
        } else if video.clicked() && !input.ignore_click {
            let delay = ctx.options(|o| o.input_options.max_double_click_delay);
            state.pending_click = Some((token, Instant::now() + Duration::from_secs_f64(delay)));
        }
        if let Some((owner, deadline)) = state.pending_click {
            if owner != token {
                state.pending_click = None;
            } else if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(wait);
            } else {
                state.pending_click = None;
                controller.toggle();
            }
        }
        if video.hovered() && ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| !bar_rect.expand(8.).contains(p))
            && !i.modifiers.command && !i.modifiers.ctrl) {
            let delta = ctx.input(|i| i.smooth_scroll_delta);
            if delta != Vec2::ZERO {
                let horizontal = delta.x.abs() > delta.y.abs();
                let amount = if horizontal { -delta.x } else { delta.y };
                let seek = if horizontal { !input.horizontal_volume } else { input.wheel_seek };
                if seek {
                    let acc = if horizontal { &mut state.wheel_delta.x } else { &mut state.wheel_delta.y };
                    *acc += amount;
                    let steps = (*acc / 24.).trunc().clamp(-5., 5.);
                    *acc %= 24.;
                    if steps != 0. {
                        let steps = f64::from(steps) * if input.reverse { -1. } else { 1. };
                        trigger_skip(controller, &mut state, steps * controller.ui_state().skip_secs.max(1.));
                    }
                } else {
                    state.scroll_volume(controller, amount);
                }
            }
        } else {
            state.wheel_delta = Vec2::ZERO;
        }
    }
    egui::Popup::context_menu(&video)
        .frame(bar::menu_frame(&pal))
        .show(|ui| bar::context(ui, controller, &mut state, &mut opened));

    let tracks = (
        controller.snapshot().token,
        controller.active_audio,
        controller.active_subtitle,
    );
    if let Some((token, audio, sub)) = state.last_tracks {
        if token != tracks.0 {
            state.selected_bookmark = None;
            state.local_video_track = None;
            state.local_audio_off = false;
            state.editing_external = false;
            state.seek_hold = None;
            state.skipped = None;
            state.osd = None;
            state.shortcut_osd = None;
            state.filename_osd = None;
            state.started_video = None;
            state.play_osd = None;
            state.last_playing = None;
        } else if audio != tracks.1 || sub != tracks.2 {
            let (name, list, id) = if audio != tracks.1 {
                ("Audio", &controller.audio_tracks, tracks.1)
            } else {
                ("Subtitles", &controller.subtitle_tracks, tracks.2)
            };
            let text = list
                .iter()
                .find(|t| Some(t.id) == id)
                .map(menus::label)
                .unwrap_or_else(|| "Off".into());
            state.osd_push(format!("{name} · {text}"));
        }
    }
    state.last_tracks = Some(tracks);
    let snap = controller.snapshot();
    if snap.token != 0 && snap.video_width > 0 && snap.video_height > 0
        && state.started_video != Some(snap.token)
        && snap.path.is_some()
    {
        state.started_video = Some(snap.token);
        if let Some(name) = snap.path.as_deref()
            .filter(|path| controller.ui_state().vlc_preferences.sub_style.osd_filename
                && !valor_player::is_network_source(path) && !path.to_string_lossy().contains("://"))
            .and_then(std::path::Path::file_name)
        {
            let text = name.to_string_lossy().replace(char::is_control, " ");
            state.filename_osd = Some((text, Instant::now()));
        }
    }

    if let Some((held, ts)) = state.seek_hold {
        if ui_state_skip_idle(controller)
            && (ts.elapsed() > Duration::from_millis(900)
                || ((controller.current_time - held).abs() < 1.5
                    && ts.elapsed() > Duration::from_millis(160)))
        {
            state.seek_hold = None;
        }
    }

    let seeking = controller.snapshot().seek_in_progress;
    crate::player_ui::poll_skip_transition(controller.ui_state_mut(), seeking);

    if let Some(err) = controller.error().map(str::to_string) {
        let ask = controller.ui_state().vlc_preferences.source.avi_repair == 0
            && controller.snapshot().path.as_deref().is_some_and(|p| p.is_absolute()
                && p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("avi")));
        let choice = if ask { crate::playback_dialog::avi_recovery(ui.ctx(), &err) }
            else { crate::playback_dialog::show(ui.ctx(), &err, false) };
        match choice {
            Some(crate::playback_dialog::Choice::Retry) => {
                controller.action_mut().retry_playback = true;
                let token = controller.snapshot().token;
                controller.raw_command(valor_player::PlayerCommand::Retry { token });
            }
            Some(crate::playback_dialog::Choice::Back) => controller.exit(),
            None => {}
        }
    }

    let window = controller.ui_state().vlc_preferences.window;
    let sensitivity = usize::from(window.sensitivity.min(2));
    let threshold = if fullscreen { [4., 0.25, 0.01][sensitivity] } else { 0.25 };
    let pointer_moved =
        ctx.input(|i| i.pointer.delta().length_sq() > threshold || i.pointer.any_pressed());
    if pointer_moved || state.last_mouse_move.is_none() {
        state.last_mouse_move = Some(Instant::now());
    }
    let auto_hide = input.hide_mode == 1 || (input.hide_mode == 0 && controller.fullscreen);
    let idle = auto_hide && state.last_mouse_move.is_some_and(|t| {
        let delay = Duration::from_millis(input.hide_ms.into());
        if let Some(wait) = delay.checked_sub(t.elapsed()) {
            ctx.request_repaint_after(wait);
            false
        } else { !pointer_moved }
    });
    let allow_fs_controls = controller
        .ui_state()
        .vlc_preferences
        .show_controls_in_fullscreen;
    let chrome_visible = !state.hide_chrome
        && (options
            || opened
            || menu_open
            || ((!controller.fullscreen || allow_fs_controls)
                && (!idle
                    || (controller.snapshot().state == valor_player::PlaybackState::Paused
                        && controller.ui_state().skip_transition.is_none())
                    || state.playlist_open
                    || state.is_dragging_seek
                    || state.seek_preview.is_some()
                    || ctx.input(|i| {
                        i.pointer
                            .hover_pos()
                            .is_some_and(|p| bar_rect.expand(3.).contains(p))
                    }))));
    let margin = ((if fullscreen && chrome_visible {
        tk.bar_h + lift
    } else {
        0.
    } + f32::from(controller.ui_state().vlc_subtitle_gap))
        * 720.
        / win_rect.height().max(1.))
    .ceil() as i64;
    if let Some(cmd) =
        crate::cnx_player::subtitle_margin_change(ui, controller.snapshot().token, margin)
    {
        controller.raw_command(cmd);
    }

    if controller.fullscreen && !chrome_visible {
        ctx.set_cursor_icon(CursorIcon::None);
    }

    ui.painter().rect_filled(
        win_rect,
        0,
        if pal.is_dark {
            Color32::BLACK
        } else {
            Color32::from_gray(44)
        },
    );
    if let Some(mut shape) = controller.take_video_shape() {
        if !controller.fullscreen {
            fn resize_surface(shape: &mut egui::Shape, canvas: Rect) {
                match shape {
                    egui::Shape::Callback(callback) => callback.rect = canvas,
                    egui::Shape::Vec(shapes) => {
                        for child in shapes {
                            resize_surface(child, canvas)
                        }
                    }
                    _ => {}
                }
            }
            resize_surface(&mut shape, canvas);
        }
        ui.painter().add(shape);
    }

    if state.meter && chrome_visible {
        let rail = Rect::from_min_size(
            canvas.left_bottom() + egui::vec2(20., -30.),
            Vec2::new(120., 6.),
        );
        ui.painter()
            .rect_filled(rail, 3, Color32::from_black_alpha(150));
        ui.painter().rect_filled(
            Rect::from_min_size(
                rail.min,
                Vec2::new(120. * controller.audio_peak.clamp(0., 1.), 6.),
            ),
            3,
            Color32::from_rgb(99, 221, 196),
        );
    }
    if controller.ui_state().vlc_recording {
        let badge = Rect::from_min_size(
            canvas.right_top() + egui::vec2(-80., 14.),
            egui::vec2(65., 25.),
        );
        ui.painter()
            .rect_filled(badge, 6, Color32::from_rgb(178, 30, 40));
        ui.painter().text(
            badge.center(),
            Align2::CENTER_CENTER,
            "● REC",
            FontId::proportional(13.),
            Color32::WHITE,
        );
    }
    let developer = controller.ui_state().vlc_preferences.log.developer_mode;
    if (state.status || developer) && chrome_visible {
        let mut stats = format!(
            "{} × {}   ·   {:.2} fps   ·   {:.2}×",
            controller.snapshot().video_width,
            controller.snapshot().video_height,
            controller.snapshot().video_fps,
            controller.speed
        );
        if developer {
            let snap = controller.snapshot();
            stats.push_str(&format!("   ·   #{} {:?}   ·   {}", snap.token, snap.state,
                snap.hwdec_current.as_deref().unwrap_or("software")));
        }
        ui.painter().text(
            canvas.left_top() + egui::vec2(16., 16.),
            Align2::LEFT_TOP,
            stats,
            FontId::monospace(13.),
            Color32::WHITE,
        );
    }

    if !menu_open
        && !ctx.egui_wants_keyboard_input()
        && ctx.memory(|m| m.top_modal_layer().is_none())
    {
        let events=ui.input(|i| i.events.clone());
        for event in events {
            if let egui::Event::Key{key,pressed:true,modifiers,repeat,..}=event {
                shortcuts::dispatch(controller,&mut state,key,modifiers,repeat,options,fullscreen,&mut opened);
            }
        }
    }

    let top_bar_rect = Rect::from_min_size(win_rect.min, Vec2::new(win_rect.width(), 40.));
    let fs_top_bar_visible = if fullscreen && !state.hide_chrome {
        let hover_pos = ctx.input(|i| i.pointer.hover_pos());
        let at_top_edge = hover_pos.is_some_and(|p| p.y <= win_rect.top() + [6., 12., 24.][sensitivity]);
        let hovering_bar = hover_pos.is_some_and(|p| top_bar_rect.expand(4.).contains(p));
        let was_visible = state
            .fs_top_bar_last_hover
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
        if state.sidebar_open || at_top_edge || (was_visible && (hovering_bar || menu_open)) {
            state.fs_top_bar_last_hover = Some(Instant::now());
            true
        } else if was_visible {
            ctx.request_repaint_after(Duration::from_millis(120));
            true
        } else {
            false
        }
    } else {
        state.fs_top_bar_last_hover = None;
        false
    };
    let previous_opacity = ui.opacity();
    if fullscreen { ui.multiply_opacity(f32::from(window.controls_opacity.clamp(10, 100)) / 100.); }
    if fs_top_bar_visible {
        bar::header(ui, top_bar_rect, controller, &mut state, &mut opened);
    }

    if chrome_visible {
        ui.painter().rect(
            bar_rect,
            0,
            if fullscreen {
                pal.surface
            } else {
                pal.tokens.bg_a3_transparent
            },
            Stroke::new(1., pal.divider),
            StrokeKind::Inside,
        );
        if !fullscreen {
            bar::header(
                ui,
                Rect::from_min_size(win_rect.min, Vec2::new(win_rect.width(), 40.)),
                controller,
                &mut state,
                &mut opened,
            );
        }

        let mut bar_rect = bar_rect;
        if controller.snapshot().path.as_deref().is_some_and(valor_player::is_network_source) {
            let button = Rect::from_center_size(bar_rect.right_center() - egui::vec2(24., 0.), Vec2::splat(32.));
            bar_rect.max.x -= 44.;
            let hit = ui.interact(button, Id::unique("vlc_net_info_btn"), egui::Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Stream Stats");
            if hit.hovered() || hit.has_focus() {
                ui.painter().rect_filled(button, 6, pal.hover);
            }
            icons::draw_svg_icon(ui.painter(), button.center(), 24.,
                if hit.hovered() || hit.has_focus() || controller.ui_state().downloading { pal.accent } else { pal.icon_default }, "stream-stats");
            if hit.clicked() {
                state.dialog = Some(menus::Dialog::Info);
            }
        }
        let cur_pos = if inline_seek && !state.compact {
            state
                .seek_preview
                .or_else(|| state.seek_hold.map(|(p, _)| p))
                .unwrap_or(controller.current_time)
                .clamp(0.0, controller.duration.max(controller.current_time.max(1.0)))
        } else {
            let seek_rect = bar::seek_rect_for(bar_rect, &state);
            slider_bar::show(ui, seek_rect, controller, &mut state, &pal, &tk)
        };

        bar::controls(ui, bar_rect, controller, &mut state, cur_pos, &mut opened);
    }
    if fullscreen { ui.set_opacity(previous_opacity); }

    let modal_open = state.dialog.is_some();
    if editing {
        (state.advanced, state.compact) = saved_layout;
    }
    menus::modal(&ctx, controller, &mut state);
    controller.ui_state_mut().stats_open = state.dialog == Some(menus::Dialog::Info);
    opened |= modal_open && state.dialog.is_none();

    if state.quick_panel_open {
        state.playlist_open = false;
    }
    if let Some(rect) = sidebar {
        panels::saved_playlists(ui, controller, &mut state, rect);
    }
    if state.playlist_open {
        panels::playlist(ui, controller, &mut state, canvas, bar_rect.top());
    }
    if state.quick_panel_open {
        panels::quick_panel(ui, controller, &mut state, canvas, bar_rect.top());
    }
    if state.status != controller.ui_state().vlc_preferences.stats_overlay {
        controller.ui_state_mut().vlc_preferences.stats_overlay = state.status;
        controller.action_mut().vlc_settings = Some(controller.ui_state().vlc_preferences.clone());
    }

    let style = controller.ui_state().vlc_preferences.sub_style;
    let feedback = if style.osd_shortcuts {
        f32::from(style.feedback_half_seconds.clamp(1, 10)) / 2.
    } else { 0. };
    let filename = if style.osd_filename { f32::from(style.filename_seconds.clamp(1, 10)) } else { 0. };
    if let Some(prev_playing) = state.last_playing {
        if prev_playing != controller.playing && controller.snapshot().token != 0 {
            state.play_osd = Some((controller.playing, Instant::now()));
        }
    }
    state.last_playing = Some(controller.playing);

    let top_y = canvas.top() + if fullscreen { 18. } else { 14. };
    let mut osd_y = top_y;
    let show_time_osd = state.is_dragging_seek
        || state
            .skipped
            .is_some_and(|(_, t)| t.elapsed().as_secs_f32() < feedback);
    if show_time_osd && controller.duration > 0.0 {
        let cur = state
            .seek_preview
            .or_else(|| state.seek_hold.map(|(p, _)| p))
            .unwrap_or(controller.current_time)
            .clamp(0.0, controller.duration);
        let text = format!("{} / {}", fmt_time(cur), fmt_time(controller.duration));
        let alpha = if state.is_dragging_seek {
            1.0_f32
        } else {
            let age = state.skipped.map(|(_, t)| t.elapsed().as_secs_f32()).unwrap_or(0.0);
            if controller.ui_state().prefers_reduced_motion {
                1.0
            } else {
                ((feedback - age) / 0.25).clamp(0.0, 1.0)
            }
        };
        let anchor_pos = Pos2::new(canvas.right() - 22., osd_y);
        let font = fonts::inter_medium(26.);
        let p = ui.painter();
        p.text(
            anchor_pos + Vec2::new(1.5, 1.5),
            Align2::RIGHT_TOP,
            &text,
            font.clone(),
            Color32::from_black_alpha((alpha * 185.0) as u8),
        );
        p.text(
            anchor_pos,
            Align2::RIGHT_TOP,
            text,
            font,
            Color32::from_rgba_unmultiplied(255, 255, 255, (alpha * 255.0) as u8),
        );
        osd_y += 34.;
        if !state.is_dragging_seek {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    let preview_id = Id::unique("vlc_snapshot_preview");
    if let Some((owner, texture, until)) = ctx.data(|d| d.get_temp::<(u64, egui::TextureHandle, Instant)>(preview_id)) {
        if owner == controller.snapshot().token && until > Instant::now() {
            let size = texture.size_vec2();
            let factor = (canvas.width() / 4. / size.x).min(canvas.height() / 4. / size.y).min(1.).max(0.);
            let origin = canvas.left_top() + Vec2::splat(tk.group_gap) + Vec2::new(0., tk.bar_h);
            let rect = Rect::from_min_size(origin, size * factor);
            ui.painter().image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)), Color32::WHITE);
            ui.painter().rect_stroke(rect, 0, Stroke::new(1., pal.divider), StrokeKind::Outside);
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
        } else {
            ctx.data_mut(|d| d.remove::<(u64, egui::TextureHandle, Instant)>(preview_id));
        }
    }

    for (slot, lifetime) in [
        (&mut state.filename_osd, filename),
        (&mut state.shortcut_osd, feedback),
        (&mut state.osd, 1.8),
    ] {
        let Some((text, ts)) = slot.as_ref() else { continue };
        let age = ts.elapsed().as_secs_f32();
        if age < lifetime {
            let opacity = if controller.ui_state().prefers_reduced_motion {
                1.0
            } else {
                (age / 0.12).min((lifetime - age) / 0.28).clamp(0.0, 1.0)
            };
            let anchor_pos = Pos2::new(canvas.right() - 22., osd_y);
            let font = fonts::inter_medium(22.);
            let p = ui.painter();
            p.text(
                anchor_pos + Vec2::new(1.5, 1.5),
                Align2::RIGHT_TOP,
                &text,
                font.clone(),
                Color32::from_black_alpha((opacity * 185.0) as u8),
            );
            p.text(
                anchor_pos,
                Align2::RIGHT_TOP,
                text,
                font,
                Color32::from_rgba_unmultiplied(255, 255, 255, (opacity * 255.0) as u8),
            );
            osd_y += 30.;
            ctx.request_repaint_after(Duration::from_millis(40));
        } else {
            *slot = None;
        }
    }

    if let Some((is_playing, ts)) = state.play_osd {
        let age = ts.elapsed().as_secs_f32();
        if age < feedback {
            let opacity = if controller.ui_state().prefers_reduced_motion {
                1.0
            } else {
                (1.0 - (age / feedback).powi(2)).clamp(0.0, 1.0)
            };
            let center = Pos2::new(canvas.right() - 78., osd_y + 36.);
            let alpha = (opacity * 235.0) as u8;
            let shadow = Color32::from_black_alpha((opacity * 150.0) as u8);
            let col = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
            let icon = if is_playing { "play" } else { "pause" };
            icons::draw_svg_icon(ui.painter(), center + Vec2::new(1.5, 1.5), 42., shadow, icon);
            icons::draw_svg_icon(ui.painter(), center, 42., col, icon);
            ctx.request_repaint_after(Duration::from_millis(32));
        } else {
            state.play_osd = None;
        }
    }

    let cached_skip = state
        .skipped
        .is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(1200))
        && state.seek_hold.is_some_and(|(target, _)| {
            let snap = controller.snapshot();
            snap.playable_landing(target)
                || snap.ram_ranges.iter().any(|&(a, b)| a <= target && b >= target)
                || snap.disk_ranges.iter().any(|&(a, b)| a <= target && b >= target)
        });
    if (controller.buffering || seeking) && !cached_skip && controller.error().is_none() {
        crate::spinner::buffering_loader(
            ui,
            win_rect,
            tk.accent,
            controller.ui_state().prefers_reduced_motion,
            controller.snapshot(),
        );
    }

    if !controller.cues.trim().is_empty() {
        let g = ui.painter().layout(
            controller.cues.clone(),
            FontId::proportional(tk.sub_font_size),
            Color32::WHITE,
            win_rect.width() * 0.8,
        );
        let y = (if fullscreen && chrome_visible {
            bar_rect.top()
        } else {
            canvas.bottom()
        }) - f32::from(controller.ui_state().vlc_subtitle_gap)
            - g.size().y * 0.5;
        let bg = Rect::from_center_size(
            Pos2::new(win_rect.center().x, y),
            g.size() + Vec2::new(tk.px(16.0), tk.px(6.0)),
        );
        ui.painter()
            .rect_filled(bg, tk.bar_radius, Color32::from_black_alpha(120));
        ui.painter().galley(
            Pos2::new(win_rect.center().x - g.size().x * 0.5, y - g.size().y * 0.5),
            g,
            Color32::WHITE,
        );
    }

    ui.scope(|ui| {
        bar::theme(ui);
        controller.show_options(ui, opened);
    });
    if let Some((_, key, _)) = state.active_view {
        let current = FileView::capture(controller.ui_state());
        if current != initial_view {
            ctx.data_mut(|d| d.insert_temp(key, current));
        }
    }
    ctx.data_mut(|d| d.insert_temp(Id::unique("vlc_skin_state"), state));
}

fn ui_state_skip_idle(controller: &PlayerController<'_>) -> bool {
    controller.ui_state().skip_transition.is_none()
}

fn trigger_skip(controller: &mut PlayerController<'_>, state: &mut VlcState, delta: f64) {
    if !controller.can_seek() {
        return;
    }
    let base = state
        .seek_hold
        .filter(|(_, ts)| ts.elapsed() < Duration::from_millis(900))
        .map(|(t, _)| t)
        .unwrap_or(controller.current_time);
    let dur = controller.duration.max(0.0);
    let target = if dur > 0.0 {
        (base + delta).clamp(0.0, dur)
    } else {
        (base + delta).max(0.0)
    };
    let target = controller.snapshot().seek_target(target);
    state.seek_hold = Some((target, Instant::now()));
    controller.action_mut().skips_delta += 1;
    controller.skip_to(target, controller.ui_state().vlc_preferences.precise_seek);
    let total = state
        .skipped
        .filter(|(v, t)| t.elapsed() < Duration::from_millis(1400) && v.signum() == delta.signum())
        .map_or(0., |v| v.0)
        + target
        - base;
    state.skipped = Some((total, Instant::now()));
}

fn cycle_subtitles(controller: &mut PlayerController<'_>) {
    let subs = controller.subtitle_tracks.clone();
    if subs.is_empty() {
        return;
    }
    let cur = controller.active_subtitle;
    let idx = subs.iter().position(|t| Some(t.id) == cur);
    match idx {
        Some(i) if i + 1 < subs.len() => controller.set_subtitle(Some(subs[i + 1].id)),
        Some(_) => controller.set_subtitle(None),
        None => controller.set_subtitle(Some(subs[0].id)),
    }
}

#[test]
fn vlc_saved_framing_reaches_new_player() {
    let mut previous = crate::player_ui::PlayerUiState::default();
    previous.view_zoom = 1.;
    previous.view_crop = "4:3".into();
    previous.view_rotate = 90;
    previous.view_hflip = true;
    let bytes = serde_json::to_vec(&FileView::capture(&previous)).unwrap();
    let ctx = egui::Context::default();
    let snap = valor_player::PlayerSnapshot {
        token: 77, path: Some("clip.mp4".into()), video_width: 1920, video_height: 1080,
        state: valor_player::PlaybackState::Paused, ..Default::default()
    };
    serde_json::from_slice::<FileView>(&bytes).unwrap().seed(&ctx, snap.path.as_deref().unwrap());
    let mut player = crate::player_ui::PlayerUiState::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut commands = Vec::new();
    let mut send = |cmd| commands.push(cmd);
    let mut controller = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
    let mut state = VlcState::default();
    sync_file_view(&ctx, &mut state, &mut controller);
    sync_file_view(&ctx, &mut state, &mut controller);
    assert_eq!(commands.len(), 2);
    assert!(matches!(&commands[0], valor_player::PlayerCommand::SetCrop { token: 77, crop } if crop == "4:3"));
    assert!(matches!(commands[1], valor_player::PlayerCommand::SetViewingOptions {
        token: 77, rotate: 90, hflip: true, zoom: 1., .. }));
}

#[test]
fn vlc_file_framing_roundtrip() {
    let ctx = egui::Context::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut player = crate::player_ui::PlayerUiState::default();
    for (token, file) in [(1, "one.mkv"), (2, "two.mkv"), (3, "one.mkv")] {
        let snap = valor_player::PlayerSnapshot {
            token, path: Some(file.into()), video_width: 1920, video_height: 1080,
            state: valor_player::PlaybackState::Playing, ..Default::default()
        };
        let mut commands = Vec::new();
        let events = [Key::C, Key::Z].into_iter().filter(|_| token == 1).map(|key| egui::Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
        }).collect();
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.))),
            events, ..Default::default()
        }, |ui| render_vlc(ui, &mut PlayerController::new(&snap, &tokens, None, &mut player, None, &mut |cmd| commands.push(cmd))));
        out.textures_delta.clear();
        assert_eq!(player.view_crop, if token == 2 { "auto" } else { "16:9" });
        assert_eq!(player.view_zoom, if token == 2 { 0. } else { 1.25_f64.log2() });
        if token == 3 {
            assert!(commands.iter().any(|cmd| matches!(cmd, valor_player::PlayerCommand::SetCrop { token: 3, crop } if crop == "16:9")));
            assert!(commands.iter().any(|cmd| matches!(cmd, valor_player::PlayerCommand::SetViewingOptions { token: 3, zoom, .. } if *zoom == 1.25_f64.log2())));
        }
    }
}

#[test]
fn vlc_fullscreen_sidebar_toggle() {
    let ctx = egui::Context::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snap = valor_player::PlayerSnapshot::default();
    let mut state = crate::player_ui::PlayerUiState::default();
    state.is_fullscreen = true;
    let pos = Pos2::new(64., 10.);
    for frame in 0..7 {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if matches!(frame, 1|2|4|5) {
            events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                pressed: matches!(frame, 1|4), modifiers: Default::default() });
        }
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.))),
            events, ..Default::default()
        }, |ui| render_vlc(ui, &mut PlayerController::new(&snap, &tokens, None, &mut state, None, &mut |_| {})));
        out.textures_delta.clear();
        if matches!(frame, 3|6) {
            assert_eq!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "Playlists")), frame == 3);
        }
    }
}

#[test]
fn vlc_remote_download_opens_and_dispatches() {
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
    for (busy, resumable, label) in [(false,false,"Download"), (true,true,"Pause download"), (true,false,"Cancel download")] {
        let ctx = egui::Context::default();
        let snap = valor_player::PlayerSnapshot {
            path: Some("https://example.org/video.mkv".into()),
            state: valor_player::PlaybackState::Playing,
            duration_secs: 600.,
            diagnostics: Some(valor_player::PlaybackDiagnostics {
                dropped: Some(4), video_bps: Some(2_500_000.), ..Default::default()
            }),
            ..Default::default()
        };
        let mut state = crate::player_ui::PlayerUiState {
            downloading: busy, download_is_resumable: resumable, ..Default::default()
        };
        state.vlc_preferences.collect_stats = !busy;
        let mut pos = Pos2::new(1256., 693.);
        let mut clicked = false;
        for frame in 0..9 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if matches!(frame, 1|2|7|8) {
                events.push(egui::Event::PointerButton {pos, pressed: matches!(frame,1|7),
                    button: egui::PointerButton::Primary, modifiers: Default::default()});
            }
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ui| {
                let mut send = |_| {};
                let mut c = PlayerController::new(&snap, &tokens, None, &mut state, None, &mut send);
                render_vlc(ui, &mut c);
                clicked |= c.action_mut().download_clicked;
            });
            out.textures_delta.clear();
            if frame == 5 {
                assert!(state.stats_open, "Remote timeline button did not open stats");
                for text in ["Decoder drops", "2.5 Mb/s"] {
                    assert_eq!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text)), !busy, "{text}");
                }
                for expected in ["Stream Stats", "Network & buffer", "Download speed", "Playhead buffer", "Total buffer", "Back buffer"] {
                    assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == expected)), "Missing {expected}");
                }
                pos = ctx.read_response(Id::unique(("vlc_stats_action", label)))
                    .expect("missing header download control").rect.center();
            } else if frame == 6 {
                assert_eq!(out.platform_output.cursor_icon, CursorIcon::PointingHand);
            }
        }
        assert!(clicked, "{label} did not dispatch");
    }
}

#[test]
fn vlc_toolbar_opens_options_and_tracks() {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
    let tokens = crate::shell_tokens::ShellTokens::default();
    let snapshot = valor_player::PlayerSnapshot::default();
    for (control, expected_tab, is_context) in
        [("audio", 5u8, false), ("subtitles", 6u8, false), ("", 0u8, true)]
    {
        let ctx = egui::Context::default();
        let mut state = crate::player_ui::PlayerUiState::default();
        let mut pos = rect.center();
        let button = if is_context {
            egui::PointerButton::Secondary
        } else {
            egui::PointerButton::Primary
        };
        for press in [None, Some(true), Some(false)] {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = press {
                events.push(egui::Event::PointerButton {
                    pos,
                    pressed,
                    button,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    render_vlc(
                        ui,
                        &mut PlayerController::new(
                            &snapshot,
                            &tokens,
                            None,
                            &mut state,
                            None,
                            &mut |_| {},
                        ),
                    );
                },
            );
            output.textures_delta.clear();
            if press.is_none() && !is_context {
                let index = bar::default_custom_controls().iter().position(|id| id == control).unwrap();
                pos = ctx.read_response(Id::unique(("vlc_ubar", index, control))).unwrap().rect.center();
            }
        }
        if is_context {
            assert!(egui::Popup::is_any_open(&ctx));
        } else {
            let st = ctx
                .data(|d| d.get_temp::<VlcState>(Id::unique("vlc_skin_state")))
                .unwrap();
            assert!(st.quick_panel_open);
            assert_eq!(st.quick_panel_tab, expected_tab);
            assert!(ctx.memory(|m| m.area_rect(Id::unique("vlc_quick_panel")).is_some()));
        }
    }
}

#[test]
fn header_and_context_menus_expose_all_eight_categories() {
    let snapshot = valor_player::PlayerSnapshot::default();
    let tokens = crate::shell_tokens::ShellTokens::default();
    for (name, expected) in menus::HEADERS.into_iter().zip([
        "Open File(s)",
        "Speed",
        "Audio track",
        "Take snapshot…",
        "Add subtitle file…",
        "Effects and filters…",
        "Always on top",
        "Keyboard shortcuts…",
    ]) {
        let ctx = egui::Context::default();
        let mut state = crate::player_ui::PlayerUiState::default();
        let mut commands = Vec::new();
        let mut targets = std::collections::HashMap::new();
        let context = matches!(name, "Playback" | "Audio" | "Video" | "Subtitle");
        let mut path = vec!["__menu__"];
        if name != "Media" { path.push(name); }
        if name == "Tools" {
            path.push("Track synchronization…");
            path.push("Apply");
        } else if name == "Playback" {
            path.push("Speed");
            path.push("1.5×");
        }
        for &label in &path {
            let mut target = if label == "__menu__" {
                if context { Pos2::new(320., 140.) } else { Pos2::new(98., 20.) }
            } else {
                targets.get(label).copied().unwrap_or(Pos2::ZERO)
            };
            let mut visible = Vec::new();
            for press in [None, Some(true), Some(false), None, None] {
                let mut events = vec![egui::Event::PointerMoved(target)];
                if let Some(pressed) = press {
                    events.push(egui::Event::PointerButton {
                        pos: target,
                        pressed,
                        button: if context && label == "__menu__" { egui::PointerButton::Secondary } else { egui::PointerButton::Primary },
                        modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        render_vlc(
                            ui,
                            &mut PlayerController::new(
                                &snapshot,
                                &tokens,
                                None,
                                &mut state,
                                None,
                                &mut |cmd| commands.push(cmd),
                            ),
                        );
                    },
                );
                out.textures_delta.clear();
                visible.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        targets.insert(t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5);
                        if t.galley.text() == label {
                            target = t.pos + t.galley.size() * 0.5;
                        }
                        visible.push(t.galley.text().to_owned());
                    }
                }
            }
            if label == name || name == "Media" {
                assert!(
                    visible.iter().any(|s| s.contains(expected)),
                    "{name} menu: {visible:?}"
                );
            }
        }
        if name == "Playback" {
            assert!(
                commands.iter().any(
                    |c| matches!(c, valor_player::PlayerCommand::SetSpeed { speed, .. } if *speed == 1.5)
                ),
                "{targets:?}"
            );
        }
        if name == "Tools" {
            assert!(
                commands
                    .iter()
                    .any(|c| matches!(c, valor_player::PlayerCommand::SetAudioDelay { .. })),
                "{targets:?}"
            );
        }
    }
}

#[test]
fn vlc_volume_scroll_feedback() {
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snapshot = valor_player::PlayerSnapshot { volume: 50., ..Default::default() };
    let mut ui = crate::player_ui::PlayerUiState::default();
    ui.vlc_preferences.input.volume_step = 6;
    ui.vlc_preferences.volume_limit = 100;
    ui.vlc_preferences.sub_style.osd_shortcuts = true;
    let mut state = VlcState::default();
    let mut values = vec![];
    let mut send = |cmd| {
        if let valor_player::PlayerCommand::SetVolume { volume, .. } = cmd {
            values.push(volume);
        }
    };
    let mut c = PlayerController::new(&snapshot, &tokens, None, &mut ui, None, &mut send);
    state.scroll_volume(&mut c, 2.);
    state.scroll_volume(&mut c, 2.);
    assert_eq!(state.shortcut_osd.as_ref().unwrap().0, "Volume 51%");
    c.ui_state_mut().vlc_preferences.input.reverse = true;
    c.ui_state_mut().vlc_preferences.sub_style.osd_shortcuts = false;
    state.scroll_volume(&mut c, -120.);
    state.scroll_volume(&mut c, -120.);
    assert!(state.shortcut_osd.is_none());
    assert_eq!(values, [50.5, 51., 81., 100.]);
}

#[test]
fn vlc_transport_and_feedback() {
    let ctx = egui::Context::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut state = crate::player_ui::PlayerUiState::default();
    state.skip_secs = 10.;
    state.prefers_reduced_motion = true;
    let mut commands = Vec::new();
    let mut run = |snapshot: &valor_player::PlayerSnapshot, pos: Pos2, pressed: Option<bool>| {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            });
        }
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.))),
                events,
                ..Default::default()
            },
            |ui| {
                render_vlc(
                    ui,
                    &mut PlayerController::new(
                        snapshot,
                        &tokens,
                        None,
                        &mut state,
                        None,
                        &mut |cmd| commands.push(cmd),
                    ),
                );
            },
        );
        out.textures_delta.clear();
        ctx.data(|d| d.get_temp::<VlcState>(Id::unique("vlc_skin_state")))
            .unwrap()
    };
    let mut snap = valor_player::PlayerSnapshot {
        token: 35,
        duration_secs: 600.,
        position_secs: 60.,
        ..Default::default()
    };
    let mut last = run(&snap, Pos2::ZERO, None);
    let gain = ctx.read_response(Id::unique("vlc_gain")).unwrap().rect;
    let control = "queue";
    let index = bar::default_custom_controls().iter().position(|id| id == control).unwrap();
    let lists = ctx.read_response(Id::unique(("vlc_ubar", index, control))).unwrap().rect;
    for pos in [gain.right_center() - Vec2::new(2., 0.), lists.center()] {
        for pressed in [None, Some(true), Some(false)] {
            last = run(&snap, pos, pressed);
        }
    }
    assert!(last.playlist_open);
    snap.tracks.push(valor_player::PlayerTrack {
        kind: "audio".into(),
        id: 3,
        title: Some("Japanese".into()),
        selected: true,
        ..Default::default()
    });
    let changed = run(&snap, Pos2::ZERO, None);
    assert_eq!(changed.osd.unwrap().0, "Audio · Japanese");
    snap.video_width = 1920;
    snap.video_height = 1080;
    snap.path = Some("/private/clip.mp4".into());
    let first = run(&snap, Pos2::ZERO, None).filename_osd.unwrap();
    assert_eq!(first.0, "clip.mp4");
    assert_eq!(run(&snap, Pos2::ZERO, None).filename_osd.unwrap(), first);
    snap.token += 1;
    snap.path = Some("https://example.org/media?token=secret".into());
    assert!(run(&snap, Pos2::ZERO, None).filename_osd.is_none());
    assert!(commands.iter().any(
        |cmd| matches!(cmd, valor_player::PlayerCommand::SetVolume { volume, .. } if *volume == 200.)
    ));
}

#[test]
fn vlc_fullscreen_docks_controls_without_header() {
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snap = valor_player::PlayerSnapshot::default();
    for width in [760., 1280., 3440.] {
        let ctx = egui::Context::default();
        let mut state = crate::player_ui::PlayerUiState::default();
        state.is_fullscreen = true;
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 1440.));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                render_vlc(
                    ui,
                    &mut PlayerController::new(&snap, &tokens, None, &mut state, None, &mut |_| {}),
                );
            },
        );
        out.textures_delta.clear();
        let mut found = false;
        let expected_surface = tokens::VlcPalette::resolve(&ctx, "dark", ORANGE).surface;
        for shape in out.shapes {
            match shape.shape {
                egui::Shape::Text(t) => assert!(
                    t.pos.y > 40.,
                    "Unexpected fullscreen header {}",
                    t.galley.text()
                ),
                egui::Shape::Rect(r) if r.fill == expected_surface => {
                    assert_eq!(r.rect.center().x, rect.center().x);
                    assert_eq!(r.rect.width(), width);
                    assert_eq!(r.rect.bottom(), rect.bottom());
                    found = true;
                }
                _ => {}
            }
        }
        assert!(found);
    }
}

#[test]
fn vlc_settings_and_playlist_send_player_commands() {
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snap = valor_player::PlayerSnapshot {
        token: 14,
        queue: (1..=3)
            .map(|index| valor_player::PlayerQueueEntry {
                title: format!("Episode {index}"),
                path: Default::default(),
                duration_secs: None,
            })
            .collect(),
        ..Default::default()
    };
    for tab in ["", "Playback", "Video", "Audio", "Subtitles"] {
        let settings = !tab.is_empty();
        let (w, h) = if settings { (960., 680.) } else { (1000., 520.) };
        let ctx = egui::Context::default();
        let mut st = crate::player_ui::PlayerUiState::default();
        let mut commands = Vec::new();
        let mut opened = None;
        let mut targets = std::collections::HashMap::new();
        let control = if settings { "playback_settings" } else { "queue" };
        let index = bar::default_custom_controls().iter().position(|id| id == control).unwrap();
        let mut warmup = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
                ..Default::default()
            },
            |ui| {
                let mut send = |cmd| commands.push(cmd);
                render_vlc(ui, &mut PlayerController::new(&snap, &tokens, None, &mut st, None, &mut send));
            },
        );
        warmup.textures_delta.clear();
        let toolbar = ctx.read_response(Id::unique(("vlc_ubar", index, control)))
            .expect("unified toolbar control missing").rect.center();
        let clicks: &[&str] = if settings {
            &[
                "toolbar",
                tab,
                "Open Advanced Settings",
            ]
        } else {
            &["toolbar", "Episode 2"]
        };
        for &name in clicks {
            let pos = if name == "toolbar" {
                toolbar
            } else {
                *targets
                    .get(name)
                    .unwrap_or_else(|| panic!("Missing {name} in {targets:?}"))
            };
            for pressed in [None, Some(true), Some(false), None, None] {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut send = |cmd| commands.push(cmd);
                        let mut controller = PlayerController::new(&snap, &tokens, None, &mut st, None, &mut send);
                        render_vlc(ui, &mut controller);
                        opened = controller.action_mut().vlc_open_settings.or(opened);
                    },
                );
                out.textures_delta.clear();
                targets.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        targets
                            .entry(t.galley.text().to_owned())
                            .or_insert(t.pos + t.galley.size() * 0.5);
                    }
                }
            }
        }
        if settings {
            assert_eq!(opened, None);
            let expected = match tab {
                "Playback" => "Playback Preferences",
                "Video" => "Video Defaults",
                "Audio" => "Audio Defaults",
                "Subtitles" => "Subtitle Defaults",
                _ => unreachable!(),
            };
            assert!(!targets.contains_key(expected), "Redundant page heading: {expected}");
            assert!(targets.contains_key("Search settings…"));
            assert!(targets.contains_key("Back"));
            assert!(!targets.contains_key("Open full settings"));
            assert!(!targets.contains_key("Open Advanced Settings"));
        } else {
            assert!(commands.iter().any(|cmd| matches!(cmd, valor_player::PlayerCommand::JumpToQueue { index: 1, .. })));
        }
    }
}

#[test]
fn playlist_properties_show_the_selected_collection() {
    let ctx = egui::Context::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snapshot = valor_player::PlayerSnapshot { path: Some("https://example.org/stream".into()), ..Default::default() };
    let mut player = crate::player_ui::PlayerUiState::default();
    player.vlc_library.playlists.push(("mix".into(), "Evening mix".into()));
    player.vlc_library.playlist_counts.insert("mix".into(), 4);
    let mut state = VlcState {
        properties_playlist_id: Some("mix".into()),
        dialog: Some(menus::Dialog::PlaylistProperties),
        ..Default::default()
    };
    for frame in 0..3 {
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
            let mut send = |_| {};
            let mut controller = PlayerController::new(&snapshot, &tokens, None, &mut player, None, &mut send);
            menus::modal(&ctx, &mut controller, &mut state);
        });
        out.textures_delta.clear();
        if frame == 2 {
            let has = |label| out.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == label));
            assert!(has("Evening mix") && has("4 items") && !has("Stream Stats"));
        }
    }
}

#[test]
fn vlc_sidebar_filter_and_hidden_ui_restore() {
    let ctx = egui::Context::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snapshot = valor_player::PlayerSnapshot::default();
    let mut player = crate::player_ui::PlayerUiState::default();
    player.vlc_library.playlists = vec![
        ("one".into(), "Cool Songs".into()),
        ("two".into(), "Anime to Watch".into()),
    ];
    let id = Id::unique("vlc_skin_state");
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            VlcState {
                sidebar_open: true,
                playlist_filter: "SONG".into(),
                ..Default::default()
            },
        )
    });
    let mut frame = |key: Option<Key>| {
        let mut modifiers = egui::Modifiers::default();
        modifiers.ctrl = key == Some(Key::Backslash);
        let events = std::iter::once(egui::Event::ModifiersChanged(modifiers))
            .chain(key.into_iter().map(|key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }))
            .collect();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 640.))),
                events,
                ..Default::default()
            },
            |ui| {
                render_vlc(
                    ui,
                    &mut PlayerController::new(
                        &snapshot,
                        &tokens,
                        None,
                        &mut player,
                        None,
                        &mut |_| {},
                    ),
                )
            },
        );
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let visible = frame(None);
    assert!(visible.iter().any(|text| text == "Cool Songs"));
    assert!(!visible.iter().any(|text| text == "Anime to Watch"));
    frame(Some(Key::Backslash));
    assert!(
        ctx.data(|d| d.get_temp::<VlcState>(id))
            .unwrap()
            .hide_chrome
    );
    assert!(!frame(None).iter().any(|text| text == "Cool Songs"));
    frame(Some(Key::Escape));
    assert!(frame(None).iter().any(|text| text == "Cool Songs"));
}

#[test]
fn vlc_quick_panel_right_tabs_customize_and_welcome_work() {
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut snap = valor_player::PlayerSnapshot {
        token: 42,
        duration_secs: 300.,
        position_secs: 60.,
        ..Default::default()
    };
    snap.chapters.push(valor_player::PlayerChapter {
        title: "Opening Scene".into(),
        start_secs: 30.,
    });
    let ctx = egui::Context::default();
    let mut st = crate::player_ui::PlayerUiState::default();
    st.bookmarks.push(valor_core::models::Bookmark {
        id: "bm-1".into(),
        fingerprint: "fp".into(),
        title: "Key Moment".into(),
        start_secs: 120.,
        end_secs: None,
        category: "bookmark".into(),
        created_at: chrono::Utc::now(),
    });
    let mut commands = Vec::new();
    let id = Id::unique("vlc_skin_state");

    let run = |ctx: &egui::Context,
               st: &mut crate::player_ui::PlayerUiState,
               commands: &mut Vec<valor_player::PlayerCommand>,
               events: Vec<egui::Event>| {
        let mut targets = std::collections::HashMap::new();
        for evs in [events, vec![]] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 760.))),
                    events: evs,
                    ..Default::default()
                },
                |ui| {
                    render_vlc(
                        ui,
                        &mut PlayerController::new(&snap, &tokens, None, st, None, &mut |cmd| {
                            commands.push(cmd)
                        }),
                    );
                },
            );
            out.textures_delta.clear();
            targets.clear();
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    targets
                        .entry(t.galley.text().to_owned())
                        .or_insert(t.pos + t.galley.size() * 0.5);
                }
            }
        }
        targets
    };

    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            VlcState {
                quick_panel_open: true,
                quick_panel_tab: 0,
                ..Default::default()
            },
        )
    });
    let targets = run(&ctx, &mut st, &mut commands, vec![]);
    assert!(targets.contains_key("Show Statistics"));
    let click = |pos: Pos2| {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        for pressed in [true, false] {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        events
    };
    run(&ctx, &mut st, &mut commands, click(targets["Off"]));
    let timer_items = run(&ctx, &mut st, &mut commands, vec![]);
    for minutes in [15, 30, 45, 60] {
        assert!(timer_items.contains_key(&format!("{minutes} minutes")));
    }
    run(
        &ctx,
        &mut st,
        &mut commands,
        click(timer_items["30 minutes"]),
    );
    let timer = ctx
        .data(|d| d.get_temp::<VlcState>(id))
        .unwrap()
        .sleep_timer
        .unwrap();
    assert_eq!(timer.0, 2);
    assert!((1798..=1800).contains(&timer.1.duration_since(Instant::now()).as_secs()));
    let audio_pos = *targets.get("Audio").expect("Audio tab");
    let targets = run(
        &ctx,
        &mut st,
        &mut commands,
        vec![
            egui::Event::PointerMoved(audio_pos),
            egui::Event::PointerButton {
                pos: audio_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: audio_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
    assert!(targets.contains_key("Audio Track Delay"));

    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            VlcState {
                playlist_open: true,
                right_panel_tab: 1,
                ..Default::default()
            },
        )
    });
    let targets = run(&ctx, &mut st, &mut commands, vec![]);
    assert!(targets.contains_key("Key Moment"));
    let chap_pos = *targets.get("Chapters").expect("Chapters tab");
    let targets = run(
        &ctx,
        &mut st,
        &mut commands,
        vec![
            egui::Event::PointerMoved(chap_pos),
            egui::Event::PointerButton {
                pos: chap_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: chap_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
    assert!(targets.contains_key("Opening Scene"));

    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            VlcState {
                dialog: Some(menus::Dialog::Customize),
                custom_controls_draft: vec!["back10".into(), "snapshot".into()],
                ..Default::default()
            },
        )
    });
    let targets = run(&ctx, &mut st, &mut commands, vec![]);
    assert!(targets.contains_key("Customize Player"));
    let save_pos = *targets.get("Save").expect("Save button");
    run(
        &ctx,
        &mut st,
        &mut commands,
        vec![
            egui::Event::PointerMoved(save_pos),
            egui::Event::PointerButton {
                pos: save_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: save_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
    assert_eq!(
        st.vlc_preferences.custom_controls,
        Some(vec!["back10".into(), "snapshot".into()])
    );

    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            VlcState {
                dialog: Some(menus::Dialog::Welcome),
                welcome_step: 0,
                ..Default::default()
            },
        )
    });
    let targets = run(&ctx, &mut st, &mut commands, vec![]);
    assert!(targets.contains_key("Welcome to VLC!"));
    let next1 = *targets.get("Next").expect("Next step 1");
    let targets = run(
        &ctx,
        &mut st,
        &mut commands,
        vec![
            egui::Event::PointerMoved(next1),
            egui::Event::PointerButton {
                pos: next1,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: next1,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
    assert!(targets.contains_key("Select your preferred theme and color."));
    let next2 = *targets.get("Next").expect("Next step 2");
    let targets = run(
        &ctx,
        &mut st,
        &mut commands,
        vec![
            egui::Event::PointerMoved(next2),
            egui::Event::PointerButton {
                pos: next2,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: next2,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
    assert!(targets.contains_key("Learn the basic keyboard shortcuts."));
}

#[test]
fn vlc_custom_controls_capped_and_accent_swatches_ordered() {
    assert_eq!(panels::ACCENT_SWATCHES[0].1, [211, 121, 24]);
    assert_eq!(panels::ACCENT_SWATCHES[8].1, [128, 128, 128]);

    let legacy = VlcState {
        custom_controls: Some(vec!["pip".into(), "speed".into(), "back10".into(), "fwd10".into(), "quit".into()]),
        ..Default::default()
    };
    assert!(legacy.active_controls().contains(&"play".to_string()));
    assert!(legacy.active_controls().contains(&"volume".to_string()));
    assert!(legacy.active_controls().contains(&"fullscreen".to_string()));

    let oversized = VlcState {
        custom_controls: Some(
            std::iter::once("play".to_string())
                .chain((0..bar::MAX_CUSTOM_CONTROLS + 5).map(|i| format!("ctrl_{i}")))
                .collect(),
        ),
        ..Default::default()
    };
    assert_eq!(oversized.active_controls().len(), bar::MAX_CUSTOM_CONTROLS);

    let bar_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 90.));
    let adv_state = VlcState {
        advanced: true,
        ..Default::default()
    };
    let single_state = VlcState::default();
    let single_seek = bar::seek_rect_for(
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 56.)),
        &single_state,
    );
    let adv_seek = bar::seek_rect_for(bar_rect, &adv_state);
    assert!(adv_seek.width() > single_seek.width());
    assert!(adv_seek.top() < bar_rect.center().y);
}

#[test]
fn sleep_timer_pauses_once_with_panel_closed() {
    let ctx = egui::Context::default();
    let snap = valor_player::PlayerSnapshot {
        token: 79,
        state: valor_player::PlaybackState::Playing,
        ..Default::default()
    };
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let mut st = crate::player_ui::PlayerUiState::default();
    let mut commands = Vec::new();
    let id = Id::unique("vlc_skin_state");
    for (timer, count) in [
        (
            Some((
                1,
                std::time::Instant::now() + std::time::Duration::from_secs(900),
            )),
            0,
        ),
        (None, 0),
        (Some((1, std::time::Instant::now())), 1),
    ] {
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                VlcState {
                    sleep_timer: timer,
                    ..Default::default()
                },
            )
        });
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                render_vlc(
                    ui,
                    &mut PlayerController::new(&snap, &tokens, None, &mut st, None, &mut |cmd| {
                        commands.push(cmd)
                    }),
                );
            });
            out.textures_delta.clear();
        }
        assert_eq!(
            commands
                .iter()
                .filter(|cmd| matches!(cmd, valor_player::PlayerCommand::Pause { token: 79 }))
                .count(),
            count
        );
    }
}

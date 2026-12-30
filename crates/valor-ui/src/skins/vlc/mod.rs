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
pub mod settings;
pub mod settings_pages;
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

/// Per-skin transient state, stored in egui's temp data (same pattern as
/// the Cinema skin) so it survives frames without touching the shared
/// `PlayerUiState`.
#[derive(Clone, Default)]
struct VlcState {
    prefs_synced: bool,
    start_compact: bool,
    seek_hold: Option<(f64, Instant)>,
    is_dragging_seek: bool,
    seek_preview: Option<f64>,
    seek_points_last_hover: Option<Instant>,
    last_mouse_move: Option<Instant>,
    fs_top_bar_last_hover: Option<Instant>,
    playlist_open: bool,
    right_panel_tab: u8,
    selected_bookmark: Option<String>,
    queue_sort: Option<usize>,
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
    shortcut_editor: Option<shortcuts::Editor>,
    welcome_step: u8,
    last_tracks: Option<(u64, Option<i64>, Option<i64>)>,
    last_playing: Option<bool>,
    play_osd: Option<(bool, Instant)>,
    inside_pip_open: bool,
    inside_pip_offset: Vec2,
    skipped: Option<(f64, Instant)>,
    osd: Option<(String, Instant)>,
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

    fn active_controls(&self) -> Vec<String> {
        let mut controls = self
            .custom_controls
            .as_ref()
            .filter(|list| !is_legacy_partial_controls(list))
            .cloned()
            .unwrap_or_else(bar::default_custom_controls);
        // Always keep the timeline inline in the single 54px row (matching VLC redesign)
        // by inserting "seek" before "mute" (or at midpoint) if a saved layout omits it.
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

/// Old saved `vlc_custom_controls` only held left-side extras (e.g. pip, speed,
/// back10, fwd10, quit) because transport/volume/utility buttons were hardcoded.
/// Detect those partial lists so users don't lose Play/Pause/Volume/etc.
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

pub(super) fn palette_from_ctx(ctx: &egui::Context) -> VlcPalette {
    ctx.data(|data| data.get_temp(Id::unique("vlc_palette")))
        .unwrap_or_else(|| VlcPalette::resolve(ctx, "dark", ORANGE))
}

pub(crate) fn palette(ui: &Ui) -> VlcPalette {
    palette_from_ctx(ui.ctx())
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
    let pal = VlcPalette::resolve(
        &ctx,
        &controller.ui_state().vlc_preferences.appearance,
        accent,
    );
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
    let sidebar = if state.sidebar_open && !fullscreen && !state.hide_chrome {
        let width = (win_rect.width() * 0.26)
            .clamp(288., 380.)
            .min(win_rect.width() * 0.58);
        let rect = Rect::from_min_max(
            canvas.min,
            Pos2::new(canvas.left() + width, canvas.bottom()),
        );
        canvas.min.x = rect.right();
        Some(rect)
    } else {
        None
    };

    let video = ui.interact(canvas, Id::unique("vlc_video"), Sense::click());
    let menu_open = egui::Popup::is_any_open(&ctx) || state.dialog.is_some();
    if video.double_clicked() && !menu_open {
        controller.toggle_fullscreen();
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
        match crate::playback_dialog::show(ui.ctx(), &err, false) {
            Some(crate::playback_dialog::Choice::Retry) => {
                controller.action_mut().retry_playback = true;
                let token = controller.snapshot().token;
                controller.raw_command(valor_player::PlayerCommand::Retry { token });
            }
            Some(crate::playback_dialog::Choice::Back) => controller.exit(),
            None => {}
        }
    }

    let pointer_moved =
        ctx.input(|i| i.pointer.delta().length_sq() > 0.25 || i.pointer.any_pressed());
    if pointer_moved || state.last_mouse_move.is_none() {
        state.last_mouse_move = Some(Instant::now());
    }
    let idle = state
        .last_mouse_move
        .map(|t| t.elapsed() > Duration::from_secs(2))
        .unwrap_or(false);
    let allow_fs_controls = controller
        .ui_state()
        .vlc_preferences
        .show_controls_in_fullscreen;
    let chrome_visible = !state.hide_chrome
        && (options
            || opened
            || menu_open
            || !controller.fullscreen
            || (allow_fs_controls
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
    if state.status && chrome_visible {
        let stats = format!(
            "{} × {}   ·   {:.2} fps   ·   {:.2}×",
            controller.snapshot().video_width,
            controller.snapshot().video_height,
            controller.snapshot().video_fps,
            controller.speed
        );
        ui.painter().text(
            canvas.left_top() + egui::vec2(16., 16.),
            Align2::LEFT_TOP,
            stats,
            FontId::monospace(13.),
            Color32::WHITE,
        );
    }

    // Keyboard shortcuts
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

    // Fullscreen top bar appears when cursor reaches the top edge, stays while hovered,
    // and hides shortly after the cursor leaves.
    let top_bar_rect = Rect::from_min_size(win_rect.min, Vec2::new(win_rect.width(), 40.));
    let fs_top_bar_visible = if fullscreen && !state.hide_chrome {
        let hover_pos = ctx.input(|i| i.pointer.hover_pos());
        let at_top_edge = hover_pos.is_some_and(|p| p.y <= win_rect.top() + 12.);
        let hovering_bar = hover_pos.is_some_and(|p| top_bar_rect.expand(4.).contains(p));
        let was_visible = state
            .fs_top_bar_last_hover
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
        if at_top_edge || (was_visible && (hovering_bar || menu_open)) {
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
    if fs_top_bar_visible {
        ctx.set_cursor_icon(CursorIcon::Default);
        bar::header(ui, top_bar_rect, controller, &mut state, &mut opened);
    }

    // Header + Bottom bar + Seek bar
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

    let modal_open = state.dialog.is_some();
    if editing {
        (state.advanced, state.compact) = saved_layout;
    }
    menus::modal(&ctx, controller, &mut state);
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

    // Track play/pause transitions for the crisp VLC-redesign play/pause triangle OSD.
    if let Some(prev_playing) = state.last_playing {
        if prev_playing != controller.playing && controller.snapshot().token != 0 {
            state.play_osd = Some((controller.playing, Instant::now()));
        }
    }
    state.last_playing = Some(controller.playing);

    // Top-right timestamp OSD during seeking / skipping (matches VLC redesign: "02:46 / 12:42")
    let top_y = canvas.top() + if fullscreen { 18. } else { 14. };
    let mut osd_y = top_y;
    let show_time_osd = state.is_dragging_seek
        || state
            .skipped
            .is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(1400));
    if show_time_osd && controller.duration > 0.0 {
        let cur = state
            .seek_preview
            .or_else(|| state.seek_hold.map(|(p, _)| p))
            .unwrap_or(controller.current_time)
            .clamp(0.0, controller.duration);
        let skip_prefix = state
            .skipped
            .filter(|(_, t)| t.elapsed() < Duration::from_millis(1400) && !state.is_dragging_seek)
            .map(|(delta, _)| {
                if delta >= 0.0 {
                    format!("+{:.0}s  ·  ", delta)
                } else {
                    format!("{:.0}s  ·  ", delta)
                }
            })
            .unwrap_or_default();
        let text = format!("{skip_prefix}{} / {}", fmt_time(cur), fmt_time(controller.duration));
        let alpha = if state.is_dragging_seek {
            1.0_f32
        } else {
            let age = state.skipped.map(|(_, t)| t.elapsed().as_secs_f32()).unwrap_or(0.0);
            if controller.ui_state().prefers_reduced_motion {
                1.0
            } else {
                ((1.4 - age) / 0.25).clamp(0.0, 1.0)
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

    // Unified top-right text OSD for track changes, speed, volume, etc. (old dark pill OSD removed)
    if let Some((text, ts)) = state.osd.clone() {
        let age = ts.elapsed().as_secs_f32();
        if age < 1.8 {
            let opacity = if controller.ui_state().prefers_reduced_motion {
                1.0
            } else {
                (age / 0.12).min((1.8 - age) / 0.28).clamp(0.0, 1.0)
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
            state.osd = None;
        }
    }

    // Brief play/pause icon OSD on toggle (matches VLC redesign triangle overlay)
    if let Some((is_playing, ts)) = state.play_osd {
        let age = ts.elapsed().as_secs_f32();
        if age < 0.72 {
            let opacity = if controller.ui_state().prefers_reduced_motion {
                1.0
            } else {
                (1.0 - (age / 0.72).powi(2)).clamp(0.0, 1.0)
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

    // In-Player PiP floating mini card with smooth open/close scale+slide+fade & hover fade
    // (matches PIPPlayer.qml inside the player window; separate from standalone OS PiP `toggle_pip`).
    let ipip_dur = if controller.ui_state().prefers_reduced_motion { 0.0 } else { 0.22 };
    let ipip_raw = ctx.animate_bool_with_time(Id::unique("vlc_ipip_anim"), state.inside_pip_open, ipip_dur);
    if ipip_raw > 0.005 {
        let ease = 1.0 - (1.0 - ipip_raw).powi(3);
        let scale = 0.90 + 0.10 * ease;
        let slide_y = (1.0 - ease) * 18.0;
        let card_size = Vec2::new(320., 180.) * scale;
        let margin = 16.;
        let default_min = Pos2::new(
            (canvas.right() - 320. - margin).max(canvas.left() + margin),
            (bar_rect.top() - 180. - margin).max(canvas.top() + margin),
        );
        // Gently clamp offset back inside window bounds when resizing.
        let target_x = (default_min.x + state.inside_pip_offset.x)
            .clamp(canvas.left() + 8., (canvas.right() - 320. - 8.).max(canvas.left() + 8.));
        let target_y = (default_min.y + state.inside_pip_offset.y)
            .clamp(canvas.top() + 8., (bar_rect.top() - 180. - 8.).max(canvas.top() + 8.));
        state.inside_pip_offset += (Vec2::new(target_x - default_min.x, target_y - default_min.y)
            - state.inside_pip_offset)
            * 0.35;
        let card_center = Pos2::new(target_x + 160., target_y + 90. + slide_y);
        let card_rect = Rect::from_center_size(card_center, card_size);

        egui::Area::new(Id::unique("vlc_inside_pip"))
            .order(Order::Foreground)
            .fade_in(false)
            .fixed_pos(card_rect.min)
            .show(&ctx, |ui| {
                ui.multiply_opacity(ease);
                let (rect, drag_resp) = ui.allocate_exact_size(card_size, Sense::click_and_drag());
                if drag_resp.dragged() {
                    state.inside_pip_offset += drag_resp.drag_delta();
                }
                let hot = drag_resp.hovered() || ui.rect_contains_pointer(rect);
                let hover_a = ctx.animate_bool_with_time(
                    Id::unique("vlc_ipip_hover"),
                    hot,
                    if controller.ui_state().prefers_reduced_motion { 0.0 } else { 0.14 },
                );
                let p = ui.painter();
                // Smooth shadow + card frame
                p.rect_filled(
                    rect.expand(3.),
                    11,
                    Color32::from_black_alpha((120. * ease) as u8),
                );
                p.rect(
                    rect,
                    8,
                    pal.tokens.bg_a3,
                    Stroke::new(1., pal.tokens.divider_bright),
                    StrokeKind::Inside,
                );
                // Top preview area
                let video_r = Rect::from_min_size(
                    rect.min + Vec2::new(6., 6.),
                    Vec2::new(rect.width() - 12., (rect.height() - 58.).max(60.)),
                );
                p.rect_filled(video_r, 6, Color32::from_rgb(12, 12, 14));
                p.rect_stroke(video_r, 6, Stroke::new(1., pal.tokens.bg_b2), StrokeKind::Inside);

                // Subtle hover scrim
                if hover_a > 0.01 {
                    p.rect_filled(video_r, 6, Color32::from_black_alpha((hover_a * 115.) as u8));
                }

                // Play/pause center button (always subtly visible, brightens on hover)
                let center_a = (0.65 + 0.35 * hover_a).clamp(0.0, 1.0);
                let play_r = Rect::from_center_size(video_r.center(), Vec2::splat(42. * scale));
                let play_resp = ui
                    .interact(play_r, Id::unique("ipip_play"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.circle_filled(
                    play_r.center(),
                    20. * scale,
                    if play_resp.hovered() {
                        pal.accent
                    } else {
                        Color32::from_black_alpha((150. * center_a) as u8)
                    },
                );
                icons::draw_svg_icon(
                    p,
                    play_r.center(),
                    20. * scale,
                    Color32::from_rgba_unmultiplied(255, 255, 255, (255. * center_a) as u8),
                    if controller.playing { "pause" } else { "play" },
                );
                if play_resp.clicked() {
                    controller.toggle();
                }

                // Prev / Next + Pop-out + Close fade smoothly on hover
                if hover_a > 0.02 {
                    let h_col = Color32::from_rgba_unmultiplied(255, 255, 255, (255. * hover_a) as u8);
                    for (dx, icon, is_next) in [(-56., "previous", false), (56., "next", true)] {
                        let br = Rect::from_center_size(
                            video_r.center() + Vec2::new(dx * scale, 0.),
                            Vec2::splat(30. * scale),
                        );
                        let resp = ui
                            .interact(br, Id::unique(("ipip_nav", is_next)), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            p.circle_filled(br.center(), 14. * scale, Color32::from_black_alpha((160. * hover_a) as u8));
                        }
                        icons::draw_svg_icon(p, br.center(), 16. * scale, h_col, icon);
                        if resp.clicked() {
                            if is_next {
                                controller.next();
                            } else {
                                controller.prev();
                            }
                        }
                    }

                    // Top-left: pop out to Standalone OS PiP
                    let pop_r = Rect::from_center_size(video_r.min + Vec2::new(18., 18.), Vec2::splat(26.));
                    let pop_resp = ui
                        .interact(pop_r, Id::unique("ipip_popout"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Pop out to standalone PiP");
                    if pop_resp.hovered() {
                        p.circle_filled(pop_r.center(), 12., Color32::from_black_alpha((170. * hover_a) as u8));
                    }
                    icons::draw_svg_icon(p, pop_r.center(), 14., h_col, "pip");
                    if pop_resp.clicked() {
                        state.inside_pip_open = false;
                        controller.action_mut().toggle_pip = true;
                    }

                    // Top-right: close In-Player PiP
                    let close_r = Rect::from_center_size(video_r.right_top() + Vec2::new(-18., 18.), Vec2::splat(26.));
                    let close_resp = ui
                        .interact(close_r, Id::unique("ipip_close"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Close in-player PiP");
                    if close_resp.hovered() {
                        p.circle_filled(close_r.center(), 12., Color32::from_black_alpha((170. * hover_a) as u8));
                    }
                    icons::draw_svg_icon(p, close_r.center(), 13., h_col, "close");
                    if close_resp.clicked() {
                        state.inside_pip_open = false;
                    }
                }

                // Mini orange progress bar
                let prog_r = Rect::from_min_size(
                    Pos2::new(video_r.left(), video_r.bottom() + 6.),
                    Vec2::new(video_r.width(), 4.),
                );
                p.rect_filled(prog_r, 2, pal.tokens.bg_b2);
                if controller.duration > 0. {
                    let frac = (controller.current_time / controller.duration).clamp(0., 1.) as f32;
                    p.rect_filled(
                        Rect::from_min_size(prog_r.min, Vec2::new(prog_r.width() * frac, 4.)),
                        2,
                        pal.accent,
                    );
                }

                // Title + timestamp footer
                let title = valor_player::resolve_snapshot_title(
                    controller.snapshot(),
                    controller.ui_state().remote_title.as_deref(),
                );
                let title_g = crate::cnx_player::elide_middle(
                    ui.ctx(),
                    if title.trim().is_empty() { "Now Playing" } else { &title },
                    fonts::inter_medium(12.5),
                    rect.width() - 92.,
                );
                p.galley(
                    Pos2::new(rect.left() + 10., prog_r.bottom() + 9.),
                    title_g,
                    pal.tokens.fg_a1,
                );
                p.text(
                    Pos2::new(rect.right() - 10., prog_r.bottom() + 16.),
                    Align2::RIGHT_CENTER,
                    fmt_time(controller.current_time),
                    fonts::inter_regular(11.5),
                    pal.tokens.fg_a3,
                );
                if drag_resp.double_clicked() {
                    state.inside_pip_open = false;
                }
            });
    }

    if (controller.buffering || seeking) && controller.error().is_none() {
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
    controller.skip_to(target, true);
    let total = state
        .skipped
        .filter(|(v, t)| t.elapsed() < Duration::from_millis(1400) && v.signum() == delta.signum())
        .map_or(0., |v| v.0)
        + target
        - base;
    state.skipped = Some((total, Instant::now()));
    state.osd_push(format!(
        "{} {:.0} s",
        if delta > 0. { "Forward" } else { "Back" },
        total.abs()
    ));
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
fn vlc_toolbar_opens_options_and_tracks() {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
    let tokens = crate::shell_tokens::ShellTokens::default();
    let snapshot = valor_player::PlayerSnapshot::default();
    for (slot, expected_tab, is_context) in
        [(169., 5u8, false), (127., 6u8, false), (0., 0u8, true)]
    {
        let ctx = egui::Context::default();
        let mut state = crate::player_ui::PlayerUiState::default();
        let pos = if is_context {
            rect.center()
        } else {
            Pos2::new(rect.right() - slot, rect.bottom() - 28.)
        };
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
fn header_menu_opens_all_eight_submenus() {
    let snapshot = valor_player::PlayerSnapshot::default();
    let tokens = crate::shell_tokens::ShellTokens::default();
    for (name, expected) in menus::HEADERS.into_iter().zip([
        "Open file…",
        "Stop",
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
        let mut path: Vec<&str> = vec!["__menu__", name];
        if name == "Tools" {
            path.push("Track synchronization…");
            path.push("Apply");
        } else if name == "Playback" {
            path.push("Speed");
            path.push("1.5×");
        }
        for &label in &path {
            let mut target = if label == "__menu__" {
                Pos2::new(65., 20.)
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
            if label == name {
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
    let mut last = VlcState::default();
    // The right edge of the exported volume bar and the Lists button.
    for x in [1076., 1245.] {
        for pressed in [None, Some(true), Some(false)] {
            last = run(&snap, Pos2::new(x, 693.), pressed);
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
    assert!(commands.iter().any(
        |cmd| matches!(cmd, valor_player::PlayerCommand::SetVolume { volume, .. } if *volume == 200.)
    ));
}

#[test]
fn vlc_fullscreen_floats_without_header() {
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
                    assert_eq!(r.rect.width(), (width - 24.).min(900.));
                    assert_eq!(r.rect.bottom(), rect.bottom() - 32.);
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
        let toolbar = Pos2::new(w - if settings { 85. } else { 35. }, h - 28.);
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
            assert!(targets.contains_key(&format!("Advanced {tab}")), "{targets:?}");
            assert!(!targets.contains_key("Search"));
        } else {
            assert!(commands.iter().any(|cmd| matches!(cmd, valor_player::PlayerCommand::JumpToQueue { index: 1, .. })));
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

    // 1. Quick panel tabs & EQ preset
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

    // 2. Right panel Bookmarks & Chapters tabs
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

    // 3. Customize Player modal saves custom controls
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

    // 4. Welcome onboarding modal steps through all 3 screens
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

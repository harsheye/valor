pub mod icons;
pub mod mini;
pub mod next_ep;
pub mod panels;
pub mod tokens;

use self::icons::{draw_icon, CinemaIcon};
use self::panels::{
    accessible_button, begin_panel_close, panel_is_finished_closing, panel_open_amount,
    render_audio_subtitles_panel, render_episodes_panel, render_next_episode_panel,
    render_speed_panel, render_stats_panel, CinemaPanel, CinemaState,
};
use self::tokens::CinemaTokens;
use crate::player_controller::{PlayerController, PlayerEvent};
use crate::skins::PlayerSkin;
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Order, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};
use std::time::{Duration, Instant};
use valor_player::PlaybackState;

pub struct CinemaSkin;

pub(crate) fn segment_button(
    ui: &mut Ui, rect: Rect, id: Id, label: &str, font_size: f32, tk: &CinemaTokens,
) -> egui::Response {
    let response = accessible_button(ui, rect, id, label, tk);
    let active = response.hovered() || response.has_focus();
    let fill = if active { Color32::WHITE } else { Color32::from_black_alpha(208) };
    ui.painter().rect_filled(rect, tk.panel_radius, fill);
    ui.painter().rect_stroke(rect, tk.panel_radius, Stroke::new(1.5, tk.outline_white), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(font_size),
        if active { Color32::BLACK } else { tk.text_primary });
    response
}

impl PlayerSkin for CinemaSkin {
    fn id(&self) -> &'static str {
        "cinema"
    }

    fn name(&self) -> &'static str {
        "Cinema"
    }

    fn mount(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.insert_temp(Id::unique("cinema_skin_state"), CinemaState::default());
        });
    }

    fn unmount(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.remove::<CinemaState>(Id::unique("cinema_skin_state"));
        });
        ctx.set_cursor_icon(CursorIcon::Default);
    }

    fn render(&self, container: &mut Ui, controller: &mut PlayerController<'_>) {
        render_cinema(container, controller);
    }
}

use super::fmt_time;

fn draw_gradient_rect(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    let i0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(i0, i0 + 1, i0 + 2);
    mesh.add_triangle(i0, i0 + 2, i0 + 3);
    painter.add(Shape::mesh(mesh));
}

struct SlotIcon {
    icon: CinemaIcon,
    solid: bool,
    active: bool,
}

fn draw_slot_button(
    ui: &mut Ui,
    slot_rect: Rect,
    id: Id,
    label: &str,
    SlotIcon { icon, solid: is_solid, active: panel_active }: SlotIcon,
    tk: &CinemaTokens,
    prefers_reduced: bool,
) -> egui::Response {
    let resp = accessible_button(ui, slot_rect, id, label, tk);
    let target_scale = if resp.is_pointer_button_down_on() {
        0.94
    } else if resp.hovered() || panel_active {
        1.15
    } else {
        1.0
    };
    let anim_t = if prefers_reduced {
        target_scale
    } else {
        ui.ctx().animate_value_with_time(id.with("hover_scale"), target_scale, 0.075)
    };
    let size = tk.icon_size * anim_t;
    let stroke_w = if is_solid { 0.0 } else { tk.icon_stroke * anim_t.sqrt() };
    let color = if panel_active || resp.hovered() {
        tk.text_primary
    } else {
        Color32::from_rgb(0xe8, 0xe8, 0xe8)
    };
    draw_icon(ui.painter(), slot_rect.center(), size, stroke_w, color, icon);
    resp
}

fn trigger_cinema_skip(
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
    delta: f64,
) {
    let base_pos = state
        .seek_hold
        .filter(|(_, ts)| ts.elapsed() < Duration::from_millis(900))
        .map(|(t, _)| t)
        .unwrap_or(controller.current_time);
    let dur = controller.duration.max(0.0);
    let target = if dur > 0.0 {
        (base_pos + delta).clamp(0.0, dur)
    } else {
        (base_pos + delta).max(0.0)
    };
    if !controller.can_seek() { return; }
    let target = controller.snapshot().seek_target(target);
    state.seek_hold = Some((target, Instant::now()));
    controller.skip_to(target, true);

}

fn trigger_volume_osd(state: &mut CinemaState, volume: f64, muted: bool) {
    state.volume_osd_value = Some((volume.clamp(0.0, valor_player::MAX_VOLUME), muted));
    state.volume_osd_until = Some(Instant::now() + Duration::from_millis(1200));
}

fn draw_cinema_volume_osd(
    ui: &mut Ui,
    win_rect: Rect,
    tk: &CinemaTokens,
    state: &mut CinemaState,
    prefers_reduced: bool,
) {
    let Some(until) = state.volume_osd_until else {
        return;
    };
    let now = Instant::now();
    if now >= until {
        state.volume_osd_until = None;
        return;
    }
    let Some((vol, muted)) = state.volume_osd_value else {
        return;
    };
    let rem = (until - now).as_secs_f32();
    let alpha = if prefers_reduced { 1.0 } else { (rem / 0.35).clamp(0.0, 1.0) };
    let a_bg = (alpha * 215.0) as u8;
    let a_fg = (alpha * 255.0) as u8;

    let pill_r = Rect::from_center_size(
        Pos2::new(win_rect.center().x, win_rect.top() + tk.px(72.0)),
        Vec2::new(tk.px(260.0), tk.px(52.0)),
    );
    ui.painter().rect_filled(
        pill_r,
        tk.pill_radius,
        Color32::from_rgba_unmultiplied(0x26, 0x26, 0x26, a_bg),
    );
    let icon = volume_icon(muted, vol);
    draw_icon(
        ui.painter(),
        Pos2::new(pill_r.left() + tk.px(28.0), pill_r.center().y),
        tk.px(26.0),
        tk.px(2.5),
        Color32::from_rgba_unmultiplied(255, 255, 255, a_fg),
        icon,
    );
    let track_r = Rect::from_min_size(
        Pos2::new(pill_r.left() + tk.px(54.0), pill_r.center().y - tk.px(3.0)),
        Vec2::new(tk.px(130.0), tk.px(6.0)),
    );
    ui.painter().rect_filled(
        track_r,
        CornerRadius::same(3),
        Color32::from_rgba_unmultiplied(90, 90, 90, a_fg),
    );
    let frac = if muted { 0.0 } else { (vol / valor_player::MAX_VOLUME).clamp(0.0, 1.0) as f32 };
    if frac > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_size(track_r.min, Vec2::new(track_r.width() * frac, track_r.height())),
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(tk.accent.r(), tk.accent.g(), tk.accent.b(), a_fg),
        );
    }
    let pct_str = if muted {
        "Muted".to_string()
    } else {
        format!("{}%", vol.round() as u32)
    };
    ui.painter().text(
        Pos2::new(pill_r.right() - tk.px(16.0), pill_r.center().y),
        Align2::RIGHT_CENTER,
        pct_str,
        FontId::proportional(tk.px(18.0)),
        Color32::from_rgba_unmultiplied(255, 255, 255, a_fg),
    );
    if !prefers_reduced {
        ui.ctx().request_repaint_after(Duration::from_millis(32));
    }
}

pub(crate) fn panel_tokens(win_rect: Rect, colors: &crate::shell_tokens::ShellTokens) -> CinemaTokens {
    let mut tk = CinemaTokens::for_viewport(win_rect, colors.accent);
    if colors.skin.id == "netflix" {
        tk.panel_bg = colors.card_fill;
        tk.body_bg = colors.window_bg;
        tk.hover_bg = colors.hover_fill;
        tk.text_primary = colors.text_primary;
        tk.text_secondary = colors.text_secondary;
        tk.track_bg = colors.scrubber_track;
        tk.divider = colors.divider;
    }
    tk
}

pub(crate) fn utility_rects(win: Rect, tk: &CinemaTokens) -> [Rect; 4] {
    let size = tk.top_back_glyph;
    let right = win.right() - tk.top_back_left;
    std::array::from_fn(|index| {
        let x = right - size - (3 - index) as f32 * (size + tk.px(22.));
        Rect::from_min_size(Pos2::new(x, win.top() + tk.top_back_top), Vec2::splat(size))
    })
}

fn utility_button(
    ui: &mut Ui, rect: Rect, id: Id, label: &str, active: bool,
    tk: &CinemaTokens, reduced: bool,
) -> (egui::Response, f32, Color32) {
    let response = accessible_button(ui, rect, id, label, tk);
    let hot = response.hovered() || response.has_focus();
    let target = if response.is_pointer_button_down_on() { 0.94 } else if hot { 1.1 } else { 1. };
    let scale = if reduced { target } else {
        ui.ctx().animate_value_with_time(id.with("hover_scale"), target, 0.075)
    };
    let color = if active { tk.accent } else if hot { tk.text_primary } else { Color32::from_gray(232) };
    (response, rect.width() * scale, color)
}

fn render_cinema(ui: &mut Ui, controller: &mut PlayerController<'_>) {
    let ctx = ui.ctx().clone();
    let win_rect = ui.max_rect();
    let colors = controller.tokens();
    let mut tk = panel_tokens(win_rect, colors);
    if crate::player_ui::fullscreen_layout(&ctx, controller.fullscreen) {
        let shift = tk.px(22.);
        tk.control_row_bottom -= shift;
        tk.seekbar_bottom -= shift;
        tk.panel_bottom_anchor -= shift;
    }
    let prefers_reduced = controller.ui_state().prefers_reduced_motion;

    let mut state = ctx
        .data(|d| d.get_temp::<CinemaState>(Id::unique("cinema_skin_state")))
        .unwrap_or_default();

    let item_id_str = controller
        .current_item
        .as_ref()
        .map(|i| i.id.clone())
        .unwrap_or_default();
    if controller.events().iter().any(|ev| matches!(ev, PlayerEvent::ItemChanged(_))) {
        state.dismissed_next_ep_for_item = None;
        state.dismissed_intro_for_item = None;
        state.next_ep_countdown_started = None;
        state.selected_episode = None;
        state.selected_season = controller.series().map(|s| s.current_season);
    }

    let pointer_moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.25 || i.pointer.any_pressed());
    if pointer_moved {
        state.last_mouse_move = Instant::now();
    }
    if controller.playing {
        state.last_pause_at = None;
    } else if state.last_pause_at.is_none() {
        state.last_pause_at = Some(Instant::now());
    }

    if let Some((held, ts)) = state.seek_hold {
        if ts.elapsed() > Duration::from_millis(900)
            || ((controller.current_time - held).abs() < 1.5 && ts.elapsed() > Duration::from_millis(120))
        {
            state.seek_hold = None;
        }
    }

    let cast_t = crate::cast_ui::player_cast_progress(ui.ctx());
    if cast_t > 0. { state.pending_click_at = None; }
    if let Some(clicked_at) = state.pending_click_at {
        if clicked_at.elapsed() >= Duration::from_millis(220) {
            state.pending_click_at = None;
            controller.toggle();
        } else {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
    }

    let has_next_ep_backdrop = ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique("cinema_next_ep_rendered_rect")))
        .is_some_and(|(_, dim)| dim > 0.001);
    if !has_next_ep_backdrop {
        ui.painter().rect_filled(win_rect, CornerRadius::ZERO, Color32::BLACK);
    }
    if let Some(shape) = controller.take_video_shape() {
        ui.painter().add(shape);
    }
    let seeking = controller.snapshot().seek_in_progress;
    crate::player_ui::poll_skip_transition(controller.ui_state_mut(), seeking);

    if let Some(raw_err) = controller.error().map(|s| s.to_string()) {
        match crate::playback_dialog::themed(ui.ctx(), &raw_err, controller.tokens().skin.id == "netflix") {
            Some(crate::playback_dialog::Choice::Retry) => {
                controller.action_mut().retry_playback = true;
                let token = controller.snapshot().token;
                controller.raw_command(valor_player::PlayerCommand::Retry {token});
            }
            Some(crate::playback_dialog::Choice::Back) => controller.exit(),
            None => {}
        }
    }

    let panel_open_now = cast_t > 0. || state.active_panel.is_some() || state.volume_popup_open;
    let canvas_resp = if panel_open_now {
        ui.interact(
            Rect::NOTHING,
            Id::unique("cinema_video_canvas_panel_open"),
            Sense::hover(),
        )
    } else {
        ui.interact(win_rect, Id::unique("cinema_video_canvas"), Sense::click())
    };
    if canvas_resp.double_clicked() {
        state.pending_click_at = None;
        controller.toggle_fullscreen();
    } else if canvas_resp.clicked() {
        if state.active_panel.is_some() {
            begin_panel_close(&mut state);
        } else {
            state.pending_click_at = Some(Instant::now());
        }
    }

    let series_opt = controller.ui_state().series_data.clone();
    let has_series = series_opt.as_ref().is_some_and(|s| s.has_episodes());
    let next_ep_opt = series_opt.as_ref().and_then(|s| s.next_episode.clone());
    let credits_trigger = series_opt
        .as_ref()
        .and_then(|s| s.effective_credits_start(controller.duration));
    let mut explicit_credits = controller.ui_state().bookmarks.iter()
        .filter(|b| matches!(b.category.as_str(), "credits" | "outro")).peekable();
    let in_credits_window = !controller.ui_state().no_outro && controller.duration > 1.0 &&
        if explicit_credits.peek().is_some() {
            explicit_credits.any(|b| controller.current_time >= b.start_secs
                && controller.ui_state().segment_end(b, controller.duration)
                    .is_some_and(|end| end >= controller.duration - 0.5))
        } else {
            credits_trigger.is_some_and(|cs| controller.current_time >= cs)
        };
    let next_ep_dismissed = state.dismissed_next_ep_for_item.as_deref() == Some(&item_id_str);
    let show_next_ep_auto = controller.ui_state().auto_next && in_credits_window && next_ep_opt.is_some() && !next_ep_dismissed;

    let has_text_focus = ctx.egui_wants_keyboard_input();
    let mut jump_tenth: Option<f64> = None;
    let mut toggle_play = false;
    let mut skip_delta: Option<f64> = None;
    let mut vol_delta: Option<f64> = None;
    let mut toggle_mute = false;
    let mut toggle_fs = false;
    let mut skip_intro_req = false;
    let mut next_ep_req = false;
    let mut esc_req = false;

    ctx.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
            esc_req = true;
        }
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
            vol_delta = Some(5.0);
        }
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
            vol_delta = Some(-5.0);
        }
        if !has_text_focus {
            if i.consume_key(egui::Modifiers::NONE, Key::Space)
                || i.consume_key(egui::Modifiers::NONE, Key::K)
            {
                toggle_play = true;
            }
            let left = i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowLeft);
            let right = i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowRight);
            if left != right {
                skip_delta = Some(10. * (right as f64 - left as f64));
            }
            if i.consume_key(egui::Modifiers::NONE, Key::M) {
                toggle_mute = true;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::F) {
                toggle_fs = true;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::S) {
                skip_intro_req = true;
            }
            if i.consume_key(egui::Modifiers::SHIFT, Key::N) {
                next_ep_req = true;
            }
            let num_keys = [
                Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4,
                Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9,
            ];
            for (idx, k) in num_keys.iter().enumerate() {
                if i.consume_key(egui::Modifiers::NONE, *k) {
                    jump_tenth = Some(idx as f64 / 10.0);
                }
            }
        }
    });

    if toggle_play {
        controller.toggle();
    }
    if let Some(d) = skip_delta {
        trigger_cinema_skip(controller, &mut state, d);
    }
    if let Some(vd) = vol_delta {
        let next_v = (controller.volume + vd).clamp(0.0, valor_player::MAX_VOLUME);
        controller.set_muted(false);
        controller.set_volume(next_v);
        trigger_volume_osd(&mut state, next_v, false);
    }
    if toggle_mute {
        let next_m = !controller.muted;
        controller.set_muted(next_m);
        trigger_volume_osd(&mut state, controller.volume, next_m);
    }
    if toggle_fs {
        controller.toggle_fullscreen();
    }
    if skip_intro_req {
        let current = controller.ui_state().bookmarks.iter().find_map(|b| {
            let end = b.end_secs?;
            (matches!(b.category.as_str(), "intro" | "recap") && controller.current_time >= b.start_secs
                && controller.current_time < end).then_some(end)
        });
        if let Some(end) = current { controller.skip_to(end, true); }
    }
    if next_ep_req && next_ep_opt.is_some() {
        controller.next();
    }
    if let Some(frac) = jump_tenth {
        if controller.duration > 0.0 {
            controller.seek(controller.duration * frac);
        }
    }
    if esc_req {
        if state.volume_popup_open {
            state.volume_popup_open = false;
        } else if state.active_panel.is_some() {
            begin_panel_close(&mut state);
        } else if show_next_ep_auto {
            state.dismissed_next_ep_for_item = Some(item_id_str.clone());
        } else if controller.fullscreen {
            controller.toggle_fullscreen();
        } else {
            controller.exit();
        }
    }

    let panel_open = state.active_panel.is_some() || show_next_ep_auto || state.volume_popup_open;
    let skipping = controller.snapshot().seek_in_progress || controller.ui_state().skip_transition.is_some();
    let chrome_visible = cast_t > 0. || (!skipping && controller.snapshot().state == PlaybackState::Paused)
        || panel_open
        || state.panel_hover.is_some()
        || state.is_dragging_seek
        || state.last_mouse_move.elapsed() < Duration::from_secs(3);

    let alpha = crate::cnx_player::controls_alpha(&ctx, chrome_visible, prefers_reduced);
    tk.sub_bottom_offset = tk.seekbar_bottom + tk.px(20.);
    let margin = (tk.sub_bottom_offset * 720. / win_rect.height().max(1.)).ceil() as i64;
    if let Some(cmd) = crate::cnx_player::subtitle_margin_change(ui, controller.snapshot().token, margin) {
        controller.raw_command(cmd);
    }
    if let Some(delay) = Duration::from_secs(3).checked_sub(state.last_mouse_move.elapsed()) {
        ctx.request_repaint_after(delay);
    }
    if alpha <= 0. {
        ctx.set_cursor_icon(CursorIcon::None);
    }

    if !controller.cues.trim().is_empty() {
        render_subtitles(ui.painter(), win_rect, &tk, &controller.cues, controller);
    }

    draw_cinema_volume_osd(ui, win_rect, &tk, &mut state, prefers_reduced);

    let cached_skip = controller
        .ui_state()
        .skip_transition
        .as_ref()
        .is_some_and(|tr| tr.suppresses_spinner(controller.snapshot()));
    if (controller.buffering || seeking) && !cached_skip && controller.error().is_none() {
        crate::spinner::buffering_loader(ui, win_rect, tk.accent, prefers_reduced, controller.snapshot());
    }

    if controller.snapshot().state == PlaybackState::Finished && next_ep_opt.is_none() {
        let card_w = tk.px(520.0).min(win_rect.width() - tk.px(48.0));
        let card_h = tk.px(200.0);
        let card_rect = Rect::from_center_size(win_rect.center(), Vec2::new(card_w, card_h));
        ui.painter().rect_filled(card_rect, tk.panel_radius, tk.panel_bg);
        ui.painter().text(
            Pos2::new(card_rect.center().x, card_rect.top() + tk.px(48.0)),
            Align2::CENTER_CENTER,
            "Playback Complete",
            FontId::proportional(tk.px(34.0)),
            tk.text_primary,
        );
        let btn_w = tk.px(200.0);
        let btn_h = tk.px(54.0);
        let watch_again_rect = Rect::from_min_size(
            Pos2::new(
                card_rect.center().x - btn_w - tk.px(12.0),
                card_rect.bottom() - btn_h - tk.px(34.0),
            ),
            Vec2::new(btn_w, btn_h),
        );
        ui.painter().rect_filled(watch_again_rect, tk.panel_radius, tk.accent);
        ui.painter().text(
            watch_again_rect.center(),
            Align2::CENTER_CENTER,
            "Watch again",
            FontId::proportional(tk.px(24.0)),
            tk.text_primary,
        );
        if accessible_button(ui, watch_again_rect, Id::unique("cinema_watch_again_btn"), "Watch again", &tk).clicked() {
            controller.seek(0.0);
            controller.play();
        }
        if has_series {
            let eps_rect = Rect::from_min_size(
                Pos2::new(
                    card_rect.center().x + tk.px(12.0),
                    card_rect.bottom() - btn_h - tk.px(34.0),
                ),
                Vec2::new(btn_w, btn_h),
            );
            ui.painter().rect_filled(eps_rect, tk.panel_radius, tk.hover_bg);
            ui.painter().text(
                eps_rect.center(),
                Align2::CENTER_CENTER,
                "Episodes",
                FontId::proportional(tk.px(24.0)),
                tk.text_primary,
            );
            if accessible_button(ui, eps_rect, Id::unique("cinema_end_episodes_btn"), "Episodes", &tk).clicked() {
                state.queue_tab = !has_series;
                state.active_panel = Some(CinemaPanel::Episodes);
                state.scroll_current_ep_into_view = true;
            }
        }
    }

    let skip_ready = controller.snapshot().state == PlaybackState::Playing
        && controller.duration > 1.0
        && !controller.snapshot().seek_in_progress
        && crate::player_ui::has_buffered_playback(controller.snapshot());
    let active = skip_ready
        .then(|| {
            controller.ui_state().bookmarks.iter().find_map(|bm| {
                let label = match bm.category.as_str() {
                    "intro" => "Skip Intro",
                    "recap" => "Skip Recap",
                    "preview" => "Skip Preview",
                    _ => return None,
                };
                let end = bm.end_secs?;
                (controller.current_time >= bm.start_secs && controller.current_time < end - 0.5)
                    .then(|| (bm.id.clone(), label, end))
            })
        })
        .flatten();
    if let Some((id, label, end)) = active {
        if state.dismissed_intro_for_item.as_ref() != Some(&id) {
            let btn_rect = Rect::from_min_size(
                Pos2::new(
                    win_rect.right() - tk.px(230.0),
                    win_rect.bottom() - tk.panel_bottom_anchor - tk.px(80.0),
                ),
                Vec2::new(tk.px(180.0), tk.px(56.0)),
            );
            if segment_button(ui, btn_rect, Id::unique("cinema_skip_intro_btn"), label, tk.px(24.), &tk).clicked() {
                controller.skip_to(end, true);
                state.dismissed_intro_for_item = Some(id);
            }
        }
    }

    let outro_end = skip_ready
        .then(|| {
            controller.ui_state().bookmarks.iter().find_map(|bm| {
                if !matches!(bm.category.as_str(), "credits" | "outro") { return None; }
                let end = controller.ui_state().segment_end(bm, controller.duration)?;
                (controller.current_time >= bm.start_secs && controller.current_time < end - 0.5).then_some(end)
            })
        })
        .flatten();
    if let Some(end) = outro_end {
        let can_next = next_ep_opt.is_some() && end >= controller.duration - 0.5;
        if !(can_next && show_next_ep_auto) {
            let lbl = if can_next { "Next Episode" } else { "Skip Credits" };
            let btn_rect = Rect::from_min_size(
                Pos2::new(
                    win_rect.right() - tk.px(250.0),
                    win_rect.bottom() - tk.panel_bottom_anchor - tk.px(80.0),
                ),
                Vec2::new(tk.px(200.0), tk.px(56.0)),
            );
            if segment_button(ui, btn_rect, Id::unique("cinema_skip_outro_btn"), lbl, tk.px(22.), &tk).clicked() {
                if can_next {
                    controller.next();
                } else {
                    controller.skip_to(end, true);
                }
            }
        }
    }

    let mut audio_subs_x = win_rect.right() - tk.px(250.0);
    let mut speed_x = win_rect.right() - tk.px(150.0);
    let previous_hover = state.panel_hover.take();
    let mut current_hover = None;
    let mut dwell_elapsed = |panel: CinemaPanel| {
        let started = previous_hover
            .filter(|(candidate, _)| *candidate == panel)
            .map_or_else(Instant::now, |(_, started)| started);
        current_hover = Some((panel, started));
        let delay = Duration::from_millis(90);
        let elapsed = started.elapsed();
        if elapsed < delay {
            ctx.request_repaint_after(delay - elapsed);
        }
        elapsed >= delay
    };
    let mut hover_trigger_rect: Option<Rect> = None;

    if alpha > 0. {
        let opacity = ui.opacity();
        ui.multiply_opacity(alpha);
        let top_grad = Rect::from_min_size(win_rect.min, Vec2::new(win_rect.width(), tk.top_gradient_h));
        draw_gradient_rect(ui.painter(), top_grad, tk.gradient_top, Color32::TRANSPARENT);

        let bot_grad = Rect::from_min_size(
            Pos2::new(win_rect.left(), win_rect.bottom() - tk.bottom_gradient_h),
            Vec2::new(win_rect.width(), tk.bottom_gradient_h),
        );
        draw_gradient_rect(ui.painter(), bot_grad, Color32::TRANSPARENT, tk.gradient_bottom);

        let back_rect = Rect::from_min_size(
            Pos2::new(win_rect.left() + tk.top_back_left, win_rect.top() + tk.top_back_top),
            Vec2::splat(tk.top_back_glyph),
        );
        let back_resp = accessible_button(ui, back_rect, Id::unique("cinema_top_back"), "Back", &tk);
        draw_icon(
            ui.painter(),
            back_rect.center(),
            tk.top_back_glyph,
            tk.icon_stroke,
            if back_resp.hovered() { tk.text_primary } else { Color32::from_rgb(0xe8, 0xe8, 0xe8) },
            CinemaIcon::Back,
        );
        if back_resp.clicked() {
            controller.exit();
        }

        {
            use crate::player_ui::CinemaZoom;
            let [mini, stats, zoom_rect, cast] = utility_rects(win_rect, &tk);
            let zoom = controller.ui_state().cinema_zoom;
            let zoom_lbl = match zoom {
                CinemaZoom::Off => "None → Fit to sides",
                CinemaZoom::Fit => "Fit to sides → Fill",
                CinemaZoom::Fill => "Fill → None",
            };
            let (response, size, color) = utility_button(ui, zoom_rect, Id::unique("cinema_top_zoom_fill"),
                zoom_lbl, zoom != CinemaZoom::Off, &tk, prefers_reduced);
            draw_icon(ui.painter(), zoom_rect.center(), size, tk.icon_stroke, color,
                if zoom == CinemaZoom::Fill { CinemaIcon::ZoomFit } else { CinemaIcon::ZoomFill });
            if response.on_hover_text(zoom_lbl).clicked() {
                controller.ui_state_mut().cinema_zoom = zoom.next();
                ctx.request_repaint();
            }

            let stats_open = state.active_panel == Some(CinemaPanel::Stats);
            let (response, size, color) = utility_button(ui, stats, Id::unique("cinema_top_stats"),
                "Stream stats", stats_open, &tk, prefers_reduced);
            if response.hovered() {
                hover_trigger_rect = Some(stats);
                if !stats_open && dwell_elapsed(CinemaPanel::Stats) {
                    state.active_panel = Some(CinemaPanel::Stats);
                    state.next_preview_clicked = false;
                    state.panel_hover_leave_at = None;
                }
            }
            let stroke = size / 16.;
            ui.painter().circle_stroke(stats.center(), size * 0.34, Stroke::new(stroke, color));
            ui.painter().text(stats.center(), Align2::CENTER_CENTER, "?",
                FontId::proportional(size * 0.54), color);
            if response.clicked() {
                if state.active_panel == Some(CinemaPanel::Stats) {
                    begin_panel_close(&mut state);
                } else {
                    state.active_panel = Some(CinemaPanel::Stats);
                }
            }
            controller.ui_state_mut().stats_open = state.active_panel == Some(CinemaPanel::Stats);

            let (response, size, color) = utility_button(ui, mini, Id::unique("cinema_top_mini_player"),
                "Minimize player to corner", false, &tk, prefers_reduced);
            crate::icons::paint_asset(ui.painter(), Rect::from_center_size(mini.center(), Vec2::splat(size)),
                "picture-in-picture", color);
            if response.on_hover_text("Mini player (browse app)").clicked() {
                begin_panel_close(&mut state);
                controller.ui_state_mut().stats_open = false;
                controller.ui_state_mut().mini_player = true;
                ctx.request_repaint();
            }

            let (response, size, color) = utility_button(ui, cast, Id::unique("cinema_top_cast"),
                "Cast to device", cast_t > 0., &tk, prefers_reduced);
            draw_icon(ui.painter(), cast.center(), size, tk.icon_stroke, color, CinemaIcon::Cast);
            let over_cast = ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| cast.contains(p)));
            if !over_cast {
                state.cast_hover_since = None;
                state.cast_hover_handled = false;
            }
            if cast_t > 0. && over_cast {
                state.cast_hover_handled = true;
            }
            if response.clicked() || (response.hovered() && cast_t == 0. && !state.cast_hover_handled) {
                let now = ctx.input(|i| i.time);
                let elapsed = now - *state.cast_hover_since.get_or_insert(now);
                if response.clicked() || elapsed >= 0.09 {
                    state.cast_hover_handled = true;
                    if over_cast {
                        crate::cast_ui::track_cast_hover(&ctx);
                    }
                    begin_panel_close(&mut state);
                    state.volume_popup_open = false;
                    controller.action_mut().open_cast_picker = true;
                } else {
                    ctx.request_repaint_after(Duration::from_secs_f64(0.09 - elapsed));
                }
            }
        }

        render_seek_bar(ui, win_rect, &tk, controller, &mut state);

        let row_y = win_rect.bottom() - tk.control_row_bottom - tk.control_row_h;
        let left_start = win_rect.left() + tk.px(28.0);
        let mut lx = left_start;

        let play_rect = Rect::from_min_size(Pos2::new(lx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        let play_icon = if controller.playing { CinemaIcon::Pause } else { CinemaIcon::Play };
        let play_lbl = if controller.playing { "Pause (Space)" } else { "Play (Space)" };
        let play_resp = draw_slot_button(
            ui,
            play_rect,
            Id::unique("cinema_btn_play"),
            play_lbl,
            SlotIcon { icon: play_icon, solid: true, active: false },
            &tk,
            prefers_reduced,
        );
        if play_resp.clicked() {
            controller.toggle();
        }
        lx += tk.slot_w;

        let back10_rect = Rect::from_min_size(Pos2::new(lx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        let back10_resp = draw_slot_button(
            ui,
            back10_rect,
            Id::unique("cinema_btn_back10"),
            "Back 10s",
            SlotIcon { icon: CinemaIcon::SkipBack10, solid: false, active: false },
            &tk,
            prefers_reduced,
        );
        if back10_resp.clicked() {
            trigger_cinema_skip(controller, &mut state, -10.0);
        }
        lx += tk.slot_w;

        let fwd10_rect = Rect::from_min_size(Pos2::new(lx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        let fwd10_resp = draw_slot_button(
            ui,
            fwd10_rect,
            Id::unique("cinema_btn_fwd10"),
            "Forward 10s",
            SlotIcon { icon: CinemaIcon::SkipFwd10, solid: false, active: false },
            &tk,
            prefers_reduced,
        );
        if fwd10_resp.clicked() {
            trigger_cinema_skip(controller, &mut state, 10.0);
        }
        lx += tk.slot_w;

        let vol_rect = Rect::from_min_size(Pos2::new(lx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        let vol_icon = volume_icon(controller.muted, controller.volume);
        let vol_resp = draw_slot_button(
            ui,
            vol_rect,
            Id::unique("cinema_btn_volume"),
            crate::tr("Volume"),
            SlotIcon { icon: vol_icon, solid: false, active: state.volume_popup_open },
            &tk,
            prefers_reduced,
        );
        let vol_hover_id = Id::unique("cinema_vol_hover_since");
        if vol_resp.hovered() && state.active_panel.is_none() {
            let now = Instant::now();
            let since = ctx.data_mut(|d| *d.get_temp_mut_or(vol_hover_id, now));
            if now.duration_since(since) >= Duration::from_millis(90) {
                state.volume_popup_open = true;
            }
            state.volume_hover_leave_at = None;
        } else {
            ctx.data_mut(|d| d.remove::<Instant>(vol_hover_id));
        }
        if state.active_panel.is_some() {
            state.volume_popup_open = false;
        }
        if vol_resp.clicked() {
            let next_m = !controller.muted;
            controller.set_muted(next_m);
            trigger_volume_osd(&mut state, controller.volume, next_m);
        }

        if state.volume_popup_open {
            render_volume_popup(&ctx, vol_rect, &tk, controller, &mut state);
        }

        let mut rx = win_rect.right() - tk.px(28.0);

        rx -= tk.slot_w;
        let fs_rect = Rect::from_min_size(Pos2::new(rx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        let fs_icon = if controller.fullscreen {
            CinemaIcon::FullscreenExit
        } else {
            CinemaIcon::FullscreenEnter
        };
        let fs_lbl = if controller.fullscreen { "Exit fullscreen (F)" } else { "Fullscreen (F)" };
        let fs_resp = draw_slot_button(
            ui,
            fs_rect,
            Id::unique("cinema_btn_fs"),
            fs_lbl,
            SlotIcon { icon: fs_icon, solid: false, active: false },
            &tk,
            prefers_reduced,
        );
        if fs_resp.clicked() {
            controller.toggle_fullscreen();
        }

        rx -= tk.slot_w;
        let spd_rect = Rect::from_min_size(Pos2::new(rx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        speed_x = spd_rect.center().x;
        let spd_open = state.active_panel == Some(CinemaPanel::PlaybackSpeed);
        let spd_resp = draw_slot_button(
            ui,
            spd_rect,
            Id::unique("cinema_btn_speed"),
            "Playback speed",
            SlotIcon { icon: CinemaIcon::Speed, solid: false, active: spd_open },
            &tk,
            prefers_reduced,
        );
        if spd_open {
            hover_trigger_rect = Some(spd_rect);
        }
        if (spd_resp.clicked() || ui.rect_contains_pointer(spd_rect) && dwell_elapsed(CinemaPanel::PlaybackSpeed))
            && !spd_open
        {
            state.active_panel = Some(CinemaPanel::PlaybackSpeed);
            state.next_preview_clicked = false;
            state.panel_hover_leave_at = None;
            hover_trigger_rect = Some(spd_rect);
        }

        rx -= tk.slot_w;
        let as_rect = Rect::from_min_size(Pos2::new(rx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
        audio_subs_x = as_rect.center().x;
        let as_open = state.active_panel == Some(CinemaPanel::AudioSubtitles);
        let as_resp = draw_slot_button(
            ui,
            as_rect,
            Id::unique("cinema_btn_audio_subs"),
            "Audio and subtitles",
            SlotIcon { icon: CinemaIcon::AudioSubs, solid: false, active: as_open },
            &tk,
            prefers_reduced,
        );
        if as_open {
            hover_trigger_rect = Some(as_rect);
        }
        if (as_resp.clicked() || ui.rect_contains_pointer(as_rect) && dwell_elapsed(CinemaPanel::AudioSubtitles))
            && !as_open
        {
            state.active_panel = Some(CinemaPanel::AudioSubtitles);
            state.next_preview_clicked = false;
            state.panel_hover_leave_at = None;
            hover_trigger_rect = Some(as_rect);
        }

        {
            rx -= tk.right_group_gap;

            rx -= tk.slot_w;
            let eps_rect = Rect::from_min_size(Pos2::new(rx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
            let eps_open = state.active_panel == Some(CinemaPanel::Episodes);
            let eps_resp = draw_slot_button(
                ui,
                eps_rect,
                Id::unique("cinema_btn_episodes"),
                if has_series { "Episodes and queue" } else { crate::tr("Queue") },
                SlotIcon { icon: CinemaIcon::Episodes, solid: false, active: eps_open },
                &tk,
                prefers_reduced,
            );
            let count = controller.snapshot().queue.len().saturating_sub(controller.snapshot().queue_index + 1);
            if count > 0 {
                ui.painter().text(eps_rect.right_top(), Align2::RIGHT_TOP, count.to_string(),
                    FontId::proportional(tk.px(17.).max(11.)), tk.text_primary);
            }
            if eps_open {
                hover_trigger_rect = Some(eps_rect);
            }
            if (eps_resp.clicked() || ui.rect_contains_pointer(eps_rect) && dwell_elapsed(CinemaPanel::Episodes))
                && !eps_open
            {
                state.queue_tab = !has_series;
                state.active_panel = Some(CinemaPanel::Episodes);
                state.next_preview_clicked = false;
                state.panel_hover_leave_at = None;
                state.season_picker_open = false;
                state.scroll_current_ep_into_view = true;
                hover_trigger_rect = Some(eps_rect);
            }

            let has_queue_next =
                controller.snapshot().queue_index + 1 < controller.snapshot().queue.len();
            if next_ep_opt.is_some() || has_queue_next {
                rx -= tk.slot_w;
                let next_rect = Rect::from_min_size(Pos2::new(rx, row_y), Vec2::new(tk.slot_w, tk.control_row_h));
                let next_open = state.active_panel == Some(CinemaPanel::NextEpisode);
                let next_resp = draw_slot_button(
                    ui,
                    next_rect,
                    Id::unique("cinema_btn_next_ep"),
                    "Next episode",
                    SlotIcon { icon: CinemaIcon::NextEpisode, solid: false, active: next_open },
                    &tk,
                    prefers_reduced,
                );
                if next_open {
                    hover_trigger_rect = Some(next_rect);
                }
                if !ui.rect_contains_pointer(next_rect) {
                    state.suppress_next_hover = false;
                }
                if !state.suppress_next_hover && ui.rect_contains_pointer(next_rect) && dwell_elapsed(CinemaPanel::NextEpisode)
                    && !next_open
                {
                    state.active_panel = Some(CinemaPanel::NextEpisode);
                    state.next_preview_clicked = false;
                    state.panel_hover_leave_at = None;
                    hover_trigger_rect = Some(next_rect);
                }
                if next_resp.clicked() && next_open && state.next_preview_clicked {
                    begin_panel_close(&mut state);
                    state.suppress_next_hover = true;
                    state.dismissed_next_ep_for_item = Some(item_id_str.clone());
                    state.next_ep_countdown_started = None;
                    ctx.request_repaint();
                    if let Some(next) = &next_ep_opt {
                        controller.play_item(&next.id);
                    } else {
                        controller.next();
                    }
                } else if next_resp.clicked() {
                    state.active_panel = Some(CinemaPanel::NextEpisode);
                    state.next_preview_clicked = true;
                    hover_trigger_rect = Some(next_rect);
                    state.panel_hover_leave_at = None;
                }
            }
        }

        state.panel_hover = current_hover;

        let title_left = vol_rect.right() + tk.px(24.0);
        let title_right = rx - tk.px(24.0);
        let title_max_w = (title_right - title_left).max(0.0);
        if title_max_w > tk.px(60.0) {
            let cy = row_y + tk.control_row_h * 0.5;
            let mid_x = (title_left + title_right) * 0.5;
            if let Some(ref ser) = series_opt {
                let mut job = egui::text::LayoutJob::default();
                let ep_title = ser.current_episode_title.trim();
                let ep_label = if !ep_title.is_empty() && !ep_title.eq_ignore_ascii_case(ser.series_title.trim()) {
                    format!("E{}  ", ser.current_episode_number)
                } else {
                    format!("E{}", ser.current_episode_number)
                };
                job.append(
                    &ep_label,
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::proportional(tk.title_font),
                        color: tk.text_primary,
                        ..Default::default()
                    },
                );
                if !ep_title.is_empty() && !ep_title.eq_ignore_ascii_case(ser.series_title.trim()) {
                    job.append(
                        ep_title,
                        0.0,
                        egui::TextFormat {
                            font_id: FontId::proportional(tk.title_font),
                            color: tk.text_secondary,
                            ..Default::default()
                        },
                    );
                }
                job.wrap.max_width = title_max_w;
                job.wrap.max_rows = 1;
                let galley = ui.painter().layout_job(job);
                let gx = (mid_x - galley.size().x * 0.5).max(title_left);
                ui.painter().galley(
                    Pos2::new(gx, cy - galley.size().y * 0.5),
                    galley,
                    tk.text_primary,
                );
            } else if let Some(ref item) = controller.current_item {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &item.title,
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::proportional(tk.title_font),
                        color: tk.text_primary,
                        ..Default::default()
                    },
                );
                job.wrap.max_width = title_max_w;
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                let galley = ui.painter().layout_job(job);
                let gx = (mid_x - galley.size().x * 0.5).max(title_left);
                ui.painter().galley(
                    Pos2::new(gx, cy - galley.size().y * 0.5),
                    galley,
                    tk.text_primary,
                );
            }
        }
        ui.set_opacity(opacity);
    }

    controller.show_window_actions(ui, win_rect);
    let mut active_panel_rect: Option<Rect> = None;
    let closing_panel = if state.active_panel.is_none() && state.panel_anim_closing_at.is_some() {
        state.panel_anim_last_shown.filter(|_| !prefers_reduced).filter(|_| !panel_is_finished_closing(&state))
    } else {
        None
    };
    let shown_panel = state.active_panel.or(closing_panel);
    let countdown_visible = show_next_ep_auto && shown_panel.is_none() && cast_t == 0.
        && !state.is_dragging_seek && !controller.snapshot().seek_in_progress
        && !controller.ui_state().is_seeking && !esc_req && !next_ep_req;
    if !countdown_visible {
        state.next_ep_countdown_started = None;
    }
    if let Some(panel) = shown_panel {
        if state.active_panel.is_some() {
            state.panel_anim_closing_at = None;
        }
        let anim = panel_open_amount(&ctx, &mut state, panel, prefers_reduced);
        match panel {
            CinemaPanel::NextEpisode => {
                let queue_preview = || {
                    let snapshot = controller.snapshot();
                    let entry = snapshot.queue.get(snapshot.queue_index + 1)?;
                    Some(crate::series_provider::EpisodeInfo {
                        id: entry.path.to_string_lossy().to_string(),
                        number: (snapshot.queue_index + 2) as u32,
                        title: entry.title.clone(),
                        ..Default::default()
                    })
                };
                if let Some(nep) = next_ep_opt.clone().or_else(queue_preview) {
                    active_panel_rect = Some(render_next_episode_panel(
                        &ctx,
                        win_rect,
                        &tk,
                        &nep,
                        next_ep_opt.is_none(),
                        0.,
                        controller,
                        &mut state,
                        anim,
                    ));
                } else if state.active_panel.is_some() {
                    begin_panel_close(&mut state);
                }
            }
            CinemaPanel::Episodes => {
                let empty = crate::series_provider::SeriesData::default();
                active_panel_rect = Some(render_episodes_panel(
                    &ctx, win_rect, &tk, series_opt.as_deref().unwrap_or(&empty),
                    controller, &mut state, anim,
                ));
            }
            CinemaPanel::AudioSubtitles => {
                active_panel_rect = Some(render_audio_subtitles_panel(
                    &ctx,
                    win_rect,
                    &tk,
                    audio_subs_x,
                    controller,
                    &mut state,
                    anim,
                ));
            }
            CinemaPanel::PlaybackSpeed => {
                active_panel_rect = Some(render_speed_panel(
                    &ctx,
                    win_rect,
                    &tk,
                    speed_x,
                    controller,
                    &mut state,
                    anim,
                ));
            }
            CinemaPanel::Stats => {
                let stats_top_rect = utility_rects(win_rect, &tk)[1];
                active_panel_rect = Some(render_stats_panel(
                    &ctx,
                    win_rect,
                    &tk,
                    stats_top_rect,
                    controller,
                    &mut state,
                    anim,
                ));
            }
        }
    } else if countdown_visible {
        if let Some(ref nep) = next_ep_opt {
            let start = state.next_ep_countdown_started.get_or_insert(controller.current_time);
            *start = start.min(controller.current_time);
            let elapsed = controller.current_time - *start;
            let frac = (elapsed / 10.).clamp(0., 1.) as f32;
            let anim = panel_open_amount(&ctx, &mut state, CinemaPanel::NextEpisode, prefers_reduced);
            active_panel_rect = Some(render_next_episode_panel(
                &ctx,
                win_rect,
                &tk,
                nep,
                false,
                frac,
                controller,
                &mut state,
                anim,
            ));
            if elapsed >= 10. && controller.playing && !controller.buffering
                && state.dismissed_next_ep_for_item.as_deref() != Some(item_id_str.as_str())
            {
                state.dismissed_next_ep_for_item = Some(item_id_str);
                state.next_ep_countdown_started = None;
                begin_panel_close(&mut state);
                controller.play_item(&nep.id);
                ctx.request_repaint();
            }
        }
    }
    if panel_is_finished_closing(&state) || (prefers_reduced && state.active_panel.is_none()) {
        state.panel_anim_closing_at = None;
        state.panel_anim_last_shown = None;
        state.panel_anim_changed_at = None;
    }

    if state.active_panel.is_some() {
        let pointer_inside = ctx.input(|i| {
            i.pointer.hover_pos().is_some_and(|p| {
                active_panel_rect.is_some_and(|r| r.expand(tk.px(12.0)).contains(p))
                    || hover_trigger_rect.is_some_and(|mut trigger| {
                        if let Some(panel) = active_panel_rect {
                            trigger.min.y = trigger.min.y.min(panel.bottom());
                        }
                        trigger.expand(tk.px(6.0)).contains(p)
                    })
            })
        });
        if pointer_inside {
            state.panel_hover_leave_at = None;
        } else {
            let leave = *state.panel_hover_leave_at.get_or_insert_with(Instant::now);
            let remaining = Duration::from_millis(65).saturating_sub(leave.elapsed());
            if remaining.is_zero() {
                begin_panel_close(&mut state);
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|p| {
                    active_panel_rect.is_some_and(|r| !r.contains(p))
                        && p.y < win_rect.bottom() - tk.panel_bottom_anchor
                })
        });
        if clicked_outside {
            begin_panel_close(&mut state);
        }
    }

    if let Some(until) = state.report_toast_until {
        if Instant::now() < until {
            let toast_r = Rect::from_center_size(
                Pos2::new(win_rect.center().x, win_rect.top() + tk.px(120.0)),
                Vec2::new(tk.px(300.0), tk.px(44.0)),
            );
            ui.painter().rect_filled(toast_r, tk.pill_radius, tk.panel_bg);
            ui.painter().text(
                toast_r.center(),
                Align2::CENTER_CENTER,
                "Issue reported",
                FontId::proportional(tk.px(20.0)),
                tk.text_primary,
            );
        } else {
            state.report_toast_until = None;
        }
    }

    ctx.data_mut(|d| {
        d.insert_temp(Id::unique("cinema_skin_state"), state);
    });
}

fn render_seek_bar(
    ui: &mut Ui,
    win_rect: Rect,
    tk: &CinemaTokens,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
) {
    let left = win_rect.left() + tk.px(42.0);
    let time_w = tk.px(110.0);
    let right = win_rect.right() - tk.px(42.0) - time_w;
    let bar_y = win_rect.bottom() - tk.seekbar_bottom;
    let hit_rect = Rect::from_min_max(
        Pos2::new(left, bar_y - tk.px(16.0)),
        Pos2::new(right, bar_y + tk.px(16.0)),
    );
    let can_seek = controller.can_seek() && controller.duration > 0.;
    let resp = ui.interact(hit_rect, Id::unique("cinema_seek_bar"),
        if can_seek { Sense::click_and_drag() } else { Sense::hover() });
    let resp = if can_seek { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Seek timeline"));

    let hovering = can_seek && (resp.hovered() || resp.dragged() || ui.rect_contains_pointer(hit_rect));
    if hovering {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        state.last_mouse_move = Instant::now();
    }
    let bar_h = if hovering { tk.seekbar_hover_h } else { tk.seekbar_h };
    let track_rect = Rect::from_min_max(
        Pos2::new(left, bar_y - bar_h * 0.5),
        Pos2::new(right, bar_y + bar_h * 0.5),
    );
    ui.painter().rect_filled(track_rect, CornerRadius::ZERO, tk.track_bg);

    crate::cnx_player::paint_buffered_seek(ui, track_rect, controller.snapshot());
    let effective_time = state
        .seek_hold
        .filter(|(_, ts)| ts.elapsed() < Duration::from_millis(900))
        .map(|(t, _)| t)
        .unwrap_or(controller.current_time);

    let frac = if controller.duration > 0.0 {
        (effective_time / controller.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let fill_w = track_rect.width() * frac;
    if fill_w > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_size(track_rect.min, Vec2::new(fill_w, bar_h)),
            CornerRadius::ZERO,
            tk.accent,
        );
    }

    let handle_x = track_rect.left() + fill_w;
    crate::cnx_player::paint_cached_back_tint(
        ui,
        track_rect,
        handle_x,
        controller.snapshot(),
        tk.accent,
        1.0,
    );
    let dot_r = if hovering || state.is_dragging_seek {
        tk.seekbar_handle_r
    } else {
        (tk.seekbar_handle_r * 0.72).max(4.0)
    };
    ui.painter().circle_filled(
        Pos2::new(handle_x, bar_y),
        dot_r,
        tk.accent,
    );

    let rem = (controller.duration - effective_time).max(0.0);
    ui.painter().text(
        Pos2::new(win_rect.right() - tk.px(42.0), bar_y),
        Align2::RIGHT_CENTER,
        fmt_time(rem),
        FontId::proportional(tk.px(22.0)),
        tk.text_primary,
    );

    if let Some(pos) = resp.hover_pos() {
        let h_frac = ((pos.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
        let requested = controller.duration * h_frac;
        let h_time = controller.snapshot().seek_target(requested);
        if h_time != requested {
            ui.painter().text(Pos2::new(track_rect.center().x, bar_y - tk.px(66.)),
                Align2::CENTER_CENTER, "Seeking is limited to buffered video", FontId::proportional(tk.px(20.)), tk.text_primary);
        }
        state.seek_preview_time = Some(h_time);
        controller.ui_state_mut().scrub_hover_time = Some(h_time);

        let px = pos.x.clamp(track_rect.left() + tk.px(80.0), track_rect.right() - tk.px(80.0));
        if let Some(tex) = controller.ui_state().scrub_preview_texture {
            let thumb_r = Rect::from_center_size(
                Pos2::new(px, bar_y - tk.px(96.0)),
                Vec2::new(tk.px(220.0), tk.px(124.0)),
            );
            ui.painter().rect_filled(thumb_r.expand(2.0), CornerRadius::ZERO, Color32::WHITE);
            ui.painter().image(
                tex,
                thumb_r,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            ui.painter().text(
                Pos2::new(px, thumb_r.bottom() + tk.px(18.0)),
                Align2::CENTER_CENTER,
                fmt_time(h_time),
                FontId::proportional(tk.px(20.0)),
                tk.text_primary,
            );
        } else {
            ui.painter().text(
                Pos2::new(px, bar_y - tk.px(28.0)),
                Align2::CENTER_CENTER,
                fmt_time(h_time),
                FontId::proportional(tk.px(22.0)),
                tk.text_primary,
            );
        }
    } else {
        state.seek_preview_time = None;
    }

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let s_frac = ((pos.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
            if resp.dragged() {
                state.is_dragging_seek = true;
            }
            if controller.duration > 0.0 {
                let target = controller.snapshot().seek_target(controller.duration * s_frac);
                state.seek_hold = Some((target, Instant::now()));
                if resp.clicked() {
                    controller.seek(target);
                }
            }
        }
    }
    if state.is_dragging_seek && !resp.dragged() {
        state.is_dragging_seek = false;
        if let Some((target, _)) = state.seek_hold {
            controller.seek(target);
        }
    }
}

fn render_volume_popup(
    ctx: &egui::Context,
    anchor_rect: Rect,
    tk: &CinemaTokens,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
) {
    let popup_rect = Rect::from_min_size(
        Pos2::new(
            anchor_rect.center().x - tk.volume_popup_w * 0.5,
            anchor_rect.top() - tk.volume_popup_h - tk.px(10.0),
        ),
        Vec2::new(tk.volume_popup_w, tk.volume_popup_h),
    );

    egui::Area::new(Id::unique("cinema_volume_popup"))
        .order(Order::Foreground)
        .fixed_pos(popup_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(popup_rect);
            ui.painter().rect_filled(popup_rect, tk.panel_radius, tk.panel_bg);

            let track_h = popup_rect.height() - tk.px(36.0);
            let track_rect = Rect::from_center_size(
                popup_rect.center(),
                Vec2::new(tk.volume_track_w, track_h),
            );
            ui.painter().rect_filled(track_rect, CornerRadius::same(4), tk.track_bg);

            let vol_frac = if controller.muted {
                0.0
            } else {
                (controller.volume / valor_player::MAX_VOLUME).clamp(0.0, 1.0) as f32
            };
            let fill_h = track_rect.height() * vol_frac;
            let fill_rect = Rect::from_min_max(
                Pos2::new(track_rect.left(), track_rect.bottom() - fill_h),
                track_rect.max,
            );
            ui.painter().rect_filled(fill_rect, CornerRadius::same(4), tk.accent);

            let handle_y = track_rect.bottom() - fill_h;
            ui.painter().circle_filled(
                Pos2::new(track_rect.center().x, handle_y),
                tk.volume_handle_d * 0.5,
                tk.text_primary,
            );

            let interact = ui.interact(popup_rect, Id::unique("cinema_vol_slider"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
            if interact.dragged() || interact.clicked() {
                if let Some(pos) = interact.interact_pointer_pos() {
                    let v = ((track_rect.bottom() - pos.y) / track_rect.height().max(1.0)).clamp(0.0, 1.0) as f64 * valor_player::MAX_VOLUME;
                    controller.set_muted(false);
                    controller.set_volume(v);
                    trigger_volume_osd(state, v, false);
                }
            }
            if interact.hovered() {
                let scroll_y = ctx.input(|i| i.smooth_scroll_delta.y);
                if scroll_y.abs() > 0.1 {
                    let next_v = (controller.volume + scroll_y as f64).clamp(0.0, valor_player::MAX_VOLUME);
                    controller.set_muted(false);
                    controller.set_volume(next_v);
                    trigger_volume_osd(state, next_v, false);
                }
            }

            let pointer_inside = ctx.input(|i| {
                i.pointer.hover_pos().is_some_and(|p| {
                    popup_rect.expand(tk.px(12.0)).contains(p) || anchor_rect.contains(p)
                })
            });
            if pointer_inside {
                state.volume_hover_leave_at = None;
            } else {
                let leave = *state.volume_hover_leave_at.get_or_insert_with(Instant::now);
                if leave.elapsed() > Duration::from_millis(65) {
                    state.volume_popup_open = false;
                    state.volume_hover_leave_at = None;
                }
            }
        });
}

fn render_subtitles(
    painter: &egui::Painter,
    win_rect: Rect,
    tk: &CinemaTokens,
    cues: &str,
    controller: &PlayerController<'_>,
) {
    let scale_mul = controller.ui_state().sub_scale as f32;
    let font_size = (tk.sub_font_size * scale_mul.clamp(0.5, 2.0)).max(14.0);
    let mut job = egui::text::LayoutJob::default();
    let base_color = Color32::WHITE;

    let mut rest = cues;
    while let Some(open) = rest.find('[') {
        let before = &rest[..open];
        if !before.is_empty() {
            job.append(
                before,
                0.0,
                egui::TextFormat {
                    font_id: FontId::proportional(font_size),
                    color: base_color,
                    ..Default::default()
                },
            );
        }
        if let Some(close) = rest[open..].find(']') {
            let bracketed = &rest[open..=open + close];
            job.append(
                bracketed,
                0.0,
                egui::TextFormat {
                    font_id: FontId::proportional(font_size),
                    color: base_color,
                    italics: true,
                    ..Default::default()
                },
            );
            rest = &rest[open + close + 1..];
        } else {
            job.append(
                &rest[open..],
                0.0,
                egui::TextFormat {
                    font_id: FontId::proportional(font_size),
                    color: base_color,
                    ..Default::default()
                },
            );
            rest = "";
        }
    }
    if !rest.is_empty() {
        job.append(
            rest,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(font_size),
                color: base_color,
                ..Default::default()
            },
        );
    }
    job.halign = egui::Align::Center;
    job.wrap.max_width = win_rect.width() * 0.78;

    let galley = painter.layout_job(job);
    let pos = Pos2::new(
        win_rect.center().x,
        win_rect.bottom() - tk.sub_bottom_offset - galley.size().y,
    );
    painter.galley(
        pos + Vec2::new(0.0, tk.px(2.0)),
        galley.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, 180),
    );
    painter.galley(pos, galley, base_color);
}

fn volume_icon(muted: bool, volume: f64) -> CinemaIcon {
    if muted {
        CinemaIcon::VolumeMuted
    } else if volume <= 0.1 {
        CinemaIcon::VolumeZero
    } else if volume < 50.0 {
        CinemaIcon::VolumeLow
    } else {
        CinemaIcon::VolumeHigh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_ui::PlayerUiState;
    use crate::series_provider::{build_series_data, SeriesSource};
    use crate::shell_state::ServerMediaItem;
    use crate::shell_tokens::ShellTokens;
    use crate::skins::SkinHost;
    use chrono::Utc;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use valor_core::models::{MediaItem, PlaybackPosition};
    use valor_player::{PlayerCommand, PlayerSnapshot, PlayerTrack};

    fn sample_snapshot(path: &str) -> PlayerSnapshot {
        PlayerSnapshot {
            token: 42,
            state: PlaybackState::Playing,
            path: Some(PathBuf::from(path)),
            title: Some("Sample Title".to_string()),
            position_secs: 120.0,
            duration_secs: 600.0,
            volume: 75.0,
            muted: false,
            speed: 1.25,
            tracks: vec![
                PlayerTrack {
                    id: 1,
                    kind: "audio".into(),
                    title: Some("English".into()),
                    language: Some("en".into()),
                    selected: true,
                    ..Default::default()
                },
                PlayerTrack {
                    id: 2,
                    kind: "sub".into(),
                    title: Some("English SDH".into()),
                    language: Some("en".into()),
                    selected: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn cinema_only_draws_measured_progress_during_a_long_cache_pause() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut snap = sample_snapshot("https://example.invalid/movie.mp4");
        let mut player = PlayerUiState::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
        let now = Instant::now();
        let long = now - Duration::from_secs(2);
        for (state, since, percent, label) in [
            (PlaybackState::Buffering, now, Some(37), false),
            (PlaybackState::Buffering, long, None, false),
            (PlaybackState::Buffering, long, Some(37), true),
            (PlaybackState::Playing, long, Some(37), false),
        ] {
            snap.state = state;
            snap.cache_pause = Some((since, percent));
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(screen), ..Default::default()
            }, |ui| {
                let mut send = |_| {};
                let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                render_cinema(ui, &mut ctrl);
            });
            out.textures_delta.clear();
            let ring = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Mesh(m)
                if m.calc_bounds().center().distance(screen.center()) < 2. && m.calc_bounds().width() > 80.));
            assert_eq!(ring, state == PlaybackState::Buffering);
            let visible = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "37%" && (t.pos + t.galley.size() * 0.5).distance(screen.center()) < 2.));
            assert_eq!(visible, label);
        }
    }

    #[test]
    fn cinema_suppresses_buffering_spinner_for_cached_skip() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
        for (ram, disk, expect_ring) in [
            (vec![], vec![], true),
            (vec![(80., 120.)], vec![], false),
            (vec![], vec![(80., 120.)], false),
        ] {
            let mut snap = sample_snapshot("https://example.invalid/movie.mp4");
            snap.state = PlaybackState::Buffering;
            snap.seek_in_progress = true;
            snap.ram_ranges = ram;
            snap.disk_ranges = disk;
            let mut player = PlayerUiState::default();
            player.skip_transition = Some(crate::player_ui::SkipTransitionState::new(100.));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let mut send = |_| {};
                    let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                    render_cinema(ui, &mut ctrl);
                },
            );
            out.textures_delta.clear();
            let ring = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Mesh(m)
                if m.calc_bounds().center().distance(screen.center()) < 2. && m.calc_bounds().width() > 80.));
            assert_eq!(ring, expect_ring);
        }
    }

    #[test]
    fn batched_arrow_presses_request_the_full_exact_skip() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let snap = sample_snapshot("movie.mp4");
        let mut player = PlayerUiState::default();
        let mut targets = Vec::new();
        let events = vec![egui::Event::Key {
            key: Key::ArrowRight, pressed: true, repeat: true,
            physical_key: None, modifiers: Default::default(),
        }; 3];
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.))),
            events, ..Default::default()
        }, |ui| {
            let mut send = |cmd| {
                if let PlayerCommand::Skip { seconds, exact, .. } = cmd {
                    targets.push((seconds, exact));
                }
            };
            let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
            render_cinema(ui, &mut ctrl);
        });
        out.textures_delta.clear();
        assert_eq!(targets, [(150., true)]);
    }

    #[test]
    fn repeated_zoom_clicks_and_fullscreen_mini_player() {
        use crate::player_ui::CinemaZoom;
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let snap = sample_snapshot("movie.mp4");
        let mut player = PlayerUiState {
            is_fullscreen: true,
            ..Default::default()
        };
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 900.));
        let [mini, _, zoom, _] = utility_rects(screen, &panel_tokens(screen, &tokens));
        let mut time = 0.;
        for (target, expected) in [
            (zoom, CinemaZoom::Fit), (zoom, CinemaZoom::Fill),
            (zoom, CinemaZoom::Off), (mini, CinemaZoom::Off),
        ] {
            for pressed in [None, Some(true), Some(false)] {
                let pos = target.center();
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    });
                }
                time += 0.025;
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(screen), time: Some(time), events, ..Default::default()
                }, |ui| {
                    let mut send = |_| {};
                    let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                    render_cinema(ui, &mut ctrl);
                    assert!(ctrl.action_mut().toggle_fullscreen.is_none());
                });
                output.textures_delta.clear();
            }
            assert_eq!(player.cinema_zoom, expected);
        }
        assert!(player.mini_player);
    }

    #[test]
    fn cast_hover_crosses_gap_and_closes_without_disconnecting() {
        use crate::cast_ui::{begin_player_cast, render_player_cast};
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let tokens = ShellTokens::from_skin_id("netflix");
        let snap = sample_snapshot("movie.mp4");
        let mut player = PlayerUiState::default();
        let mut shell = crate::shell_state::ShellState::new();
        shell.settings.skin_id = "netflix".into();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 900.));
        let [mini, stats, zoom, cast] = utility_rects(screen, &panel_tokens(screen, &tokens));
        assert_eq!(mini.center().y, cast.center().y);
        assert_eq!(stats.center().x - mini.center().x, cast.center().x - zoom.center().x);
        let mut requests = 0;
        for (time, pos, open) in [
            (0., cast.center(), false),
            (0.02, cast.center(), false),
            (0.13, cast.center(), true),
            (0.20, cast.center(), true),
            (0.40, cast.center_bottom() + Vec2::new(0., 6.), true),
            (0.55, Pos2::new(1100., 210.), true),
            (0.60, screen.center(), true),
            (0.70, screen.center(), false),
            (0.90, screen.center(), false),
            (1.10, cast.center(), false),
            (1.15, cast.center(), false),
            (1.26, cast.center(), true),
            (1.28, screen.center(), true),
            (1.36, screen.center(), false),
        ] {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(screen), time: Some(time),
                events: vec![egui::Event::PointerMoved(pos)], ..Default::default()
            }, |ui| {
                begin_player_cast(&ctx, &mut shell);
                let mut send = |_| {};
                let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                render_cinema(ui, &mut ctrl);
                if ctrl.action_mut().open_cast_picker {
                    requests += 1;
                    shell.cast_modal_open = !shell.cast_modal_open;
                }
                render_player_cast(ui, screen, &mut shell, &tokens);
            });
            output.textures_delta.clear();
            assert_eq!(shell.cast_modal_open, open, "time {time}");
        }
        assert_eq!(requests, 2);
        assert!(shell.cast_actions.is_empty());
    }

    #[test]
    fn credits_advance_once_unless_dismissed_or_disabled() {
        use crate::series_provider::{EpisodeInfo, SeriesData};
        for (auto, dismiss) in [(true, false), (true, true), (false, false)] {
            let ctx = egui::Context::default();
            let tokens = ShellTokens::from_skin_id("netflix");
            let mut snap = sample_snapshot("S01E04.mkv");
            let mut player = PlayerUiState {
                auto_next: auto,
                series_data: Some(std::sync::Arc::new(SeriesData {
                    credits_start: Some(500.),
                    next_episode: Some(EpisodeInfo {
                        id: "S01E05.mkv".into(), number: 5, is_available: true, ..Default::default()
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            };
            let mut requests = Vec::new();
            for (frame, position) in [500., 503., 510., 510., 511.].into_iter().enumerate() {
                snap.position_secs = position;
                snap.state = if frame == 2 { PlaybackState::Paused } else { PlaybackState::Playing };
                let mut input = egui::RawInput::default();
                if dismiss && frame == 1 {
                    input.events.push(egui::Event::Key {
                        key: Key::Escape, physical_key: None, pressed: true, repeat: false,
                        modifiers: Default::default(),
                    });
                }
                let mut output = ctx.run_ui(input, |ui| {
                    let mut send = |_| {};
                    let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                    render_cinema(ui, &mut ctrl);
                    if let Some(id) = ctrl.action_mut().play_item_id.take() {
                        requests.push((frame, id));
                    }
                });
                output.textures_delta.clear();
            }
            if auto && !dismiss {
                assert_eq!(requests, [(3, "S01E05.mkv".to_owned())]);
            } else {
                assert!(requests.is_empty());
            }
        }
    }

    #[test]
    fn stats_panel_scrolls_under_pointer() {
        let tokens = ShellTokens::from_skin_id("netflix");
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.,720.));
        let tk = panel_tokens(screen, &tokens);
        let anchor = utility_rects(screen, &tk)[1];
        let ctx = egui::Context::default();
        let snap = sample_snapshot("https://example.org/video.mkv");
        let mut player = PlayerUiState::default();
        let mut state = CinemaState::default();
        let mut pos = anchor.center();
        let mut rows = Vec::new();
        for frame in 0..8 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame == 4 {
                events.push(egui::Event::MouseWheel {
                    phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown,
                    unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.,-48.), modifiers: Default::default()
                });
            }
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(screen), events, ..Default::default()
            }, |_| {
                let mut send = |_| {};
                let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                pos = render_stats_panel(&ctx,screen,&tk,anchor,&mut ctrl,&mut state,1.).center();
            });
            out.textures_delta.clear();
            if frame == 3 || frame == 7 {
                rows.push(out.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Frame rate" => Some(t.pos.y),
                    _ => None,
                }).unwrap());
            }
        }
        assert!(rows[1] < rows[0], "stats row positions {rows:?}");
    }

    #[test]
    fn stats_download_button_dispatches_start_and_cancel() {
        let tokens = ShellTokens::from_skin_id("netflix");
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
        let tk = panel_tokens(screen, &tokens);
        let anchor = utility_rects(screen, &tk)[1];
        for (busy, resumable) in [(false, false), (true, false), (true, true)] {
            let ctx = egui::Context::default();
            let snap = sample_snapshot("https://example.org/video.mkv");
            let mut player = PlayerUiState {
                downloading: busy,
                download_is_resumable: resumable,
                ..Default::default()
            };
            let mut state = CinemaState::default();
            let mut pos = anchor.center();
            let mut clicked = false;
            for frame in 0..5 {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if frame >= 3 {
                    events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: frame == 3,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(screen), events, ..Default::default()
                }, |_| {
                    let mut send = |_| {};
                    let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                    let rect = render_stats_panel(&ctx,screen,&tk,anchor,&mut ctrl,&mut state,1.);
                    pos = rect.right_top() + Vec2::new(-tk.px(84.),tk.px(36.));
                    clicked |= ctrl.action_mut().download_clicked;
                });
                output.textures_delta.clear();
                if frame == 2 && !busy {
                    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Mesh(mesh) if mesh.calc_bounds().contains(pos))),
                        "Download icon was not drawn beside Close");
                }
            }
            assert!(clicked, "Download button did not respond, busy={busy}");
        }
    }

    #[test]
    fn cinema_controls_show_hand_on_hover() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let snap = sample_snapshot("C:/Media/movie.mp4");
        let mut player = PlayerUiState::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920., 1080.));
        let tk = CinemaTokens::for_viewport(screen, tokens.accent);
        for pos in [
            Pos2::new(tk.top_back_left, tk.top_back_top)
                + Vec2::splat(tk.top_back_glyph / 2.),
            Pos2::new(960., screen.bottom() - tk.seekbar_bottom),
            Pos2::new(28. + tk.slot_w / 2., screen.bottom() - tk.control_row_bottom - tk.control_row_h / 2.),
        ] {
            for frame in 0..2 {
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(screen), events: vec![egui::Event::PointerMoved(pos)], ..Default::default()
                }, |ui| {
                    let mut send = |_| {};
                    let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                    render_cinema(ui, &mut ctrl);
                });
                output.textures_delta.clear();
                if frame == 1 { assert_eq!(output.platform_output.cursor_icon, CursorIcon::PointingHand, "{pos:?}"); }
            }
        }
    }

    #[test]
    fn movie_queue_shows_now_playing_and_upcoming_without_series() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut snap = sample_snapshot("movie.mkv");
        snap.queue = ["movie.mkv", "next.mkv"].into_iter().map(|title| valor_player::PlayerQueueEntry {
            title: title.into(), path: title.into(), duration_secs: None,
        }).collect();
        let mut player = PlayerUiState::default();
        let mut state = CinemaState::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
        let tk = CinemaTokens::for_viewport(screen, tokens.accent);
        for frame in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |_| {
                let mut send = |_| {};
                let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                render_episodes_panel(&ctx, screen, &tk, &Default::default(), &mut ctrl, &mut state, 1.);
            });
            output.textures_delta.clear();
            if frame == 2 {
                let labels: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()), _ => None,
                }).collect();
                for label in ["Queue (2)", "NOW PLAYING", "UP NEXT", "+ Add media", "next.mkv"] {
                    assert!(labels.contains(&label), "{labels:?}");
                }
                assert!(!labels.contains(&"Episodes"));
            }
        }
    }

    #[test]
    fn series_tabs_omit_redundant_queue_controls() {
        use crate::series_provider::{EpisodeInfo, SeasonInfo, SeriesData};
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut snap = sample_snapshot("1");
        snap.queue = ["1", "2"].into_iter().map(|title| valor_player::PlayerQueueEntry {
            title: title.into(), path: title.into(), duration_secs: None,
        }).collect();
        let series = SeriesData {
            current_season: 1,
            seasons: vec![SeasonInfo {
                season_number: 1, title: "Season 1".into(),
                episodes: (1..=2).map(|n| EpisodeInfo {
                    id: n.to_string(), number: n, title: format!("Episode {n}"),
                    is_current: n == 1, is_available: true, ..Default::default()
                }).collect(),
            }], ..Default::default()
        };
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920., 1080.));
        let tk = CinemaTokens::for_viewport(screen, tokens.accent);
        let mut player = PlayerUiState::default();
        let mut state = CinemaState::default();
        for frame in 0..4 {
            state.queue_tab = frame >= 2;
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |_| {
                let mut send = |_| {};
                let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                render_episodes_panel(&ctx, screen, &tk, &series, &mut ctrl, &mut state, 1.);
            });
            output.textures_delta.clear();
            if frame % 2 == 0 { continue; }
            let labels: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()), _ => None,
            }).collect();
            assert!(labels.contains(&"Episodes") && labels.contains(&"Queue (2)"));
            assert_eq!(labels.contains(&"+ Add media"), state.queue_tab);
            assert!(!labels.iter().any(|s| matches!(*s, "✓" | "×" | "+" | "Queue all")));
        }
    }

    #[test]
    fn collapsed_episodes_hide_details_and_preview_shows_next_synopsis() {
        use crate::series_provider::{EpisodeInfo, SeasonInfo, SeriesData};
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let snap = sample_snapshot("C:/TV/Show/S01E01.mkv");
        let mut player = PlayerUiState::default();
        let mut state = CinemaState::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920., 1080.));
        let tk = CinemaTokens::for_viewport(screen, tokens.accent);
        let series = SeriesData {
            current_season: 1,
            seasons: vec![SeasonInfo {
                season_number: 1, title: "Season 1".into(),
                episodes: (1..=3).map(|n| EpisodeInfo {
                    id: n.to_string(), number: n, title: format!("Title {n}"),
                    description: format!("Synopsis {n}"), is_current: n == 1, is_available: n < 3,
                    ..Default::default()
                }).collect(),
            }], ..Default::default()
        };
        for mode in 1..=3 {
            state.selected_episode = (mode == 2).then(|| "2".to_owned());
            for frame in 0..2 {
                let mut requested = Vec::new();
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(screen), ..Default::default()
                }, |_| {
                    let mut send = |_| {};
                    let mut art = |ep: &EpisodeInfo| { requested.push(ep.number); None };
                    let mut ctrl = PlayerController::new(&snap, &tokens, None, &mut player, None, &mut send);
                    ctrl.artwork = Some(&mut art);
                    if mode == 3 {
                        render_next_episode_panel(&ctx, screen, &tk, &series.seasons[0].episodes[1],
                            false, 0., &mut ctrl, &mut state, 1.);
                    } else {
                        render_episodes_panel(&ctx, screen, &tk, &series, &mut ctrl, &mut state, 1.);
                    }
                });
                output.textures_delta.clear();
                if frame == 1 {
                    let active = mode.min(2);
                    assert!(!requested.is_empty() && requested.iter().all(|n| *n == active));
                    let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text().starts_with("Synopsis") => Some(text.galley.text()),
                        _ => None,
                    }).collect();
                    assert_eq!(labels, [format!("Synopsis {active}")]);
                }
            }
        }
    }

    #[test]
    fn switching_skins_mid_playback_does_not_interrupt_engine() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("amber-dark");
        let snap = sample_snapshot("C:/Media/movie.mp4");
        let mut ui_state = PlayerUiState::default();
        let mut cmds: Vec<PlayerCommand> = Vec::new();

        for skin_id in ["default", "cinema", "default"] {
            ui_state.player_skin = skin_id.to_string();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let mut sender = |c| cmds.push(c);
                let mut ctrl = PlayerController::new(
                    &snap,
                    &tokens,
                    None,
                    &mut ui_state,
                    None,
                    &mut sender,
                );
                SkinHost::render(ui, skin_id, &mut ctrl);
            });
            out.textures_delta.clear();
        }

        let non_layout_cmds: Vec<_> = cmds
            .iter()
            .filter(|c| !matches!(c, PlayerCommand::SetSubMarginY { .. }))
            .collect();
        assert!(
            non_layout_cmds.is_empty(),
            "Switching skins mid-playback must not emit engine commands, got: {non_layout_cmds:?}"
        );
        assert_eq!(snap.volume, 75.0);
        assert_eq!(snap.speed, 1.25);
    }

    #[test]
    fn movie_has_no_series_data_and_hides_episodes_and_next() {
        let movie = MediaItem {
            peer_metadata: None,
            id: "m1".into(),
            fingerprint: "fp_m1".into(),
            file_path: "C:/Movies/Inception.mkv".into(),
            title: "Inception".into(),
            duration: 8880.0,
            size_bytes: 4_000_000_000,
            width: Some(1920),
            height: Some(1080),
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let series = build_series_data(
            Some(std::path::Path::new("C:/Movies/Inception.mkv")),
            &[movie],
            &[],
            &HashMap::new(),
            &[],
            &HashMap::new(),
        );
        assert!(series.is_none());
    }

    #[test]
    fn series_provider_works_for_local_peer_jellyfin_and_plex() {
        let mut positions = HashMap::new();
        positions.insert(
            "fp_ep1".to_string(),
            PlaybackPosition {
                fingerprint: "fp_ep1".into(),
                position_secs: 300.0,
                duration_secs: 1200.0,
                completed: false,
                updated_at: Utc::now(),
            },
        );

        let local = vec![
            MediaItem {
                peer_metadata: None,
                id: "1".into(),
                fingerprint: "fp_ep1".into(),
                file_path: "C:/TV/Show/S01E01.mkv".into(),
                title: "Pilot".into(),
                duration: 1200.0,
                size_bytes: 500_000_000,
                width: None,
                height: None,
                is_hdr: false,
                video_codec: None,
                audio_codec: None,
                series_id: Some("Show".into()),
                season_number: Some(1),
                episode_number: Some(1),
                is_missing: false,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
            MediaItem {
                peer_metadata: None,
                id: "2".into(),
                fingerprint: "fp_ep2".into(),
                file_path: "C:/TV/Show/S01E02.mkv".into(),
                title: "Second".into(),
                duration: 1200.0,
                size_bytes: 500_000_000,
                width: None,
                height: None,
                is_hdr: false,
                video_codec: None,
                audio_codec: None,
                series_id: Some("Show".into()),
                season_number: Some(1),
                episode_number: Some(2),
                is_missing: false,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
        ];
        let mut info = crate::shell_state::TmdbSeriesInfo::default();
        info.episode_details.insert((1, 2), crate::shell_state::TmdbEpisodeDetail {
            title: "The second episode".into(), overview: "The story continues.".into(),
            ..Default::default()
        });
        let local_res = build_series_data(
            Some(std::path::Path::new("C:/TV/Show/S01E01.mkv")),
            &local,
            &[],
            &positions,
            &[],
            &HashMap::from([("show".to_owned(), info)]),
        )
        .expect("local series");
        assert_eq!(local_res.source, SeriesSource::Local);
        assert_eq!(local_res.seasons.len(), 1);
        assert_eq!(local_res.seasons[0].episodes[0].resume_position, 300.0);
        assert!((local_res.seasons[0].episodes[0].watched_fraction - 0.25).abs() < 0.01);
        let next = local_res.next_episode.as_ref().unwrap();
        assert_eq!(next.number, 2);
        assert_eq!(next.description, "The story continues.");
        assert_eq!(next.title, "The second episode");
        assert_eq!(local_res.effective_credits_start(1200.0), Some(1176.0));

        for (kind, expected_src) in [
            ("valor", SeriesSource::ValorPeer),
            ("jellyfin", SeriesSource::Jellyfin),
            ("plex", SeriesSource::Plex),
        ] {
            let remote = vec![
                ServerMediaItem {
                    id: "r1".into(),
                    server_id: "srv1".into(),
                    server_name: "Srv".into(),
                    server_kind: kind.into(),
                    lib_id: "tv".into(),
                    lib_name: "TV".into(),
                    fingerprint: "fp_ep1".into(),
                    title: "Ep One".into(),
                    kind: "episode".into(),
                    source_unavailable: false,
                    stream_url: format!("http://host/{kind}/1"),
                    thumb_url: None,
                    year: None,
                    duration_secs: 1000.0,
                    size_bytes: 100,
                    width: None,
                    height: None,
                    video_codec: None,
                    audio_codec: None,
                    series_name: Some("Remote Show".into()),
                    season_number: Some(1),
                    episode_number: Some(1),
                    resolutions: vec![],
            file_name: None,
            folder: None,
            tmdb_id: None,
            imdb_id: None,
            media_kind: None,
            is_hdr: None,
            audio_languages: Vec::new(),
            subtitle_languages: Vec::new(),
            bitrate_kbps: None,
            container: None,
            episode_title: None,
            season_episode_count: None,
            series_episode_total: None,
            genres: Vec::new(),
            tmdb_rating: None,
            quality_ladder: Vec::new(),
            detail_path: None,
                },
                ServerMediaItem {
                    id: "r2".into(),
                    server_id: "srv1".into(),
                    server_name: "Srv".into(),
                    server_kind: kind.into(),
                    lib_id: "tv".into(),
                    lib_name: "TV".into(),
                    fingerprint: "fp_ep2".into(),
                    title: "Ep Two".into(),
                    kind: "episode".into(),
                    source_unavailable: false,
                    stream_url: format!("http://host/{kind}/2"),
                    thumb_url: None,
                    year: None,
                    file_name: None,
            folder: None,
            tmdb_id: None,
            imdb_id: None,
            media_kind: None,
            is_hdr: None,
            audio_languages: Vec::new(),
            subtitle_languages: Vec::new(),
            bitrate_kbps: None,
            container: None,
            episode_title: None,
            season_episode_count: None,
            series_episode_total: None,
            genres: Vec::new(),
            tmdb_rating: None,
            quality_ladder: Vec::new(),
            detail_path: None,
                    duration_secs: 1000.0,
                    size_bytes: 100,
                    width: None,
                    height: None,
                    video_codec: None,
                    audio_codec: None,
                    series_name: Some("Remote Show".into()),
                    season_number: Some(2),
                    episode_number: Some(1),
                    resolutions: vec![],
                },
            ];
            let res = build_series_data(
                Some(std::path::Path::new(&format!("http://host/{kind}/1"))),
                &[],
                &remote,
                &positions,
                &[],
                &HashMap::new(),
            )
            .expect("remote series");
            assert_eq!(res.source, expected_src);
            assert_eq!(res.seasons.len(), 2);
            assert_eq!(res.next_episode.as_ref().unwrap().title, "Ep Two");
        }
    }

    #[test]
    fn cinema_panel_sizes_match_spec_at_1080p_720p_and_ultrawide() {
        let tk_1080 = CinemaTokens::for_viewport(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1080.0)),
            Color32::from_rgb(0xff, 0x7a, 0x00),
        );
        assert!((tk_1080.scale - 1.0).abs() < 1e-4);
        assert_eq!(tk_1080.next_ep_w, 875.0);
        assert_eq!(tk_1080.next_ep_h, 343.0);
        assert_eq!(tk_1080.episodes_w, 950.0);
        assert_eq!(tk_1080.episodes_h, 810.0);
        assert_eq!(tk_1080.tracks_w, 843.0);
        assert_eq!(tk_1080.tracks_h, 862.0);
        assert_eq!(tk_1080.speed_w, 1050.0);
        assert_eq!(tk_1080.speed_h, 275.0);
        assert_eq!(tk_1080.volume_popup_w, 42.0);
        assert_eq!(tk_1080.volume_popup_h, 216.0);

        let tk_720 = CinemaTokens::for_viewport(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0)),
            Color32::from_rgb(0xff, 0x7a, 0x00),
        );
        assert!((tk_720.scale - (2.0 / 3.0)).abs() < 1e-4);
        assert!((tk_720.episodes_w - 950.0 * (2.0 / 3.0)).abs() < 0.01);

        let tk_uw = CinemaTokens::for_viewport(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(2560.0, 1080.0)),
            Color32::from_rgb(0xff, 0x7a, 0x00),
        );
        assert!((tk_uw.scale - 1.0).abs() < 1e-4);
    }
}

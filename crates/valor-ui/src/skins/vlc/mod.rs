pub mod icons;
pub mod tokens;

use self::icons::{draw_vlc_cone, draw_vlc_icon, VlcIcon};
use self::tokens::VlcTokens;
use crate::player_controller::PlayerController;
use crate::skins::PlayerSkin;
use crate::player_ui::PlayerPanel;
use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Key, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::time::{Duration, Instant};

/// Per-skin transient state, stored in egui's temp data (same pattern as
/// the Cinema skin) so it survives frames without touching the shared
/// `PlayerUiState`.
#[derive(Clone, Default)]
struct VlcState {
    seek_hold: Option<(f64, Instant)>,
    is_dragging_seek: bool,
    seek_preview: Option<f64>,
    last_mouse_move: Option<Instant>,
    playlist_open: bool,
    show_remaining: bool,
    osd: Option<(String, Instant)>,
}

impl VlcState {
    fn osd_push(&mut self, text: impl Into<String>) {
        self.osd = Some((text.into(), Instant::now()));
    }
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
            d.insert_temp(Id::new("vlc_skin_state"), VlcState::default());
        });
    }

    fn unmount(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            d.remove::<VlcState>(Id::new("vlc_skin_state"));
        });
        ctx.set_cursor_icon(CursorIcon::Default);
    }

    fn render(&self, container: &mut Ui, controller: &mut PlayerController<'_>) {
        render_vlc(container, controller);
    }
}

fn fmt_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn vlc_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: VlcIcon,
    tk: &VlcTokens,
    active: bool,
    label: &str,
) -> egui::Response {
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.is_pointer_button_down_on() || active {
        tk.button_active
    } else if resp.hovered() {
        tk.button_hover
    } else {
        tk.button_bg
    };
    ui.painter().rect_filled(rect, tk.pill_radius, bg);
    let color = if active { tk.accent } else { tk.text_primary };
    draw_vlc_icon(ui.painter(), rect.center(), tk.btn_icon, tk.btn_icon_stroke, color, icon);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            tk.pill_radius,
            Stroke::new(tk.px(2.0).max(1.5), tk.focus_ring),
            StrokeKind::Inside,
        );
    }
    resp.on_hover_text(label)
}

fn render_vlc(ui: &mut Ui, controller: &mut PlayerController<'_>) {
    let ctx = ui.ctx().clone();
    let win_rect = ui.max_rect();
    let tk = VlcTokens::for_viewport(win_rect, controller.tokens().accent);

    let mut state = ctx
        .data(|d| d.get_temp::<VlcState>(Id::new("vlc_skin_state")))
        .unwrap_or_default();

    let mut opened = false;
    let options = controller.ui_state().panel == Some(PlayerPanel::Viewing)
        || controller.ui_state().subtitles_popup_open;
    let canvas = Rect::from_min_max(win_rect.min, win_rect.max - egui::vec2(0., tk.bar_h + tk.px(14.)));
    let video = ui.interact(canvas, Id::unique("vlc_video"), Sense::click());
    if video.double_clicked() { controller.toggle_fullscreen(); }
    let menu_open = video.context_menu_opened();
    video.context_menu(|ui| {
        ui.set_min_width(190.);
        ui.spacing_mut().interact_size.y = 30.;
        if ui.button(if controller.playing { "Pause" } else { "Play" }).clicked() { controller.toggle(); ui.close(); }
        if ui.button(if controller.muted { "Unmute" } else { "Mute" }).clicked() { controller.set_muted(!controller.muted); ui.close(); }
        ui.separator();
        for (title, tab) in [("Viewing options", 0), ("Playback speed", 1), ("Chapters", 2), ("Media information", 3)] {
            if ui.button(title).clicked() {
                controller.ui_state_mut().viewing_tab = tab;
                show_options(controller, false);
                opened = true;
                ui.close();
            }
        }
        if ui.button("Audio & subtitles").clicked() {
            show_options(controller, true);
            opened = true;
            ui.close();
        }
        ui.separator();
        if ui.selectable_label(state.playlist_open, "Playlist").clicked() { state.playlist_open = !state.playlist_open; ui.close(); }
        if ui.button("Picture in picture").clicked() { controller.action_mut().toggle_pip = true; ui.close(); }
        if ui.button(if controller.fullscreen { "Exit fullscreen" } else { "Fullscreen" }).clicked() { controller.toggle_fullscreen(); ui.close(); }
        if ui.button("Stop").clicked() { controller.exit(); ui.close(); }
    });
    let margin = ((win_rect.bottom() - canvas.bottom() + f32::from(controller.ui_state().vlc_subtitle_gap))
        * 720. / win_rect.height().max(1.)).ceil() as i64;
    if let Some(cmd) = crate::cnx_player::subtitle_margin_change(ui, controller.snapshot().token, margin) {
        controller.raw_command(cmd);
    }

    // Expire the held seek position once playback catches up.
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

    // Background + video.
    ui.painter().rect_filled(win_rect, tk.bar_radius, Color32::BLACK);
    if let Some(shape) = controller.take_video_shape() {
        ui.painter().add(shape);
    }

    // Error card (VLC style: plain dark box with a message and Retry/Back).
    if let Some(err) = controller.error().map(str::to_string) {
        match crate::playback_dialog::show(ui.ctx(), &err, false) {
            Some(crate::playback_dialog::Choice::Retry) => {
                controller.action_mut().retry_playback = true;
                let token = controller.snapshot().token;
                controller.raw_command(valor_player::PlayerCommand::Retry {token});
            }
            Some(crate::playback_dialog::Choice::Back) => controller.exit(),
            None => {}
        }
    }

    // ------------------------------------------------------------------
    // Chrome visibility: VLC keeps its controls up unless the user is
    // inside the video area and idle; it auto-hides in fullscreen only.
    // ------------------------------------------------------------------
    let pointer_moved = ctx.input(|i| i.pointer.delta().length_sq() > 0.25 || i.pointer.any_pressed());
    if pointer_moved {
        state.last_mouse_move = Some(Instant::now());
    }
    let idle = state
        .last_mouse_move
        .map(|t| t.elapsed() > Duration::from_secs(2))
        .unwrap_or(false);
    let chrome_visible = options || opened || menu_open || !controller.fullscreen
        || !idle
        || (controller.snapshot().state == valor_player::PlaybackState::Paused && controller.ui_state().skip_transition.is_none())
        || state.playlist_open
        || state.is_dragging_seek
        || state.seek_preview.is_some()
        || pointer_over_bar(&ctx, win_rect, &tk);
    if controller.fullscreen && !chrome_visible {
        ctx.set_cursor_icon(CursorIcon::None);
    }

    // ------------------------------------------------------------------
    // Keyboard shortcuts (VLC's own): Space play/pause, arrows seek,
    // up/down volume, f fullscreen, m mute, s subtitles cycle.
    // ------------------------------------------------------------------
    if !menu_open && !ctx.egui_wants_keyboard_input() {
        ui.input(|i| {
            if i.key_pressed(Key::Space) {
                controller.toggle();
            }
            if i.key_pressed(Key::ArrowLeft) {
                trigger_skip(controller, &mut state, -controller.ui_state().skip_secs.max(1.0));
            }
            if i.key_pressed(Key::ArrowRight) {
                trigger_skip(controller, &mut state, controller.ui_state().skip_secs.max(1.0));
            }
            if i.key_pressed(Key::ArrowUp) {
                let v = (controller.volume + 5.0).clamp(0.0, valor_player::MAX_VOLUME);
                controller.set_volume(v);
                state.osd_push(format!("Volume {:.0}%", v));
            }
            if i.key_pressed(Key::ArrowDown) {
                let v = (controller.volume - 5.0).clamp(0.0, valor_player::MAX_VOLUME);
                controller.set_volume(v);
                state.osd_push(format!("Volume {:.0}%", v));
            }
            if i.key_pressed(Key::F) || i.key_pressed(Key::F11) {
                controller.toggle_fullscreen();
            }
            if i.key_pressed(Key::M) {
                controller.set_muted(!controller.muted);
            }
            if i.key_pressed(Key::S) { cycle_subtitles(controller); }
            if i.key_pressed(Key::Escape) {
                if options {
                    controller.ui_state_mut().panel = None;
                    controller.ui_state_mut().subtitles_popup_open = false;
                } else if state.playlist_open { state.playlist_open = false; }
                else { controller.exit(); }
            }
        });
    }

    // ------------------------------------------------------------------
    // Bottom chrome: seek line + control bar (VLC's classic layout).
    // ------------------------------------------------------------------
    let bar_h = tk.bar_h;
    let bar_rect = Rect::from_min_max(Pos2::new(win_rect.left(), win_rect.bottom() - bar_h), win_rect.max);
    let seek_rect = Rect::from_min_max(
        Pos2::new(win_rect.left(), bar_rect.top() - tk.px(14.0)),
        Pos2::new(win_rect.right(), bar_rect.top()),
    );

    // Seek interaction first (it can start the fade via drag release).
    let seek_hit = Rect::from_min_max(
        Pos2::new(seek_rect.left(), seek_rect.center().y - tk.px(10.0)),
        Pos2::new(seek_rect.right(), seek_rect.center().y + tk.px(10.0)),
    );
    let can_seek = controller.can_seek() && controller.duration > 0.;
    let seek_resp = ui.allocate_rect(seek_hit, if can_seek { Sense::click_and_drag() } else { Sense::hover() });
    let has_dur = controller.duration.is_finite() && controller.duration > 0.0;
    let max_pos = if has_dur { controller.duration } else { 1.0 };
    let cur_pos = state
        .seek_preview
        .or_else(|| state.seek_hold.map(|(p, _)| p))
        .unwrap_or(controller.current_time)
        .clamp(0.0, max_pos);
    let was_dragging = state.is_dragging_seek;
    if can_seek && seek_resp.hovered() || seek_resp.dragged() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
        if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
            let frac = ((p.x - seek_hit.left()) / seek_hit.width().max(1.0)).clamp(0.0, 1.0);
            state.seek_preview = Some(f64::from(frac) * max_pos);
            if seek_resp.dragged() {
                state.is_dragging_seek = true;
            }
        }
    } else if !state.is_dragging_seek {
        state.seek_preview = None;
    }
    // Commit one seek on release without changing the pause state.
    if was_dragging && !seek_resp.dragged() {
        state.is_dragging_seek = false;
        if let Some(target) = state.seek_preview.take() {
            state.seek_hold = Some((target, Instant::now()));
            controller.seek(target);
        }
    }
    if seek_resp.clicked() {
        if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
            let frac = ((p.x - seek_hit.left()) / seek_hit.width().max(1.0)).clamp(0.0, 1.0);
            let target = f64::from(frac) * max_pos;
            controller.seek(target);
        }
    }

    // Paint seek bar.
    let seek_h = if can_seek && seek_resp.hovered() || state.is_dragging_seek {
        tk.seek_hover_h
    } else {
        tk.seek_h
    };
    let track = Rect::from_min_max(
        Pos2::new(seek_rect.left(), seek_rect.center().y - seek_h * 0.5),
        Pos2::new(seek_rect.right(), seek_rect.center().y + seek_h * 0.5),
    );
    ui.painter().rect_filled(track, tk.pill_radius, tk.track_bg);
    let frac = (cur_pos / max_pos).clamp(0.0, 1.0) as f32;
    let fill_x = track.left() + track.width() * frac;
    if frac > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_max(track.min, Pos2::new(fill_x, track.bottom())),
            tk.pill_radius,
            tk.accent,
        );
    }
    // Bookmarks / segments as thin ticks above the line, like VLC's
    // chapter marks.
    if has_dur {
        for bm in &controller.ui_state().bookmarks {
            let x = track.left() + track.width() * (bm.start_secs / max_pos).clamp(0.0, 1.0) as f32;
            ui.painter().line_segment(
                [Pos2::new(x, track.top() - tk.px(4.0)), Pos2::new(x, track.bottom())],
                Stroke::new(tk.px(2.0).max(1.0), tk.accent.gamma_multiply(0.7)),
            );
        }
    }
    if can_seek && seek_resp.hovered() || state.is_dragging_seek {
        ui.painter().circle_filled(Pos2::new(fill_x, track.center().y), tk.handle_r, tk.accent);
        if let Some(preview) = state.seek_preview {
            let tip = format!("{}", fmt_time(preview));
            let g = ui.painter().layout_no_wrap(tip, FontId::proportional(tk.px(11.0)), tk.text_primary);
            let tr = Rect::from_center_size(
                Pos2::new(fill_x.clamp(track.left() + tk.px(20.0), track.right() - tk.px(20.0)), track.top() - tk.px(16.0)),
                g.size() + Vec2::new(tk.px(10.0), tk.px(4.0)),
            );
            ui.painter().rect_filled(tr, tk.pill_radius, Color32::from_rgba_unmultiplied(0, 0, 0, 210));
            ui.painter().galley(tr.center() - g.size() * 0.5, g, tk.text_primary);
        }
    }

    if chrome_visible {
        // Bar background + hairline top border.
        ui.painter().rect_filled(bar_rect, tk.bar_radius, tk.bar_bg);
        ui.painter().line_segment(
            [bar_rect.left_top(), bar_rect.right_top()],
            Stroke::new(1.0, tk.bar_border),
        );

        let row_cy = bar_rect.center().y;
        let pad = tk.px(10.0);
        let btn = tk.btn_size;
        let gap = tk.group_gap;

        // ---- Left transport group: playlist, prev, play, next, stop,
        //      back10, fwd10 (VLC's classic order).
        let mut x = bar_rect.left() + pad;
        let mut slot = |x: &mut f32| -> Rect {
            let r = Rect::from_center_size(Pos2::new(*x + btn * 0.5, row_cy), Vec2::splat(btn));
            *x += btn + gap;
            r
        };

        let playlist_r = slot(&mut x);
        if vlc_button(ui, playlist_r, Id::new("vlc_playlist"), VlcIcon::Playlist, &tk, state.playlist_open, "Playlist").clicked() {
            state.playlist_open = !state.playlist_open;
        }
        let prev_r = slot(&mut x);
        if vlc_button(ui, prev_r, Id::new("vlc_prev"), VlcIcon::Prev, &tk, false, "Previous").clicked() {
            controller.prev();
        }
        let play_r = slot(&mut x);
        let play_icon = if controller.playing { VlcIcon::Pause } else { VlcIcon::Play };
        if vlc_button(ui, play_r, Id::new("vlc_play"), play_icon, &tk, false, "Play / Pause").clicked() {
            controller.toggle();
        }
        let next_r = slot(&mut x);
        if vlc_button(ui, next_r, Id::new("vlc_next"), VlcIcon::Next, &tk, false, "Next").clicked() {
            controller.next();
        }
        let stop_r = slot(&mut x);
        if vlc_button(ui, stop_r, Id::new("vlc_stop"), VlcIcon::Stop, &tk, false, "Stop").clicked() {
            controller.exit();
        }
        let back_r = slot(&mut x);
        if vlc_button(ui, back_r, Id::new("vlc_back10"), VlcIcon::Back10, &tk, false, "Back 10s").clicked() {
            trigger_skip(controller, &mut state, -controller.ui_state().skip_secs.max(1.0));
        }
        let fwd_r = slot(&mut x);
        if vlc_button(ui, fwd_r, Id::new("vlc_fwd10"), VlcIcon::Fwd10, &tk, false, "Forward 10s").clicked() {
            trigger_skip(controller, &mut state, controller.ui_state().skip_secs.max(1.0));
        }

        // ---- Time display (VLC: "current / duration", click toggles
        //      remaining time).
        let time_text = if state.show_remaining && has_dur {
            format!("-{}", fmt_time(max_pos - cur_pos))
        } else if has_dur {
            format!("{} / {}", fmt_time(cur_pos), fmt_time(max_pos))
        } else {
            fmt_time(cur_pos)
        };
        let time_font = FontId::monospace(tk.time_font);
        let time_galley = ui.painter().layout_no_wrap(time_text, time_font, tk.text_secondary);
        let time_w = time_galley.size().x + tk.px(16.0);
        let time_r = Rect::from_center_size(Pos2::new(x + time_w * 0.5, row_cy), Vec2::new(time_w, btn));
        ui.painter().galley(time_r.center() - time_galley.size() * 0.5, time_galley, tk.text_secondary);
        if ui.allocate_rect(time_r, Sense::click()).on_hover_text("Toggle elapsed / remaining").clicked() {
            state.show_remaining = !state.show_remaining;
        }
        x += time_w + gap * 2.0;

        // ---- Title, elided, VLC-ish (cone + title).
        let right_start = bar_rect.right() - pad;
        // Right group from the right edge: fullscreen, settings, speed,
        // subtitles, volume slider + mute.
        let fs_r = Rect::from_center_size(Pos2::new(right_start - btn * 0.5, row_cy), Vec2::splat(btn));
        let fs_icon = if controller.fullscreen { VlcIcon::FullscreenExit } else { VlcIcon::Fullscreen };
        if vlc_button(ui, fs_r, Id::new("vlc_fs"), fs_icon, &tk, false, "Fullscreen (F)").clicked() {
            controller.toggle_fullscreen();
        }
        let set_r = Rect::from_center_size(Pos2::new(fs_r.left() - gap - btn * 0.5, row_cy), Vec2::splat(btn));
        if vlc_button(ui, set_r, Id::new("vlc_settings"), VlcIcon::Settings, &tk, controller.ui_state().panel == Some(PlayerPanel::Viewing), "Viewing options").clicked() {
            if controller.ui_state().panel == Some(PlayerPanel::Viewing) {
                controller.ui_state_mut().panel = None;
            } else {
                show_options(controller, false);
                opened = true;
            }
        }
        let speed_r = Rect::from_center_size(Pos2::new(set_r.left() - gap - btn * 0.5, row_cy), Vec2::splat(btn));
        if vlc_button(ui, speed_r, Id::new("vlc_speed"), VlcIcon::Speed, &tk, false, &format!("Speed {:.2}x", controller.speed)).clicked() {
            let next = match controller.speed {
                s if s < 0.75 => 0.75,
                s if s < 1.0 => 1.0,
                s if s < 1.25 => 1.25,
                s if s < 1.5 => 1.5,
                s if s < 2.0 => 2.0,
                _ => 0.5,
            };
            controller.set_speed(next);
            state.osd_push(format!("Speed {next:.2}x"));
        }
        let subs_r = Rect::from_center_size(Pos2::new(speed_r.left() - gap - btn * 0.5, row_cy), Vec2::splat(btn));
        let subs_active = controller.active_subtitle.is_some();
        if vlc_button(ui, subs_r, Id::new("vlc_subs"), VlcIcon::Subtitles, &tk, subs_active, "Subtitles").clicked() {
            if controller.ui_state().subtitles_popup_open {
                controller.ui_state_mut().subtitles_popup_open = false;
            } else {
                show_options(controller, true);
                opened = true;
            }
        }

        // Volume: mute button + horizontal slider (VLC's right-side slider).
        let mute_r = Rect::from_center_size(Pos2::new(subs_r.left() - gap - btn * 0.5, row_cy), Vec2::splat(btn));
        let vol_icon = if controller.muted || controller.volume <= 0.1 {
            VlcIcon::VolumeMuted
        } else if controller.volume < 55.0 {
            VlcIcon::VolumeLow
        } else {
            VlcIcon::VolumeHigh
        };
        if vlc_button(ui, mute_r, Id::new("vlc_mute"), vol_icon, &tk, false, "Mute (M)").clicked() {
            controller.set_muted(!controller.muted);
        }
        let vol_track_r = Rect::from_center_size(
            Pos2::new(mute_r.left() - gap - tk.vol_track_w * 0.5, row_cy),
            Vec2::new(tk.vol_track_w, tk.px(18.0)),
        );
        let vol_resp = ui.allocate_rect(vol_track_r, Sense::click_and_drag());
        if vol_resp.hovered() || vol_resp.dragged() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let vol_frac = if controller.muted {
            0.0
        } else {
            (controller.volume / valor_player::MAX_VOLUME).clamp(0.0, 1.0) as f32
        };
        if vol_resp.dragged() || vol_resp.clicked() {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                let f = ((p.x - vol_track_r.left()) / vol_track_r.width()).clamp(0.0, 1.0);
                controller.set_volume(f64::from(f) * valor_player::MAX_VOLUME);
                if controller.muted {
                    controller.set_muted(false);
                }
            }
        }
        let vt = Rect::from_min_max(
            Pos2::new(vol_track_r.left(), row_cy - tk.vol_track_h * 0.5),
            Pos2::new(vol_track_r.right(), row_cy + tk.vol_track_h * 0.5),
        );
        ui.painter().rect_filled(vt, tk.pill_radius, tk.volume_track);
        let vx = vt.left() + vt.width() * vol_frac;
        if vol_frac > 0.0 {
            ui.painter().rect_filled(
                Rect::from_min_max(vt.min, Pos2::new(vx, vt.bottom())),
                tk.pill_radius,
                tk.accent,
            );
        }
        ui.painter().circle_filled(Pos2::new(vx, row_cy), tk.vol_handle_r, tk.text_primary);

        // Title between the transport group and the right group.
        let title_left = x + tk.px(12.0);
        let title_right = vol_track_r.left() - tk.px(16.0);
        if title_right > title_left + tk.px(40.0) {
            let cone = Rect::from_center_size(Pos2::new(title_left + tk.px(8.0), row_cy), Vec2::splat(tk.px(16.0)));
            draw_vlc_cone(ui.painter(), cone, tk.accent);
            let title = controller
                .current_item
                .as_ref()
                .map(|i| i.title.clone())
                .unwrap_or_default();
            let avail = title_right - cone.right() - tk.px(8.0);
            let g = elide(ui.painter(), &title, FontId::proportional(tk.title_font), tk.text_primary, avail);
            ui.painter().galley(
                Pos2::new(cone.right() + tk.px(8.0), row_cy - g.size().y * 0.5),
                g,
                tk.text_primary,
            );
        }
    }

    // ------------------------------------------------------------------
    // Playlist panel (VLC's classic left/bottom playlist): a compact list
    // of the queue with the current item highlighted. Drawn above the bar.
    // ------------------------------------------------------------------
    if state.playlist_open {
        let panel_h = (win_rect.height() * 0.42).min(tk.px(360.0));
        let panel = Rect::from_min_max(
            Pos2::new(win_rect.left(), win_rect.bottom() - tk.bar_h - panel_h),
            Pos2::new(win_rect.right(), win_rect.bottom() - tk.bar_h),
        );
        ui.painter().rect_filled(panel, tk.bar_radius, Color32::from_rgba_unmultiplied(0x1A, 0x1A, 0x1A, 246));
        ui.painter().line_segment([panel.left_top(), panel.right_top()], Stroke::new(1.0, tk.bar_border));
        let header = Rect::from_min_size(panel.min, Vec2::new(panel.width(), tk.px(30.0)));
        ui.painter().text(
            Pos2::new(header.left() + tk.px(12.0), header.center().y),
            Align2::LEFT_CENTER,
            "Playlist",
            FontId::proportional(tk.px(13.0)),
            tk.text_primary,
        );
        let close_r = Rect::from_center_size(Pos2::new(header.right() - tk.px(16.0), header.center().y), Vec2::splat(tk.px(22.0)));
        if vlc_button(ui, close_r, Id::new("vlc_playlist_close"), VlcIcon::Close, &tk, false, "Close playlist").clicked() {
            state.playlist_open = false;
        }
        let queue = controller.snapshot().queue.clone();
        let cur_idx = controller.snapshot().queue_index;
        let row_h = tk.px(26.0);
        let mut y = header.bottom() + tk.px(2.0);
        for (i, item) in queue.iter().enumerate() {
            if y + row_h > panel.bottom() {
                break;
            }
            let row = Rect::from_min_size(Pos2::new(panel.left(), y), Vec2::new(panel.width(), row_h));
            let resp = ui.interact(row, Id::new(("vlc_pl_row", i)), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            let is_cur = i == cur_idx;
            if is_cur {
                ui.painter().rect_filled(row, tk.bar_radius, tk.button_active);
            } else if resp.hovered() {
                ui.painter().rect_filled(row, tk.bar_radius, tk.button_hover);
            }
            if is_cur {
                draw_vlc_icon(ui.painter(), Pos2::new(row.left() + tk.px(14.0), row.center().y), tk.px(10.0), tk.btn_icon_stroke, tk.accent, VlcIcon::Play);
            }
            let g = elide(
                ui.painter(),
                &item.title,
                FontId::proportional(tk.px(12.5)),
                if is_cur { tk.accent } else { tk.text_primary },
                row.width() - tk.px(48.0),
            );
            ui.painter().galley(
                Pos2::new(row.left() + tk.px(28.0), row.center().y - g.size().y * 0.5),
                g,
                if is_cur { tk.accent } else { tk.text_primary },
            );
            if resp.clicked() {
                let token = controller.snapshot().token;
                controller.raw_command(valor_player::PlayerCommand::JumpToQueue { token, index: i });
            }
            y += row_h;
        }
    }

    // ------------------------------------------------------------------
    // Transient OSD (volume/speed), VLC draws it top-center briefly.
    // ------------------------------------------------------------------
    if let Some((text, ts)) = state.osd.clone() {
        if ts.elapsed() < Duration::from_millis(1400) {
            egui::Area::new(Id::new("vlc_osd"))
                .order(Order::Foreground)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, tk.px(18.0)))
                .interactable(false)
                .show(&ctx, |ui| {
                    let g = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(tk.px(14.0)), tk.text_primary);
                    let r = Rect::from_center_size(ui.cursor().min + Vec2::new(g.size().x * 0.5, g.size().y * 0.5), g.size() + Vec2::new(tk.px(24.0), tk.px(12.0)));
                    ui.painter().rect_filled(r, tk.pill_radius, Color32::from_rgba_unmultiplied(0, 0, 0, 200));
                    ui.painter().galley(r.center() - g.size() * 0.5, g, tk.text_primary);
                });
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            state.osd = None;
        }
    }

    // ------------------------------------------------------------------
    // Buffering / loading: VLC shows a small spinner in the center.
    // ------------------------------------------------------------------
    if controller.buffering && controller.error().is_none() {
        crate::spinner::playback_spinner(ui, win_rect.center(), tk.px(22.), tk.accent,
            controller.ui_state().prefers_reduced_motion);
    }

    // Subtitles (VLC renders them low, in a plain sans font).
    if !controller.cues.trim().is_empty() {

        let g = ui.painter().layout(
            controller.cues.clone(),
            FontId::proportional(tk.sub_font_size),
            Color32::WHITE,
            win_rect.width() * 0.8,
        );
        let y = canvas.bottom() - f32::from(controller.ui_state().vlc_subtitle_gap) - g.size().y * 0.5;
        let bg = Rect::from_center_size(Pos2::new(win_rect.center().x, y), g.size() + Vec2::new(tk.px(16.0), tk.px(6.0)));
        ui.painter().rect_filled(bg, tk.bar_radius, Color32::from_black_alpha(120));
        ui.painter().galley(
            Pos2::new(win_rect.center().x - g.size().x * 0.5, y - g.size().y * 0.5),
            g,
            Color32::WHITE,
        );
    }

    controller.show_options(ui, opened);
    ctx.data_mut(|d| d.insert_temp(Id::new("vlc_skin_state"), state));
}

fn show_options(controller: &mut PlayerController<'_>, tracks: bool) {
    let state = controller.ui_state_mut();
    state.panel = (!tracks).then_some(PlayerPanel::Viewing);
    state.subtitles_popup_open = tracks;
}

fn ui_state_skip_idle(controller: &PlayerController<'_>) -> bool {
    controller.ui_state().skip_transition.is_none()
}

fn pointer_over_bar(ctx: &egui::Context, win_rect: Rect, tk: &VlcTokens) -> bool {
    ctx.input(|i| i.pointer.hover_pos())
        .map(|p| p.y >= win_rect.bottom() - tk.bar_h - tk.px(20.0))
        .unwrap_or(false)
}

/// Kick off a Netflix-style skip from the VLC skin, reusing the shared
/// transition so the fade looks identical to the other player surfaces.
fn trigger_skip(controller: &mut PlayerController<'_>, state: &mut VlcState, delta: f64) {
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
    state.seek_hold = Some((target, Instant::now()));
    controller.skip_to(target, false);
    state.osd_push(format!("{} {}", if delta >= 0.0 { "+" } else { "-" }, delta.abs().round()));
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

fn elide(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> std::sync::Arc<egui::Galley> {
    if max_w <= 1.0 {
        return painter.layout_no_wrap(String::new(), font, color);
    }
    let g = painter.layout_no_wrap(text.to_string(), font.clone(), color);
    if g.size().x <= max_w {
        return g;
    }
    let ell = "…";
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + ell;
        let cg = painter.layout_no_wrap(candidate, font.clone(), color);
        if cg.size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let candidate: String = chars[..lo].iter().collect::<String>() + ell;
    painter.layout_no_wrap(candidate, font, color)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars.saturating_sub(1)).collect::<String>() + "…"
}

#[test]
fn vlc_toolbar_opens_options_and_tracks() {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
    let tokens = crate::shell_tokens::ShellTokens::default();
    let tk = VlcTokens::for_viewport(rect, tokens.accent);
    let snapshot = valor_player::PlayerSnapshot::default();
    for (slot, panel) in [(1., "cnx_viewing_panel"), (3., "cnx_subs_audio_panel"), (0., "context")] {
        let ctx = egui::Context::default();
        let mut state = crate::player_ui::PlayerUiState::default();
        let pos = rect.max - Vec2::new(
            tk.px(10.) + tk.btn_size * 0.5 + slot * (tk.btn_size + tk.group_gap),
            tk.bar_h * 0.5,
        );
        let (pos, button) = if panel == "context" {
            (rect.center(), egui::PointerButton::Secondary)
        } else { (pos, egui::PointerButton::Primary) };
        for press in [None, Some(true), Some(false)] {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = press {
                events.push(egui::Event::PointerButton {
                    pos, pressed, button, modifiers: egui::Modifiers::NONE,
                });
            }
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ui| {
                render_vlc(ui, &mut PlayerController::new(&snapshot, &tokens, None, &mut state, None, &mut |_| {}));
            });
            output.textures_delta.clear();
        }
        if panel == "context" {
            assert!(egui::Popup::is_any_open(&ctx));
        } else {
            assert!(ctx.memory(|m| m.area_rect(Id::new(panel)).is_some()), "{panel}");
        }
    }
}

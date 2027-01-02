use super::icons::{draw_icon, CinemaIcon};
use super::tokens::CinemaTokens;
use crate::player_controller::PlayerController;
use crate::series_provider::{EpisodeInfo, SeriesData};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, ScrollArea, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::time::{Duration, Instant};
use valor_player::PlayerTrack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CinemaPanel {
    NextEpisode,
    Episodes,
    AudioSubtitles,
    PlaybackSpeed,
    Stats,
}

#[derive(Debug, Clone)]
pub struct CinemaState {
    pub active_panel: Option<CinemaPanel>,
    pub next_preview_clicked: bool,
    pub suppress_next_hover: bool,
    pub cast_hover_since: Option<f64>,
    pub cast_hover_handled: bool,
    pub panel_hover_leave_at: Option<Instant>,
    pub season_picker_open: bool,
    pub queue_tab: bool,
    pub selected_episode: Option<String>,
    pub selected_season: Option<u32>,
    pub scroll_current_ep_into_view: bool,
    pub volume_popup_open: bool,
    pub volume_hover_leave_at: Option<Instant>,
    pub last_mouse_move: Instant,
    pub last_pause_at: Option<Instant>,
    pub pending_click_at: Option<Instant>,
    pub dismissed_next_ep_for_item: Option<String>,
    pub dismissed_intro_for_item: Option<String>,
    pub next_ep_countdown_started: Option<f64>,
    pub is_dragging_seek: bool,
    pub seek_preview_time: Option<f64>,
    pub seek_hold: Option<(f64, Instant)>,
    pub panel_hover: Option<(CinemaPanel, Instant)>,
    pub volume_osd_until: Option<Instant>,
    pub volume_osd_value: Option<(f64, bool)>,
    pub report_toast_until: Option<Instant>,
    pub panel_anim_last_shown: Option<CinemaPanel>,
    pub panel_anim_changed_at: Option<Instant>,
    pub panel_anim_closing_at: Option<Instant>,
    pub eq_peaks: [f32; 3],
}

impl Default for CinemaState {
    fn default() -> Self {
        Self {
            active_panel: None,
            next_preview_clicked: false,
            suppress_next_hover: false,
            cast_hover_since: None,
            cast_hover_handled: false,
            panel_hover_leave_at: None,
            season_picker_open: false,
            queue_tab: false,
            selected_episode: None,
            selected_season: None,
            scroll_current_ep_into_view: false,
            volume_popup_open: false,
            volume_hover_leave_at: None,
            last_mouse_move: Instant::now(),
            last_pause_at: None,
            pending_click_at: None,
            dismissed_next_ep_for_item: None,
            dismissed_intro_for_item: None,
            next_ep_countdown_started: None,
            is_dragging_seek: false,
            seek_preview_time: None,
            seek_hold: None,
            panel_hover: None,
            volume_osd_until: None,
            volume_osd_value: None,
            report_toast_until: None,
            panel_anim_last_shown: None,
            panel_anim_changed_at: None,
            panel_anim_closing_at: None,
            eq_peaks: [0.0; 3],
        }
    }
}

const CLOSE_DURATION: Duration = Duration::from_millis(100);

pub fn panel_open_amount(
    ctx: &egui::Context,
    state: &mut CinemaState,
    panel: CinemaPanel,
    prefers_reduced: bool,
) -> f32 {
    if state.panel_anim_last_shown != Some(panel) {
        state.panel_anim_last_shown = Some(panel);
        state.panel_anim_changed_at = Some(Instant::now());
        state.panel_anim_closing_at = None;
    }
    if prefers_reduced {
        return 1.0;
    }
    if let Some(close_at) = state.panel_anim_closing_at {
        let t = close_at.elapsed().as_secs_f32() / CLOSE_DURATION.as_secs_f32();
        if t < 1.0 {
            ctx.request_repaint();
            return 1.0 - t * t * (3.0 - 2.0 * t);
        }
        return 0.0;
    }
    let open_at = state.panel_anim_changed_at.unwrap_or_else(Instant::now);
    let t = open_at.elapsed().as_secs_f32() / 0.09;
    if t < 1.0 {
        ctx.request_repaint();
    }
    0.65 + 0.35 * ease_out_cubic(t.clamp(0.0, 1.0))
}

pub fn begin_panel_close(state: &mut CinemaState) {
    if state.panel_anim_closing_at.is_none() {
        state.panel_anim_closing_at = Some(Instant::now());
    }
    state.active_panel = None;
    state.panel_hover_leave_at = None;
    state.next_preview_clicked = false;
}

pub fn panel_is_finished_closing(state: &CinemaState) -> bool {
    state
        .panel_anim_closing_at
        .map(|t| t.elapsed() >= CLOSE_DURATION)
        .unwrap_or(false)
}

pub fn fade_color(c: Color32, alpha: f32) -> Color32 {
    let a = (c.a() as f32 * alpha.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn apply_dark_scrollbar_style(ui: &mut Ui, tk: &CinemaTokens) {
    let style = ui.style_mut();
    style.spacing.scroll.floating = false;
    style.spacing.scroll.bar_width = (6.0 * tk.scale).max(4.0);
    style.spacing.scroll.bar_inner_margin = 6.0 * tk.scale;
    style.spacing.scroll.bar_outer_margin = 0.;
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x5c, 0x5c, 0x5c);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x88, 0x88, 0x88);
    style.visuals.widgets.active.bg_fill = Color32::from_rgb(0xaa, 0xaa, 0xaa);
    style.visuals.extreme_bg_color = Color32::from_rgb(0x1a, 0x1a, 0x1a);
}

pub fn accessible_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    label: &str,
    tk: &CinemaTokens,
) -> egui::Response {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::ZERO,
            Stroke::new((2.5 * tk.scale).max(1.5), tk.focus_ring),
            StrokeKind::Outside,
        );
    }
    resp
}

pub fn panel_rect_with_anim(base_rect: Rect, anim: f32, tk: &CinemaTokens) -> Rect {
    let dy = (1.0 - anim.clamp(0.0, 1.0)) * tk.px(18.0);
    base_rect.translate(egui::Vec2::new(0.0, dy))
}

pub(crate) fn panel_wheel_scroll<R>(
    ui: &mut Ui,
    offset_id: Id,
    region: Rect,
    content_h: f32,
    viewport_h: f32,
    mut make_area: impl FnMut() -> ScrollArea,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let max_offset = (content_h.max(viewport_h) - viewport_h).max(0.0);
    let stored = ui.ctx().data(|d| d.get_temp::<f32>(offset_id)).unwrap_or(0.0);
    let mut area = make_area();
    if max_offset > 0.5 {
        area = area.vertical_scroll_offset(stored.clamp(0.0, max_offset));
    }
    let hovered = ui.ctx().input(|i| {
        i.pointer.hover_pos().is_some_and(|p| region.contains(p))
    });
    if max_offset > 0.5 && hovered {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta.abs() > 0.1 {
            let cur = (stored - delta).clamp(0.0, max_offset);
            ui.ctx().data_mut(|d| d.insert_temp(offset_id, cur));
            area = area.vertical_scroll_offset(cur);
        }
    }
    let out = area.show(ui, add_contents);
    let real = out.state.clamped_offset().y;
    let max_real = (out.content_size.y.max(viewport_h) - viewport_h).max(0.0);
    if max_real > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(offset_id, real));
    } else if stored != 0.0 {
        ui.ctx().data_mut(|d| d.remove_temp::<f32>(offset_id));
    }
    out
}

#[expect(clippy::too_many_arguments, reason = "Keep the public episode panel signature compatible with existing skins.")]
pub fn render_next_episode_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    next_ep: &EpisodeInfo,
    queue_fallback: bool,
    countdown_progress: f32,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
    anim: f32,
) -> Rect {
    let base_rect = Rect::from_min_size(
        Pos2::new(
            (win_rect.right() - tk.next_ep_right - tk.next_ep_w).max(win_rect.left() + tk.px(16.0)),
            (win_rect.bottom() - tk.panel_bottom_anchor - tk.next_ep_h).max(win_rect.top() + tk.px(16.0)),
        ),
        Vec2::new(
            tk.next_ep_w.min(win_rect.width() - tk.px(32.0)),
            tk.next_ep_h.min(win_rect.height() - tk.px(132.0)),
        ),
    );
    if countdown_progress > 0.0 {
        let now_t = ctx.input(|i| i.time);
        let last_seen_id = Id::unique("cinema_next_ep_pip_last_seen");
        let start_id = Id::unique("cinema_next_ep_pip_start_time");
        let last_seen = ctx.data(|d| d.get_temp::<f64>(last_seen_id));
        let fresh_entry = last_seen.is_none_or(|prev| now_t - prev > 0.45 || now_t < prev);
        let pip_start = if fresh_entry {
            ctx.data_mut(|d| {
                d.insert_temp(start_id, now_t);
            });
            now_t
        } else {
            ctx.data(|d| d.get_temp::<f64>(start_id).unwrap_or(now_t))
        };
        ctx.data_mut(|d| d.insert_temp(last_seen_id, now_t));

        let raw_pip = ((now_t - pip_start) / 0.72).clamp(0.0, 1.0) as f32;
        let pip_eased = if anim <= 0.001 {
            0.0
        } else {
            1.0 - (1.0 - raw_pip).powi(3)
        };
        let raw_poster = ((now_t - pip_start) / 0.85).clamp(0.0, 1.0) as f32;
        let poster_eased = if anim <= 0.001 {
            0.0
        } else {
            1.0 - (1.0 - raw_poster).powi(3)
        };
        if raw_pip < 1.0 || raw_poster < 1.0 {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| {
            d.insert_temp(Id::unique("cinema_next_ep_poster_alpha"), poster_eased);
        });

        let pip_w = (win_rect.width() * 0.24).clamp(180., 340.);
        let pip_h = pip_w * 9. / 16.;
        let pip_rect = Rect::from_min_size(
            win_rect.min + Vec2::new(tk.px(32.), tk.px(28.)),
            Vec2::new(pip_w, pip_h),
        );
        ctx.data_mut(|d| {
            d.insert_temp(Id::unique("cinema_next_ep_pip_state"), (pip_rect, pip_eased));
        });
        let (rendered_rect, rendered_dim) = ctx
            .data(|d| d.get_temp::<(Rect, f32)>(Id::unique("cinema_next_ep_rendered_rect")))
            .unwrap_or((win_rect, 0.0));
        let bg_layer = ctx.layer_painter(egui::LayerId::new(
            Order::Middle,
            Id::unique("cinema_next_ep_backdrop"),
        ));
        if rendered_dim > 0.001 {
            bg_layer.rect_stroke(
                rendered_rect,
                8.0 * rendered_dim,
                Stroke::new(1.5, fade_color(Color32::from_white_alpha(72), rendered_dim)),
                egui::StrokeKind::Outside,
            );
        }
        let rating_str_key = controller
            .ui_state()
            .bookmark_fingerprint
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| {
                controller
                    .current_item
                    .as_ref()
                    .map(|i| i.id.clone())
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                controller
                    .snapshot()
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let rating_key = Id::unique("cinema_episode_reaction").with(&rating_str_key);
        let current_rating = controller
            .ui_state()
            .episode_ratings
            .get(&rating_str_key)
            .and_then(|s| super::next_ep::EpisodeReaction::from_str(s));
        let mut watch_clicked = false;
        let mut next_clicked = false;

        egui::Area::new(Id::unique("cinema_next_ep_pip_area"))
            .fade_in(false)
            .order(Order::Foreground)
            .fixed_pos(rendered_rect.min)
            .show(ctx, |ui| {
                let resp = ui
                    .allocate_rect(rendered_rect, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Click to return to credits");
                if resp.clicked() {
                    watch_clicked = true;
                }
            });

        let scale = tk.scale.clamp(0.7, 1.35).min(win_rect.width() / 460.);
        let rating_alpha = ((rendered_dim - 0.30) / 0.70).clamp(0.0, 1.0);
        let (_rating_interacted, rating_changed) = if rating_alpha > 0.001 {
            super::next_ep::render_pip_rating_control(
                ctx,
                rendered_rect,
                rating_key,
                current_rating,
                scale,
                rating_alpha,
            )
        } else {
            (false, None)
        };
        if let Some(new_rating) = rating_changed {
            if !rating_str_key.is_empty() {
                let encoded = new_rating.map(|r| r.as_str().to_owned());
                if let Some(ref val) = encoded {
                    controller
                        .ui_state_mut()
                        .episode_ratings
                        .insert(rating_str_key.clone(), val.clone());
                } else {
                    controller
                        .ui_state_mut()
                        .episode_ratings
                        .remove(&rating_str_key);
                }
                controller.action_mut().episode_rating_update = Some((rating_str_key, encoded));
            }
        }

        let btn_w = tk.px(200.0).max(132.0);
        let btn_h = tk.px(56.0).max(40.0);
        let btn_gap = tk.px(16.0).max(10.0);
        let btn_bottom = win_rect.bottom() - tk.panel_bottom_anchor - tk.px(24.0);
        let primary_rect = Rect::from_min_size(
            Pos2::new(win_rect.right() - tk.px(50.0) - btn_w, btn_bottom - btn_h),
            Vec2::new(btn_w, btn_h),
        );
        let secondary_rect = primary_rect.translate(Vec2::new(-(btn_w + btn_gap), 0.0));
        let remaining = (1.0 - countdown_progress).clamp(0.0, 1.0);
        let actions_rect = Rect::from_min_max(secondary_rect.min, primary_rect.max);

        let btn_alpha = ((rendered_dim - 0.12) / 0.88).clamp(0.0, 1.0);
        egui::Area::new(Id::unique("cinema_panel_next_ep"))
            .fade_in(false)
            .order(Order::Foreground)
            .fixed_pos(actions_rect.min)
            .show(ctx, |ui| {
                let (wc, ne) = super::next_ep::render_next_ep_action_buttons(
                    ui,
                    primary_rect,
                    secondary_rect,
                    "Next Episode",
                    remaining,
                    tk.px(22.0).max(14.0),
                    tk,
                    btn_alpha,
                );
                if wc {
                    watch_clicked = true;
                }
                if ne && state.panel_anim_closing_at.is_none() {
                    next_clicked = true;
                }
            });

        if watch_clicked {
            ctx.data_mut(|d| {
                d.remove::<f64>(last_seen_id);
                d.remove::<f64>(start_id);
                d.remove::<f32>(Id::unique("cinema_next_ep_poster_alpha"));
            });
            state.dismissed_next_ep_for_item = Some(controller.current_item.as_ref().map(|i| i.id.clone()).unwrap_or_default());
            state.suppress_next_hover = true;
            begin_panel_close(state);
            state.next_ep_countdown_started = None;
        } else if next_clicked {
            ctx.data_mut(|d| {
                d.remove::<f64>(last_seen_id);
                d.remove::<f64>(start_id);
                d.remove::<f32>(Id::unique("cinema_next_ep_poster_alpha"));
            });
            let ep_id = next_ep.id.clone();
            state.dismissed_next_ep_for_item = Some(controller.current_item.as_ref().map(|i| i.id.clone()).unwrap_or_default());
            state.suppress_next_hover = true;
            begin_panel_close(state);
            ctx.request_repaint();
            state.next_ep_countdown_started = None;
            if queue_fallback {
                controller.next();
            } else {
                controller.play_item(&ep_id);
            }
        }
        return actions_rect;
    }

    let panel_rect = panel_rect_with_anim(base_rect, anim, tk);

    egui::Area::new(Id::unique("cinema_panel_next_ep"))
        .fade_in(false)
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            let bg = fade_color(tk.panel_bg, anim);
            let body_bg = fade_color(tk.body_bg, anim);
            let fg = fade_color(tk.text_primary, anim);
            let fg2 = fade_color(tk.text_secondary, anim);
            let accent = fade_color(tk.accent, anim);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, bg);

            let header_rect = Rect::from_min_size(
                panel_rect.min,
                Vec2::new(panel_rect.width(), tk.next_ep_header_h.min(panel_rect.height() * 0.35)),
            );
            ui.painter().text(
                Pos2::new(header_rect.left() + tk.px(28.0), header_rect.center().y),
                Align2::LEFT_CENTER,
                "Next Episode",
                FontId::proportional(tk.px(36.0)),
                fg,
            );
            let close_rect = Rect::from_min_size(
                Pos2::new(header_rect.right() - tk.px(56.0), header_rect.top() + tk.px(14.0)),
                Vec2::splat(tk.px(44.0)),
            );
            let close_resp = accessible_button(ui, close_rect, Id::unique("cinema_next_ep_close"), "Dismiss next episode", tk);
            draw_icon(ui.painter(), close_rect.center(), tk.px(26.0), tk.px(3.0), fg, CinemaIcon::Close);
            if close_resp.clicked() {
                state.dismissed_next_ep_for_item = Some(controller.current_item.as_ref()
                    .map(|item| item.id.clone()).unwrap_or_default());
                state.suppress_next_hover = true;
                begin_panel_close(state);
                state.next_ep_countdown_started = None;
                return;
            }

            let p = ui.painter();

            let body_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left(), header_rect.bottom()),
                panel_rect.max,
            );
            p.rect_filled(body_rect, tk.panel_radius, body_bg);

            let pad = tk.px(28.0);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(body_rect.left() + pad, body_rect.center().y - tk.next_ep_thumb_h * 0.5),
                Vec2::new(tk.next_ep_thumb_w, tk.next_ep_thumb_h),
            );
            p.rect_filled(thumb_rect, CornerRadius::ZERO, fade_color(Color32::from_rgb(0x22, 0x22, 0x22), anim));
            if let Some(u) = next_ep.thumbnail_url.as_deref() {
                if u.starts_with('/') {
                    crate::media_pages::request_still_fetch(ui, u);
                }
            }
            let next_tex = controller.visible_artwork(ui, thumb_rect, next_ep);
            if let Some(tex_id) = next_tex {
                p.image(
                    tex_id,
                    thumb_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    fade_color(Color32::WHITE, anim),
                );
            }

            let play_center = thumb_rect.center();
            let play_r = tk.next_ep_play_d * 0.5;
            p.circle_filled(play_center, play_r, fade_color(Color32::from_rgba_unmultiplied(0, 0, 0, 175), anim));
            p.circle_stroke(
                play_center,
                play_r,
                Stroke::new(tk.px(4.0), fade_color(Color32::from_rgba_unmultiplied(255, 255, 255, 90), anim)),
            );
            let fill_frac = countdown_progress.clamp(0.0, 1.0);
            if fill_frac > 0.01 {
                let steps = ((fill_frac * 36.0).ceil() as usize).max(2);
                let start = -std::f32::consts::FRAC_PI_2;
                let end = start + std::f32::consts::TAU * fill_frac;
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|i| {
                        let a = start + (end - start) * (i as f32 / steps as f32);
                        Pos2::new(play_center.x + play_r * a.cos(), play_center.y + play_r * a.sin())
                    })
                    .collect();
                p.add(Shape::line(pts, Stroke::new(tk.px(5.0), accent)));
            }
            draw_icon(p, play_center, tk.px(42.0), tk.px(3.0), fg, CinemaIcon::Play);

            let text_left = thumb_rect.right() + tk.px(24.0);
            let text_w = (body_rect.right() - pad - text_left).max(tk.px(80.0));
            let title_str = format!("{}  {}", next_ep.number, next_ep.title);
            let mut job = egui::text::LayoutJob::simple(title_str, FontId::proportional(tk.px(26.)), fg, text_w);
            job.wrap.max_rows = 1;
            let title = p.layout_job(job);
            let title_pos = Pos2::new(text_left, thumb_rect.top() + tk.px(8.));
            let desc_pos = title_pos + Vec2::new(0., title.size().y + tk.px(12.));
            p.galley(title_pos, title, fg);
            let description = if !next_ep.description.trim().is_empty() {
                next_ep.description.clone()
            } else if next_ep.duration > 0. {
                format!("{:.0} min · Synopsis unavailable", next_ep.duration / 60.)
            } else {
                "Synopsis unavailable".to_owned()
            };
            let mut job = egui::text::LayoutJob::simple(description, FontId::proportional(tk.px(21.)), fg2, text_w);
            job.wrap.max_rows = ((thumb_rect.bottom() - desc_pos.y) / tk.px(26.)).max(1.) as usize;
            p.galley(desc_pos, p.layout_job(job), fg2);

            let resp = accessible_button(
                ui,
                Rect::from_center_size(play_center, Vec2::splat(play_r * 2.0)),
                Id::unique("cinema_next_ep_play_btn"),
                &format!("Play next episode: {}", next_ep.title),
                tk,
            );
            if resp.clicked() && state.panel_anim_closing_at.is_none() {
                let ep_id = next_ep.id.clone();
                state.dismissed_next_ep_for_item = Some(controller.current_item.as_ref().map(|i| i.id.clone()).unwrap_or_default());
                state.suppress_next_hover = true;
                begin_panel_close(state);
                ctx.request_repaint();
                state.next_ep_countdown_started = None;
                if queue_fallback {
                    controller.next();
                } else {
                    controller.play_item(&ep_id);
                }
            }
        });

    panel_rect
}

#[expect(clippy::too_many_arguments, reason = "Keep the public visualizer inputs compatible with skin renderers.")]
pub fn draw_now_playing_bars(
    painter: &egui::Painter,
    peaks: &mut [f32; 3],
    center: Pos2,
    tk: &CinemaTokens,
    peak: f32,
    active: bool,
    prefers_reduced: bool,
    anim: f32,
) {
    let lane_factors = [0.55f32, 1.0f32, 0.75f32];
    let max_h = tk.px(22.0);
    let min_h = tk.px(3.5);
    let level = if !active { 0. } else if prefers_reduced { 0.55 } else {
        peak.clamp(0., 1.).sqrt()
    };
    for b in 0..3 {
        let target = (min_h + (max_h - min_h) * level * lane_factors[b]).max(min_h);
        let cur = peaks[b];
        let next = if !active { min_h } else if prefers_reduced || target > cur {
            if prefers_reduced { target } else { cur + (target - cur) * 0.65 }
        } else {
            cur + (target - cur) * 0.22
        };
        peaks[b] = next;
        let bar_h = next.max(min_h);
        let bar_w = tk.px(4.0);
        let x = center.x + b as f32 * tk.px(7.0) - tk.px(7.0);
        let bar = Rect::from_min_size(
            Pos2::new(x, center.y - bar_h * 0.5),
            Vec2::new(bar_w, bar_h),
        );
        painter.rect_filled(bar, 1.0, fade_color(tk.accent, anim));
    }
}

pub fn render_episodes_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    series: &SeriesData,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
    anim: f32,
) -> Rect {
    let panel_w = tk.episodes_w.min(win_rect.width());
    let panel_h = tk.episodes_h.min(win_rect.height() - tk.panel_bottom_anchor - tk.px(16.0)).max(tk.px(240.0));
    let base_rect = Rect::from_min_size(
        Pos2::new(
            win_rect.right() - panel_w,
            win_rect.bottom() - tk.panel_bottom_anchor - panel_h,
        ),
        Vec2::new(panel_w, panel_h),
    );
    let panel_rect = panel_rect_with_anim(base_rect, anim, tk);

    let active_season_num = state.selected_season.unwrap_or(series.current_season);
    let prefers_reduced = controller.ui_state().prefers_reduced_motion;
    let audio_peak = controller.audio_peak;
    let audio_active = controller.audio_active;
    let mut eq_peaks = state.eq_peaks;

    egui::Area::new(Id::unique("cinema_panel_episodes"))
        .fade_in(false)
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            apply_dark_scrollbar_style(ui, tk);
            let fg = fade_color(tk.text_primary, anim);
            let fg2 = fade_color(tk.text_secondary, anim);
            let hover_bg = fade_color(tk.hover_bg, anim);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, fade_color(tk.panel_bg, anim));

            let tabs = Rect::from_min_size(panel_rect.min, Vec2::new(panel_w, tk.px(70.).max(42.)));
            let has_episodes = series.has_episodes();
            let count = controller.snapshot().queue.len();
            let queue_title = format!("Queue ({count})");
            let scale = tk.scale.min(panel_w / 650.).max(0.55);
            let font = FontId::proportional((20. * scale).max(12.));
            let strip = tabs.shrink2(egui::vec2(16. * scale, 6. * scale));
            let mut active = None;
            let mut x = strip.left();
            let queue = !has_episodes || state.queue_tab;
            for (idx, title) in ["Episodes", queue_title.as_str()].into_iter().enumerate() {
                if idx == 0 && !has_episodes { continue; }
                let width = ui.painter().layout_no_wrap(title.into(), font.clone(), fg).size().x + 36. * scale;
                let rect = Rect::from_min_size(egui::pos2(x, strip.top()), Vec2::new(width, strip.height()));
                let selected = (idx == 1) == queue;
                let hit = accessible_button(ui, rect, ui.scope_id().with(("cinema-tab", idx)), title, tk);
                if selected {
                    active = Some(Rect::from_min_max(rect.left_bottom() - egui::vec2(0., 3.), rect.right_bottom()));
                } else if hit.hovered() {
                    ui.painter().rect_filled(rect, 8, hover_bg);
                }
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, title, font.clone(),
                    if selected || hit.hovered() { fg } else { fg2 });
                if hit.clicked() && !selected { state.queue_tab = idx == 1; }
                x = rect.right();
            }
            crate::settings_page::paint_tab_indicator(ui, ui.scope_id().with("cinema-tabs"),
                strip, controller.tokens().divider, queue as usize, active, prefers_reduced);
            if queue {
                let mut right = strip.right();
                for (title, add_media) in [("+ Add media", true), ("Clear upcoming", false)] {
                    let width = ui.painter().layout_no_wrap(title.into(), font.clone(), fg).size().x + 24. * scale;
                    if right - width < x { break; }
                    let rect = Rect::from_min_max(egui::pos2(right - width, strip.top()), egui::pos2(right, strip.bottom()));
                    let hit = accessible_button(ui, rect, ui.scope_id().with(title), title, tk);
                    if hit.hovered() { ui.painter().rect_filled(rect, 8, hover_bg); }
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, title, font.clone(), fg);
                    if hit.clicked() {
                        if add_media {
                            controller.action_mut().choose_queue_source = true;
                            state.active_panel = None;
                        } else {
                            controller.raw_command(valor_player::PlayerCommand::ClearQueue { token: controller.snapshot().token });
                        }
                    }
                    right -= width;
                }
                let body = Rect::from_min_max(tabs.left_bottom(), panel_rect.max).shrink(10.);
                let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
                list.set_clip_rect(body);
                ScrollArea::vertical().id_salt("cinema-queue").show(&mut list, |ui| {
                    let snapshot = controller.snapshot();
                    let mut command = None;
                    for (index, entry) in snapshot.queue.iter().enumerate() {
                        let current = index == snapshot.queue_index;
                        let (r, hit) = ui.allocate_exact_size(Vec2::new(ui.available_width(), tk.px(96.).max(58.)), Sense::click());
                        if current || hit.hovered() { ui.painter().rect_filled(r, 8, hover_bg); }
                        let thumb = Rect::from_center_size(r.left_center() + egui::vec2(76. * scale, 0.), Vec2::new(128., 72.) * scale);
                        let mut x = r.left() + 12.;
                        if let Some((tex, _)) = controller.ui_state().queue_thumbnails.get(&entry.path) {
                            ui.painter().image(*tex, thumb, Rect::from_min_max(Pos2::ZERO, egui::pos2(1.,1.)), Color32::WHITE);
                            x = thumb.right() + 18. * scale;
                        }
                        let label = if current { "NOW PLAYING" } else if index > snapshot.queue_index { "UP NEXT" } else { "PREVIOUS" };
                        ui.painter().text(egui::pos2(x, r.center().y - 17. * scale), Align2::LEFT_CENTER, label, FontId::proportional((14. * scale).max(10.)), if current { tk.accent } else { fg2 });
                        let font = FontId::proportional(tk.px(23.).max(14.));
                        let title = crate::ui_helpers::truncate_text_exact(ui.painter(), &entry.title, font.clone(), (r.right()-x-78.).max(1.));
                        ui.painter().text(egui::pos2(x, r.center().y + 11. * scale), Align2::LEFT_CENTER, title, font, fg);
                        if has_episodes && !current {
                            hit.context_menu(|ui| {
                                if ui.button("Remove from queue").clicked() {
                                    command = Some(valor_player::PlayerCommand::RemoveQueueItem { token: snapshot.token, index });
                                    ui.close();
                                }
                            });
                        }
                        if let Some(cmd) = crate::player_ui::queue_row_controls(ui, r, index, snapshot, !has_episodes) {
                            command = Some(cmd);
                        } else if hit.clicked() && !current {
                            command = Some(valor_player::PlayerCommand::JumpToQueue { token: snapshot.token, index });
                        }
                    }
                    if let Some(cmd) = command { controller.raw_command(cmd); }
                });
                return;
            }
            let multi_season = series.seasons.len() > 1;
            let header_rect = Rect::from_min_size(
                tabs.left_bottom(),
                Vec2::new(panel_rect.width(), tk.episodes_header_h),
            );
            if multi_season {
                let back_hit = Rect::from_min_size(
                    header_rect.min,
                    Vec2::new(tk.px(68.0), header_rect.height()),
                );
                let title_hit = Rect::from_min_max(
                    Pos2::new(back_hit.right(), header_rect.top()),
                    header_rect.max,
                );
                let back_resp = accessible_button(
                    ui,
                    back_hit,
                    Id::unique("cinema_episodes_back_btn"),
                    "Close episodes",
                    tk,
                );
                let header_resp = accessible_button(
                    ui,
                    title_hit,
                    Id::unique("cinema_episodes_header_btn"),
                    if state.season_picker_open {
                        &series.series_title
                    } else {
                        "Switch season"
                    },
                    tk,
                );
                if back_resp.hovered() || header_resp.hovered() {
                    ui.painter().rect_filled(header_rect, tk.panel_radius, tk.hover_bg);
                }
                if back_resp.clicked() {
                    state.season_picker_open = false;
                    state.active_panel = None;
    state.panel_hover_leave_at = None;
                    state.next_preview_clicked = false;
                } else if header_resp.clicked() {
                    state.season_picker_open = !state.season_picker_open;
                }

                let arrow_center = Pos2::new(header_rect.left() + tk.px(40.0), header_rect.center().y);
                draw_icon(
                    ui.painter(),
                    arrow_center,
                    tk.px(28.0),
                    tk.px(3.0),
                    tk.text_primary,
                    CinemaIcon::Back,
                );
                let header_title = if state.season_picker_open {
                    series.series_title.clone()
                } else {
                    format!("Season {active_season_num}")
                };
                ui.painter().text(
                    Pos2::new(header_rect.left() + tk.px(78.0), header_rect.center().y),
                    Align2::LEFT_CENTER,
                    header_title,
                    FontId::proportional(tk.px(38.0)),
                    tk.text_primary,
                );
            } else {
                state.season_picker_open = false;
                ui.painter().text(
                    Pos2::new(header_rect.left() + tk.px(28.0), header_rect.center().y),
                    Align2::LEFT_CENTER,
                    &series.series_title,
                    FontId::proportional(tk.px(38.0)),
                    tk.text_primary,
                );
            }

            let content_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left(), header_rect.bottom()),
                panel_rect.max,
            );

            let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            child_ui.set_clip_rect(content_rect);
            let ep_content_h = if state.season_picker_open {
                tk.season_row_h * series.seasons.len() as f32
            } else if let Some(season) = series
                .seasons
                .iter()
                .find(|sn| sn.season_number == active_season_num)
                .or_else(|| series.seasons.first())
            {
                let mut h = 0.0;
                for ep in &season.episodes {
                    let sel = state
                        .selected_episode
                        .as_ref()
                        .map_or(ep.is_current, |id| id == &ep.id);
                    h += if sel { tk.episodes_expanded_h } else { tk.episodes_row_h };
                }
                h
            } else {
                0.0
            };
            let season_open = state.season_picker_open;
            panel_wheel_scroll(
                &mut child_ui,
                Id::unique(("cinema_episodes_wheel", active_season_num, season_open)),
                content_rect,
                ep_content_h,
                content_rect.height(),
                || {
                    ScrollArea::vertical()
                        .id_salt(("cinema_episodes_scroll", active_season_num, season_open))
                        .max_height(content_rect.height())
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .auto_shrink([false, false])
                },
                |ui| {
                    if state.season_picker_open {
                        for season in &series.seasons {
                            let (row_rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), tk.season_row_h),
                                Sense::click(),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    &season.title,
                                )
                            });
                            let is_sel = season.season_number == active_season_num;
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(row_rect, tk.panel_radius, hover_bg);
                            }
                            if is_sel {
                                ui.painter().rect_stroke(
                                    row_rect.shrink(tk.px(2.0)),
                                    tk.panel_radius,
                                    Stroke::new(tk.px(2.5), tk.outline_white),
                                    StrokeKind::Inside,
                                );
                                draw_icon(
                                    ui.painter(),
                                    Pos2::new(row_rect.left() + tk.px(38.0), row_rect.center().y),
                                    tk.px(26.0),
                                    tk.px(3.0),
                                    tk.text_primary,
                                    CinemaIcon::Check,
                                );
                            }
                            ui.painter().text(
                                Pos2::new(row_rect.left() + tk.px(78.0), row_rect.center().y),
                                Align2::LEFT_CENTER,
                                &season.title,
                                FontId::proportional(tk.px(28.0)),
                                if is_sel { tk.text_primary } else { tk.text_secondary },
                            );
                            if resp.clicked() {
                                state.selected_season = Some(season.season_number);
                                state.season_picker_open = false;
                            }
                        }
                    } else if let Some(season) = series
                        .seasons
                        .iter()
                        .find(|s| s.season_number == active_season_num)
                        .or_else(|| series.seasons.first())
                    {
                        for ep in &season.episodes {
                            let unavailable = !ep.is_available && !ep.is_current;
                            let selected = state.selected_episode.as_ref().map_or(ep.is_current, |id| id == &ep.id);
                            let row_h = if selected {
                                tk.episodes_expanded_h
                            } else {
                                tk.episodes_row_h
                            };
                            let (row_rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_h),
                                if unavailable { Sense::hover() } else { Sense::click() },
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    !unavailable,
                                    format!("Episode {}: {}", ep.number, ep.title),
                                )
                            });

                            if selected && state.scroll_current_ep_into_view {
                                resp.scroll_to_me(Some(Align::Center));
                                state.scroll_current_ep_into_view = false;
                            }

                            if !ui.is_rect_visible(row_rect) {
                                continue;
                            }
                            if !unavailable && resp.hovered() && !selected {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if selected {
                                if let Some(url) = ep.thumbnail_url.as_deref().filter(|u| u.starts_with('/')) {
                                    crate::media_pages::request_still_fetch(ui, url);
                                }
                                ui.painter().rect_filled(row_rect, tk.panel_radius, fade_color(tk.body_bg, anim));
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        Pos2::new(row_rect.left(), row_rect.top()),
                                        Vec2::new(tk.px(4.0), row_rect.height()),
                                    ),
                                    0.0,
                                    fade_color(tk.accent, anim),
                                );

                                let title_y = row_rect.top() + tk.px(34.0);
                                ui.painter().text(
                                    Pos2::new(row_rect.left() + tk.px(28.0), title_y),
                                    Align2::LEFT_CENTER,
                                    format!("{}   {}", ep.number, ep.title),
                                    FontId::proportional(tk.px(26.0)),
                                    fg,
                                );

                                let thumb_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.left() + tk.px(28.0), row_rect.top() + tk.px(74.0)),
                                    Vec2::new(tk.episodes_thumb_w, tk.episodes_thumb_h),
                                );
                                ui.painter().rect_filled(
                                    thumb_rect,
                                    CornerRadius::ZERO,
                                    fade_color(Color32::from_rgb(0x22, 0x22, 0x22), anim),
                                );
                                if let Some(tex_id) = controller.visible_artwork(ui, thumb_rect, ep) {
                                    let manager = ui.ctx().tex_manager();
                                    let uv = manager.read().meta(tex_id).map(|meta| {
                                        let [w, h] = meta.size;
                                        super::next_ep::cover_uv(thumb_rect, Vec2::new(w as f32, h as f32))
                                    }).unwrap_or(Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)));
                                    ui.painter().image(tex_id, thumb_rect, uv, fade_color(Color32::WHITE, anim));
                                }
                                if ep.is_current {
                                    let label_galley = ui.painter().layout_no_wrap(
                                        "Now Playing".to_string(),
                                        FontId::proportional(tk.px(20.0)),
                                        fg,
                                    );
                                    let eq_total_w = tk.px(22.0);
                                    let gap = tk.px(10.0);
                                    let total_w = eq_total_w + gap + label_galley.size().x;
                                    let start_x = thumb_rect.center().x - total_w * 0.5;
                                    let badge = Rect::from_center_size(thumb_rect.center(),
                                        Vec2::new(total_w + tk.px(26.), label_galley.size().y + tk.px(16.)));
                                    ui.painter().rect_filled(badge, badge.height() * 0.5,
                                        fade_color(Color32::from_black_alpha(185), anim));
                                    let eq_center = Pos2::new(start_x + eq_total_w * 0.5, thumb_rect.center().y);
                                    draw_now_playing_bars(
                                        ui.painter(),
                                        &mut eq_peaks,
                                        eq_center,
                                        tk,
                                        audio_peak,
                                        audio_active,
                                        prefers_reduced,
                                        anim,
                                    );
                                    if controller.playing && !controller.muted && !prefers_reduced {
                                        ctx.request_repaint_after(Duration::from_millis(33));
                                    }
                                    ui.painter().galley(
                                        Pos2::new(
                                            start_x + eq_total_w + gap,
                                            thumb_rect.center().y - label_galley.size().y * 0.5,
                                        ),
                                        label_galley,
                                        fg,
                                    );
                                } else {
                                    let center = thumb_rect.center();
                                    let size = tk.px(56.0);
                                    ui.painter().circle_filled(center, size * 0.5, fade_color(Color32::BLACK, anim));
                                    draw_icon(ui.painter(), center, tk.px(30.0), tk.px(2.0), fg, CinemaIcon::Play);
                                    if accessible_button(ui, Rect::from_center_size(center, Vec2::splat(size)),
                                        resp.id.with("play"), &format!("Play episode {}", ep.number), tk).clicked() {
                                        begin_panel_close(state);
                                        controller.play_item(&ep.id);
                                    }
                                }

                                let desc_left = thumb_rect.right() + tk.px(24.0);
                                let desc_w = (row_rect.right() - tk.px(28.0) - desc_left).max(tk.px(80.0));
                                if !ep.description.trim().is_empty() {
                                    let mut job = egui::text::LayoutJob::simple(
                                        ep.description.clone(), FontId::proportional(tk.px(22.)), fg2, desc_w);
                                    job.wrap.max_rows = (thumb_rect.height() / tk.px(27.)).max(1.) as usize;
                                    let galley = ui.painter().layout_job(job);
                                    ui.painter().galley(
                                        Pos2::new(desc_left, thumb_rect.top()),
                                        galley,
                                        fg2,
                                    );
                                }
                            } else {
                                if resp.hovered() && !unavailable {
                                    ui.painter().rect_filled(row_rect, tk.panel_radius, hover_bg);
                                }
                                let center = row_rect.center().y;
                                let left = row_rect.left() + tk.px(28.0);
                                let color = if unavailable { fg2.gamma_multiply(0.55) } else { fg };
                                let width = (row_rect.width() - tk.px(88.) - tk.episodes_progress_w.max(tk.px(190.))).max(1.);
                                let mut job = egui::text::LayoutJob::simple(
                                    format!("{}   {}", ep.number, ep.title), FontId::proportional(tk.px(26.)), color, width);
                                job.wrap.max_rows = 1;
                                let title = ui.painter().layout_job(job);
                                ui.painter().galley(Pos2::new(left, center - title.size().y * 0.5), title, color);
                                if unavailable {
                                    ui.painter().text(Pos2::new(row_rect.right() - tk.px(28.), center),
                                        Align2::RIGHT_CENTER, "Unavailable", FontId::proportional(tk.px(18.)), color);
                                    continue;
                                }

                                let prog_rect = Rect::from_min_size(
                                    Pos2::new(
                                        row_rect.right() - tk.px(28.0) - tk.episodes_progress_w,
                                        row_rect.center().y - tk.episodes_progress_h * 0.5,
                                    ),
                                    Vec2::new(tk.episodes_progress_w, tk.episodes_progress_h),
                                );
                                ui.painter().rect_filled(prog_rect, 0.0, fade_color(tk.track_bg, anim));
                                if ep.watched_fraction > 0.0 {
                                    let fill_w = prog_rect.width() * ep.watched_fraction.clamp(0.0, 1.0);
                                    let fill_rect = Rect::from_min_size(
                                        prog_rect.min,
                                        Vec2::new(fill_w, prog_rect.height()),
                                    );
                                    ui.painter().rect_filled(fill_rect, 0.0, fade_color(tk.accent, anim));
                                }

                                if resp.clicked() {
                                    state.selected_episode = Some(ep.id.clone());
                                    state.scroll_current_ep_into_view = true;
                                }
                            }
                        }
                    }
                });
            state.eq_peaks = eq_peaks;
            paint_panel_fade(ui, panel_rect, tk, anim);
        });

    panel_rect
}

fn paint_panel_fade(ui: &Ui, panel_rect: Rect, tk: &CinemaTokens, anim: f32) {
    let fade_h = tk.px(36.0);
    let fade_rect = Rect::from_min_max(
        Pos2::new(panel_rect.left(), panel_rect.bottom() - fade_h),
        panel_rect.max,
    );
    let mut mesh = egui::Mesh::default();
    let top_col = Color32::from_rgba_unmultiplied(0x26, 0x26, 0x26, 0);
    let bot_col = fade_color(tk.panel_bg, anim);
    let i0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(fade_rect.left_top(), top_col);
    mesh.colored_vertex(fade_rect.right_top(), top_col);
    mesh.colored_vertex(fade_rect.right_bottom(), bot_col);
    mesh.colored_vertex(fade_rect.left_bottom(), bot_col);
    mesh.add_triangle(i0, i0 + 1, i0 + 2);
    mesh.add_triangle(i0, i0 + 2, i0 + 3);
    ui.painter().add(Shape::mesh(mesh));
}

fn lang_full_name(code: &str) -> String {
    match code.trim().to_ascii_lowercase().as_str() {
        "en" | "eng" => "English".to_string(),
        "hi" | "hin" => "Hindi".to_string(),
        "es" | "spa" => "Spanish".to_string(),
        "fr" | "fre" | "fra" => "French".to_string(),
        "de" | "ger" | "deu" => "German".to_string(),
        "ja" | "jpn" => "Japanese".to_string(),
        "ko" | "kor" => "Korean".to_string(),
        "it" | "ita" => "Italian".to_string(),
        "pt" | "por" => "Portuguese".to_string(),
        "ar" | "ara" => "Arabic".to_string(),
        "zh" | "chi" | "zho" => "Chinese".to_string(),
        "ru" | "rus" => "Russian".to_string(),
        "tr" | "tur" => "Turkish".to_string(),
        "pl" | "pol" => "Polish".to_string(),
        "nl" | "dut" | "nld" => "Dutch".to_string(),
        "sv" | "swe" => "Swedish".to_string(),
        "da" | "dan" => "Danish".to_string(),
        "cs" | "cze" | "ces" => "Czech".to_string(),
        "hr" | "hrv" => "Croatian".to_string(),
        other if !other.is_empty() => other.to_uppercase(),
        _ => String::new(),
    }
}

fn track_display_name(tr: &PlayerTrack) -> String {
    let lang = tr
        .language
        .as_deref()
        .map(lang_full_name)
        .filter(|s| !s.is_empty());
    let title = tr
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let base = match (lang, title) {
        (Some(l), Some(t)) => {
            if t.to_ascii_lowercase().contains(&l.to_ascii_lowercase()) {
                t
            } else {
                format!("{l} ({t})")
            }
        }
        (Some(l), None) => l,
        (None, Some(t)) => t,
        (None, None) => format!("Track {}", tr.id),
    };
    if let Some(ch) = tr.channels.as_deref().filter(|s| !s.is_empty()) {
        format!("{base} · {ch}")
    } else {
        base
    }
}

fn is_preferred_lang(tr: &PlayerTrack, pref: &str) -> bool {
    let p = pref.trim().to_ascii_lowercase();
    if p.is_empty() || p == "off" || p == "auto" {
        return false;
    }
    tr.language
        .as_deref()
        .is_some_and(|l| l.to_ascii_lowercase().starts_with(&p))
}

pub fn render_audio_subtitles_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    anchor_right_x: f32,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
    anim: f32,
) -> Rect {
    let panel_w = tk.tracks_w.min(win_rect.width() - tk.px(32.0));
    let panel_h = tk.tracks_h.min(win_rect.height() - tk.panel_bottom_anchor - tk.px(16.0)).max(tk.px(240.0));
    let left = (anchor_right_x - panel_w * 0.5)
        .clamp(win_rect.left() + tk.px(16.0), (win_rect.right() - panel_w - tk.px(16.0)).max(win_rect.left()));
    let base_rect = Rect::from_min_size(
        Pos2::new(left, win_rect.bottom() - tk.panel_bottom_anchor - panel_h),
        Vec2::new(panel_w, panel_h),
    );
    let panel_rect = panel_rect_with_anim(base_rect, anim, tk);

    let pref_audio = controller.ui_state().preferred_audio_lang.clone();
    let pref_sub = controller.ui_state().preferred_sub_lang.clone();
    let audio_tracks = controller.audio_tracks.clone();
    let sub_tracks = controller.subtitle_tracks.clone();
    let active_audio = controller.active_audio;
    let active_sub = controller.active_subtitle;

    egui::Area::new(Id::unique("cinema_panel_audio_subs"))
        .fade_in(false)
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            apply_dark_scrollbar_style(ui, tk);
            let fg = fade_color(tk.text_primary, anim);
            let fg2 = fade_color(tk.text_secondary, anim);
            let hov = fade_color(tk.hover_bg, anim);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, fade_color(tk.panel_bg, anim));

            let audio_w = tk.tracks_audio_col_w.min(panel_rect.width() * 0.52);
            let sub_w = panel_rect.width() - audio_w;
            let pad_top = tk.px(28.0);
            let header_h = tk.px(56.0);

            ui.painter().text(
                Pos2::new(panel_rect.left() + tk.px(34.0), panel_rect.top() + pad_top),
                Align2::LEFT_TOP,
                crate::tr("Audio"),
                FontId::proportional(tk.px(34.0)),
                fg,
            );
            ui.painter().text(
                Pos2::new(panel_rect.left() + audio_w + tk.px(28.0), panel_rect.top() + pad_top),
                Align2::LEFT_TOP,
                crate::tr("Subtitles"),
                FontId::proportional(tk.px(34.0)),
                fg,
            );
            let close_rect = Rect::from_min_size(
                Pos2::new(panel_rect.right() - tk.px(56.0), panel_rect.top() + tk.px(16.0)),
                Vec2::splat(tk.px(40.0)),
            );
            let close_resp = accessible_button(ui, close_rect, Id::unique("cinema_as_close"), "Close audio and subtitles", tk);
            draw_icon(ui.painter(), close_rect.center(), tk.px(24.0), tk.px(3.0), fg2, CinemaIcon::Close);
            if close_resp.clicked() {
                begin_panel_close(state);
            }

            let cols_top = panel_rect.top() + pad_top + header_h;
            let audio_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left(), cols_top),
                Pos2::new(panel_rect.left() + audio_w - tk.px(4.0), panel_rect.bottom()),
            );
            let sub_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left() + audio_w + tk.px(4.0), cols_top),
                Pos2::new(panel_rect.left() + audio_w + sub_w, panel_rect.bottom()),
            );
            let audio_row_w = (audio_rect.width() - tk.px(14.0)).max(80.0);
            let sub_row_w = (sub_rect.width() - tk.px(14.0)).max(80.0);

            ui.painter().line_segment(
                [
                    Pos2::new(panel_rect.left() + audio_w, cols_top),
                    Pos2::new(panel_rect.left() + audio_w, panel_rect.bottom() - tk.px(16.0)),
                ],
                Stroke::new(1.0, tk.divider),
            );

            let mut audio_ui = ui.new_child(egui::UiBuilder::new().max_rect(audio_rect));
            audio_ui.set_clip_rect(audio_rect);
            apply_dark_scrollbar_style(&mut audio_ui, tk);
            panel_wheel_scroll(
                &mut audio_ui,
                Id::unique("cinema_audio_wheel"),
                audio_rect,
                tk.tracks_row_h * audio_tracks.len() as f32,
                audio_rect.height(),
                || {
                    ScrollArea::vertical()
                        .id_salt("cinema_audio_col_scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .auto_shrink([false, false])
                        .max_height(audio_rect.height())
                },
                |ui| {
                    let mut pref_list = Vec::new();
                    let mut rest_list = Vec::new();
                    for tr in &audio_tracks {
                        if is_preferred_lang(tr, &pref_audio) {
                            pref_list.push(tr);
                        } else {
                            rest_list.push(tr);
                        }
                    }
                    let has_split = !pref_list.is_empty() && !rest_list.is_empty();
                    for (idx, tr) in pref_list.iter().chain(rest_list.iter()).enumerate() {
                        if has_split && idx == pref_list.len() {
                            let (div_r, _) = ui.allocate_exact_size(Vec2::new(audio_row_w, tk.px(8.0)), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    Pos2::new(div_r.left() + tk.px(34.0), div_r.center().y),
                                    Pos2::new(div_r.right() - tk.px(12.0), div_r.center().y),
                                ],
                                Stroke::new(1.0, tk.divider),
                            );
                        }
                        let (row_r, resp) = ui.allocate_exact_size(Vec2::new(audio_row_w, tk.tracks_row_h), Sense::click());
                        let label = track_display_name(tr);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                        let selected = Some(tr.id) == active_audio;
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(row_r, tk.panel_radius, hov);
                        }
                        if selected {
                            ui.painter().rect_filled(
                                Rect::from_min_size(row_r.min, Vec2::new(tk.px(4.0), row_r.height())),
                                0.0,
                                fade_color(tk.accent, anim),
                            );
                            draw_icon(
                                ui.painter(),
                                Pos2::new(row_r.left() + tk.px(44.0), row_r.center().y),
                                tk.px(24.0),
                                tk.px(3.0),
                                fg,
                                CinemaIcon::Check,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(row_r.left() + tk.px(78.0), row_r.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(tk.px(26.0)),
                            if selected { fg } else { fg2 },
                        );
                        if resp.clicked() {
                            controller.set_audio(tr.id);
                        }
                    }
                });

            let mut sub_ui = ui.new_child(egui::UiBuilder::new().max_rect(sub_rect));
            sub_ui.set_clip_rect(sub_rect);
            apply_dark_scrollbar_style(&mut sub_ui, tk);
            panel_wheel_scroll(
                &mut sub_ui,
                Id::unique("cinema_sub_wheel"),
                sub_rect,
                tk.tracks_row_h * (sub_tracks.len() + 1) as f32,
                sub_rect.height(),
                || {
                    ScrollArea::vertical()
                        .id_salt("cinema_sub_col_scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .auto_shrink([false, false])
                        .max_height(sub_rect.height())
                },
                |ui| {
                    let (off_r, off_resp) = ui.allocate_exact_size(Vec2::new(sub_row_w, tk.tracks_row_h), Sense::click());
                    off_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Subtitles Off"));
                    let off_sel = active_sub.is_none();
                    if off_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(off_r, tk.panel_radius, hov);
                    }
                    if off_sel {
                        ui.painter().rect_filled(
                            Rect::from_min_size(off_r.min, Vec2::new(tk.px(4.0), off_r.height())),
                            0.0,
                            fade_color(tk.accent, anim),
                        );
                        draw_icon(
                            ui.painter(),
                            Pos2::new(off_r.left() + tk.px(38.0), off_r.center().y),
                            tk.px(24.0),
                            tk.px(3.0),
                            fg,
                            CinemaIcon::Check,
                        );
                    }
                    ui.painter().text(
                        Pos2::new(off_r.left() + tk.px(72.0), off_r.center().y),
                        Align2::LEFT_CENTER,
                        "Off",
                        FontId::proportional(tk.px(26.0)),
                        if off_sel { fg } else { fg2 },
                    );
                    if off_resp.clicked() {
                        controller.set_subtitle(None);
                    }

                    let mut pref_list = Vec::new();
                    let mut rest_list = Vec::new();
                    for tr in &sub_tracks {
                        if is_preferred_lang(tr, &pref_sub) {
                            pref_list.push(tr);
                        } else {
                            rest_list.push(tr);
                        }
                    }
                    let has_split = !pref_list.is_empty() && !rest_list.is_empty();
                    for (idx, tr) in pref_list.iter().chain(rest_list.iter()).enumerate() {
                        if has_split && idx == pref_list.len() {
                            let (div_r, _) = ui.allocate_exact_size(Vec2::new(sub_row_w, tk.px(8.0)), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    Pos2::new(div_r.left() + tk.px(28.0), div_r.center().y),
                                    Pos2::new(div_r.right() - tk.px(12.0), div_r.center().y),
                                ],
                                Stroke::new(1.0, tk.divider),
                            );
                        }
                        let (row_r, resp) = ui.allocate_exact_size(Vec2::new(sub_row_w, tk.tracks_row_h), Sense::click());
                        let label = track_display_name(tr);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                        let selected = Some(tr.id) == active_sub;
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(row_r, tk.panel_radius, hov);
                        }
                        if selected {
                            ui.painter().rect_filled(
                                Rect::from_min_size(row_r.min, Vec2::new(tk.px(4.0), row_r.height())),
                                0.0,
                                fade_color(tk.accent, anim),
                            );
                            draw_icon(
                                ui.painter(),
                                Pos2::new(row_r.left() + tk.px(38.0), row_r.center().y),
                                tk.px(24.0),
                                tk.px(3.0),
                                fg,
                                CinemaIcon::Check,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(row_r.left() + tk.px(72.0), row_r.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(tk.px(26.0)),
                            if selected { fg } else { fg2 },
                        );
                        if resp.clicked() {
                            controller.set_subtitle(Some(tr.id));
                        }
                    }
                });

            paint_panel_fade(ui, panel_rect, tk, anim);
        });

    panel_rect
}

#[cfg(test)]
use crate::media_stats::stats_buffer_ahead;

#[test]
fn stats_buffer_ahead_stops_at_packet_gaps() {
    let mut snapshot = valor_player::PlayerSnapshot {
        position_secs: 100.0,
        ram_ranges: vec![(95.0, 129.1)],
        disk_ranges: vec![(100.5, 220.0), (300.0, 500.0)],
        range_stats: Some(Default::default()),
        ..Default::default()
    };
    assert_eq!(stats_buffer_ahead(&snapshot), 120.);
    assert_eq!(crate::media_stats::buffer_times(&snapshot).1, 325.);
    assert_eq!(crate::media_stats::buffer_times(&snapshot).2, 5.);
    snapshot.position_secs = 230.0;
    snapshot.ram_ranges.push((130.5, 140.0));
    assert_eq!(stats_buffer_ahead(&snapshot), 0.0);
}

pub fn render_stats_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    anchor_rect: Rect,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
    anim: f32,
) -> Rect {
    let panel_w = tk.px(500.0).min(win_rect.width() - tk.px(32.0));
    let max_h = (win_rect.height() - (anchor_rect.bottom() - win_rect.top()) - tk.px(110.0)).max(tk.px(280.0));
    let panel_h = tk.px(590.0).min(max_h);
    let left = (anchor_rect.right() - panel_w)
        .clamp(win_rect.left() + tk.px(16.0), (win_rect.right() - panel_w - tk.px(16.0)).max(win_rect.left()));
    let top = (anchor_rect.bottom() + tk.px(14.0))
        .min((win_rect.bottom() - panel_h - tk.px(16.0)).max(win_rect.top() + tk.px(12.0)));
    let base_rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(panel_w, panel_h));
    let slide = if anim < 0.999 { (1.0 - anim) * tk.px(14.0) } else { 0.0 };
    let panel_rect = base_rect.translate(Vec2::new(0.0, -slide));

    let snapshot = controller.snapshot();
    let meta = controller.ui_state().stats_meta.as_ref();

    let short_codec = |raw: &str| -> String {
        let l = raw.to_ascii_lowercase();
        if l.contains("hevc") || l.contains("h.265") || l.contains("h265") || l.contains("x265") {
            "HEVC".into()
        } else if l.contains("avc") || l.contains("h.264") || l.contains("h264") || l.contains("x264") {
            "H.264".into()
        } else if l.contains("av1") || l.contains("av01") {
            "AV1".into()
        } else if l.contains("vp9") {
            "VP9".into()
        } else if l.contains("eac3") || l.contains("ec-3") {
            "EAC3".into()
        } else if l.contains("ac3") {
            "AC3".into()
        } else if l.contains("truehd") {
            "TrueHD".into()
        } else if l.contains("opus") {
            "Opus".into()
        } else if l.contains("aac") {
            "AAC".into()
        } else {
            raw.split('(').next().unwrap_or(raw).trim().to_ascii_uppercase()
        }
    };

    let mut download_clicked = false;
    let download = controller.ui_state();
    let can_save = crate::media_stats::can_download(snapshot);
    egui::Area::new(Id::unique("cinema_panel_stats"))
        .fade_in(false)
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            apply_dark_scrollbar_style(ui, tk);
            let fg = fade_color(tk.text_primary, anim);
            let fg2 = fade_color(tk.text_secondary, anim);
            let accent = fade_color(tk.accent, anim);
            let div = fade_color(tk.divider, anim);
            let hov = fade_color(tk.hover_bg, anim);

            ui.painter().rect_filled(panel_rect, tk.panel_radius, fade_color(tk.panel_bg, anim));

            let pad_x = tk.px(32.0);
            let pad_top = tk.px(26.0);
            ui.painter().text(
                Pos2::new(panel_rect.left() + pad_x, panel_rect.top() + pad_top),
                Align2::LEFT_TOP,
                "Stream Stats",
                FontId::proportional(tk.px(34.0)),
                fg,
            );
            let close_rect = Rect::from_min_size(
                Pos2::new(panel_rect.right() - tk.px(54.0), panel_rect.top() + tk.px(16.0)),
                Vec2::splat(tk.px(40.0)),
            );
            let close_resp = accessible_button(ui, close_rect, Id::unique("cinema_stats_close"), "Close stream stats", tk);
            draw_icon(
                ui.painter(),
                close_rect.center(),
                tk.px(22.0),
                tk.px(2.8),
                if close_resp.hovered() { fg } else { fg2 },
                CinemaIcon::Close,
            );
            if close_resp.clicked() {
                begin_panel_close(state);
            }

            let mut body_top = panel_rect.top() + pad_top + tk.px(54.0);
            if let Some(url) = meta.filter(|m| m.url.is_remote && !m.original_url.is_empty()).map(|m| m.original_url.as_str())
                .or_else(|| snapshot.path.as_deref().filter(|p| valor_player::is_network_source(p)).and_then(|p| p.to_str())) {
                let offset = if can_save || download.downloading { 100. } else { 50. };
                let rect = close_rect.translate(egui::vec2(-tk.px(offset), 0.));
                let resp = accessible_button(ui, rect, Id::unique("cinema_stats_copy"), "Copy URL", tk).on_hover_text("Copy original URL");
                crate::skins::vlc::icons::draw_svg_icon(ui.painter(), rect.center(), tk.px(25.), if resp.hovered() { fg } else { fg2 }, "link");
                if resp.clicked() { ui.ctx().copy_text(url.to_owned()); }
            }
            if can_save || download.downloading {
                let rect = close_rect.translate(egui::vec2(-tk.px(50.), 0.));
                let busy = download.downloading;
                let label = if !busy { crate::tr("Download") } else if download.download_is_resumable { "Pause download" } else { "Cancel download" };
                let resp = accessible_button(ui, rect, Id::unique("stats_download"), label, tk).on_hover_text(label);
                download_clicked = resp.clicked();
                if resp.hovered() { ui.painter().circle_filled(rect.center(), rect.width()/2., hov); }
                let color = if resp.hovered() { fg } else { fg2 };
                if !busy {
                    crate::icons::paint_asset(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(tk.px(25.))), "settings.download", color);
                } else if download.download_is_resumable {
                    draw_icon(ui.painter(), rect.center(), tk.px(22.), tk.px(2.8), color, CinemaIcon::Pause);
                } else {
                    ui.painter().rect_filled(Rect::from_center_size(rect.center(), Vec2::splat(tk.px(16.))), 2, color);
                }
                let status = &download.download_message;
                if !status.is_empty() {
                    let text_rect = Rect::from_min_max(Pos2::new(panel_rect.left()+pad_x,body_top), Pos2::new(panel_rect.right()-pad_x,body_top+tk.px(30.)));
                    let font = FontId::proportional(tk.px(18.));
                    let text = crate::ui_helpers::truncate_text_exact(ui.painter(),status,font.clone(),text_rect.width().max(0.));
                    ui.painter().text(text_rect.left_center(), Align2::LEFT_CENTER, text, font, fg2);
                    ui.interact(text_rect, Id::unique("stats_download_status"), Sense::hover()).on_hover_text(status);
                    body_top = text_rect.bottom() + tk.px(10.);
                }
            }
            let body_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left() + pad_x, body_top),
                Pos2::new(panel_rect.right() - tk.px(4.), panel_rect.bottom() - tk.px(8.)),
            );
            let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
            body_ui.set_clip_rect(body_rect);
            apply_dark_scrollbar_style(&mut body_ui, tk);

            let height_id = body_ui.scope_id().with("stats_content_height");
            let content_h = ctx.data(|d| d.get_temp::<f32>(height_id)).unwrap_or_default();
            let output = panel_wheel_scroll(
                &mut body_ui,
                height_id.with("offset"),
                body_rect,
                content_h,
                body_rect.height(),
                || ScrollArea::vertical()
                        .id_salt("cinema_stats_scroll")
                        .scroll_source(egui::scroll_area::ScrollSource { mouse_wheel: false, ..Default::default() })
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .auto_shrink([false, false])
                        .max_height(body_rect.height()),
                |ui| {
                    let row_w = ui.available_width().min(body_rect.width() - tk.px(18.)).max(1.);
                    let row_h = tk.px(38.0);
                    let font = FontId::proportional(tk.px(21.0));
                    let head_font = FontId::proportional(tk.px(16.5));

                    let heading = |ui: &mut Ui, title: &str, top_gap: f32| {
                        if top_gap > 0.0 {
                            ui.add_space(top_gap);
                            let (dr, _) = ui.allocate_exact_size(Vec2::new(row_w, tk.px(10.0)), Sense::hover());
                            ui.painter().line_segment(
                                [Pos2::new(dr.left(), dr.center().y), Pos2::new(dr.right(), dr.center().y)],
                                Stroke::new(1.0, div),
                            );
                            ui.add_space(tk.px(4.0));
                        }
                        let (hr, _) = ui.allocate_exact_size(Vec2::new(row_w, tk.px(24.0)), Sense::hover());
                        ui.painter().rect_filled(
                            Rect::from_min_size(Pos2::new(hr.left(), hr.center().y - tk.px(6.0)), Vec2::new(tk.px(3.0), tk.px(12.0))),
                            0.0,
                            accent,
                        );
                        ui.painter().text(
                            Pos2::new(hr.left() + tk.px(10.0), hr.center().y),
                            Align2::LEFT_CENTER,
                            title,
                            head_font.clone(),
                            fg2,
                        );
                    };

                    let kv = |ui: &mut Ui, k: &str, v: String, col: Option<Color32>| {
                        let (rr, resp) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::hover());
                        if resp.hovered() {
                            ui.painter().rect_filled(rr.expand2(Vec2::new(tk.px(6.0), 0.0)), tk.panel_radius, hov);
                        }
                        ui.painter().text(
                            Pos2::new(rr.left(), rr.center().y),
                            Align2::LEFT_CENTER,
                            k,
                            font.clone(),
                            fg2,
                        );
                        let max_vw = (row_w * 0.62).max(80.0);
                        let txt = crate::ui_helpers::truncate_text_exact(ui.painter(), &v, font.clone(), max_vw);
                        ui.painter().text(
                            Pos2::new(rr.right(), rr.center().y),
                            Align2::RIGHT_CENTER,
                            txt,
                            font.clone(),
                            col.map(|c| fade_color(c, anim)).unwrap_or(fg),
                        );
                    };

                    heading(ui, "Video & Quality", 0.0);
                    let res = if snapshot.video_width > 0 && snapshot.video_height > 0 {
                        format!("{} × {}", snapshot.video_width, snapshot.video_height)
                    } else if !snapshot.active_quality.is_empty() {
                        snapshot.active_quality.clone()
                    } else {
                        "—".into()
                    };
                    kv(ui, "Resolution", res, None);
                    kv(
                        ui,
                        "Frame rate",
                        if snapshot.video_fps > 0.0 { format!("{:.3} fps", snapshot.video_fps) } else { "—".into() },
                        None,
                    );
                    let mut flags = Vec::new();
                    if let Some(c) = snapshot.video_codec.as_deref().filter(|s| !s.is_empty()) {
                        flags.push(short_codec(c));
                    }
                    if snapshot.is_dolby_vision {
                        flags.push("DV".into());
                    }
                    if snapshot.is_hdr {
                        flags.push("HDR".into());
                    } else if snapshot.is_10bit {
                        flags.push("10-bit".into());
                    }
                    if let Some(hw) = snapshot.hwdec_current.as_deref().filter(|s| !s.is_empty() && *s != "no") {
                        let short_hw = if hw.to_ascii_lowercase().contains("videotoolbox") {
                            "VT"
                        } else if hw.to_ascii_lowercase().contains("vaapi") {
                            "VAAPI"
                        } else if hw.to_ascii_lowercase().contains("nvdec") {
                            "NVDEC"
                        } else if hw.to_ascii_lowercase().contains("d3d11") {
                            "D3D11"
                        } else {
                            hw
                        };
                        flags.push(short_hw.to_owned());
                    }
                    kv(ui, "Format", if flags.is_empty() { "—".into() } else { flags.join(" · ") }, None);
                    let audio = snapshot
                        .tracks
                        .iter()
                        .find(|t| t.kind == "audio" && t.selected)
                        .map(|t| {
                            let mut parts = Vec::new();
                            if let Some(l) = t.language.as_deref().filter(|s| !s.is_empty()) {
                                parts.push(l.to_ascii_uppercase());
                            }
                            if let Some(c) = t.codec.as_deref().filter(|s| !s.is_empty()) {
                                parts.push(short_codec(c));
                            }
                            if let Some(ch) = t.channels.as_deref().filter(|s| !s.is_empty()) {
                                parts.push(ch.to_owned());
                            }
                            if parts.is_empty() {
                                t.title.clone().unwrap_or_else(|| format!("Track {}", t.id))
                            } else {
                                parts.join(" · ")
                            }
                        })
                        .unwrap_or_else(|| "—".into());
                    kv(ui, crate::tr("Audio"), audio, None);
                    let size_bytes = snapshot.file_size_bytes.max(meta.map_or(0, |m| m.file_size_bytes));
                    if size_bytes > 0 {
                        kv(ui, "File size", crate::media_stats::fmt_bytes(size_bytes), None);
                    }

                    heading(ui, "Network & Buffer", tk.px(8.0));
                    let (used, rate) = crate::media_stats::transfer_labels(snapshot);
                    kv(ui, "Bandwidth used", used, None);
                    kv(
                        ui,
                        "Download speed",
                        rate,
                        snapshot.remote_starving.then_some(Color32::from_rgb(255, 130, 120)),
                    );
                    if let Some((active, limit)) = snapshot.zip_connections {
                        kv(ui, "Connections", format!("{active} / {limit}"), None);
                    }
                    if let Some(stats) = snapshot.range_stats {
                        if let Some(mode) = stats.downloader {
                            kv(ui, "Downloader", mode.label().into(), None);
                        }
                        if stats.media_bytes_per_second > 0 {
                            kv(ui, "Media average", format!("{}/s", crate::media_stats::fmt_bytes(stats.media_bytes_per_second)), None);
                        }
                        if stats.cooldown_secs > 0 {
                            kv(ui, "Retry wait", format!("{}s", stats.cooldown_secs), None);
                        }
                        kv(ui, "Contiguous cache", if stats.ready_bytes == 0 { "0 B".into() }
                            else { crate::media_stats::fmt_bytes(stats.ready_bytes) }, None);
                        kv(ui, "Range retries", stats.retries.to_string(), None);
                    }
                    let (buffered_ahead, total, back) = crate::media_stats::buffer_times(snapshot);
                    kv(
                        ui,
                        "Playhead buffer",
                        if buffered_ahead > 0.0 {
                            format!("{buffered_ahead:.1}s")
                        } else if snapshot.remote_starving {
                            "Starving".into()
                        } else {
                            "—".into()
                        },
                        snapshot.remote_starving.then_some(Color32::from_rgb(255, 130, 120)),
                    );
                    kv(ui, "Total buffer", format!("{total:.1}s"), None);
                    kv(ui, "Back buffer", format!("{back:.1}s"), None);
                    kv(ui, "Playback speed", format!("{:.2}×", snapshot.speed), None);
                    kv(
                        ui,
                        "Seeking",
                        if snapshot.seek_blocked {
                            "Sequential only".into()
                        } else if snapshot.buffered_seek.is_some() {
                            "Buffered range".into()
                        } else {
                            "Full seek".into()
                        },
                        None,
                    );

                    let url_meta = meta
                        .map(|m| m.url.clone())
                        .or_else(|| snapshot.path.as_deref().and_then(|p| p.to_str()).map(crate::media_stats::inspect_url));
                    if let Some(u) = url_meta {
                        heading(ui, if u.is_remote { "Link Info" } else { "Source" }, tk.px(8.0));
                        kv(ui, "Type", u.link_kind.clone(), None);
                        kv(ui, "Host", u.host.clone(), None);
                        if let Some(arch) = meta.and_then(|m| m.archive_info.as_deref()) {
                            kv(ui, "Archive", arch.to_owned(), None);
                        }
                        if u.is_remote {
                            let auth = if u.is_tokenized {
                                if u.token_keys.is_empty() {
                                    "Tokenized (path)".into()
                                } else {
                                    format!("Tokenized ({})", u.token_keys.join(", "))
                                }
                            } else {
                                "Direct".into()
                            };
                            kv(
                                ui,
                                "Auth",
                                auth,
                                u.is_tokenized.then_some(Color32::from_rgb(255, 206, 115)),
                            );
                            if let Some((lbl, warn)) = u.expiry_label(chrono::Utc::now().timestamp()) {
                                kv(
                                    ui,
                                    "Expiry",
                                    lbl,
                                    Some(if warn {
                                        Color32::from_rgb(255, 130, 120)
                                    } else {
                                        Color32::from_rgb(138, 224, 162)
                                    }),
                                );
                            }
                            if let Some(m) = meta.filter(|m| m.source_count > 1) {
                                kv(ui, "Sources", format!("{} saved links", m.source_count), None);
                            }
                            ui.add_space(tk.px(8.0));
                            egui::Frame::new()
                                .fill(fade_color(Color32::from_rgb(0x10, 0x10, 0x10), anim))
                                .corner_radius(tk.panel_radius)
                                .inner_margin(egui::Margin::symmetric(tk.px(12.0) as i8, tk.px(10.0) as i8))
                                .show(ui, |ui| {
                                    ui.set_width((row_w - tk.px(24.0)).max(120.0));
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&u.sanitized_url)
                                                .size(tk.px(15.0))
                                                .color(fg2),
                                        )
                                        .wrap(),
                                    );
                                });
                        }
                    }
                },
            );
            ctx.data_mut(|d| d.insert_temp(height_id, output.content_size.y));
        });

    if download_clicked {
        controller.action_mut().download_clicked = true;
    }
    panel_rect
}

pub fn render_speed_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    anchor_right_x: f32,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
    anim: f32,
) -> Rect {
    let panel_w = tk.speed_w.min(win_rect.width() - tk.px(32.0));
    let panel_h = tk.speed_h.min(win_rect.height() - tk.panel_bottom_anchor - tk.px(16.0));
    let left = (anchor_right_x - panel_w * 0.5)
        .clamp(win_rect.left() + tk.px(16.0), (win_rect.right() - panel_w - tk.px(16.0)).max(win_rect.left()));
    let base_rect = Rect::from_min_size(
        Pos2::new(left, win_rect.bottom() - tk.panel_bottom_anchor - panel_h),
        Vec2::new(panel_w, panel_h),
    );
    let panel_rect = panel_rect_with_anim(base_rect, anim, tk);

    const STOPS: [(f64, &str); 5] = [
        (0.5, "0.5x"),
        (0.75, "0.75x"),
        (1.0, "1x (Normal)"),
        (1.25, "1.25x"),
        (1.5, "1.5x"),
    ];

    egui::Area::new(Id::unique("cinema_panel_speed"))
        .fade_in(false)
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            let fg = fade_color(tk.text_primary, anim);
            let fg2 = fade_color(tk.text_secondary, anim);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, fade_color(tk.panel_bg, anim));

            ui.painter().text(
                Pos2::new(panel_rect.left() + tk.px(44.0), panel_rect.top() + tk.px(34.0)),
                Align2::LEFT_TOP,
                "Playback Speed",
                FontId::proportional(tk.px(34.0)),
                fg,
            );
            let close_rect = Rect::from_min_size(
                Pos2::new(panel_rect.right() - tk.px(56.0), panel_rect.top() + tk.px(16.0)),
                Vec2::splat(tk.px(40.0)),
            );
            let close_resp = accessible_button(ui, close_rect, Id::unique("cinema_speed_close"), "Close playback speed", tk);
            draw_icon(ui.painter(), close_rect.center(), tk.px(24.0), tk.px(3.0), fg2, CinemaIcon::Close);
            if close_resp.clicked() {
                begin_panel_close(state);
            }

            let track_left = panel_rect.left() + tk.px(96.0);
            let track_right = panel_rect.right() - tk.px(96.0);
            let track_y = panel_rect.top() + tk.px(148.0);
            ui.painter().line_segment(
                [Pos2::new(track_left, track_y), Pos2::new(track_right, track_y)],
                Stroke::new(tk.px(3.0), fade_color(tk.track_bg, anim)),
            );

            let cur_speed = controller.speed;
            let active_idx = STOPS
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (a.0 - cur_speed)
                        .abs()
                        .partial_cmp(&(b.0 - cur_speed).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
                .unwrap_or(2);

            for (i, (val, label)) in STOPS.iter().enumerate() {
                let frac = i as f32 / (STOPS.len() - 1) as f32;
                let cx = track_left + (track_right - track_left) * frac;
                let center = Pos2::new(cx, track_y);
                let hit = Rect::from_center_size(center, Vec2::splat(tk.px(88.0)));
                let resp = accessible_button(
                    ui,
                    hit,
                    Id::unique(("cinema_speed_stop", i)),
                    &format!("Playback speed {label}"),
                    tk,
                );
                let is_sel = i == active_idx;
                if is_sel {
                    let ring_r = tk.speed_active_ring_d * 0.5;
                    ui.painter().circle_stroke(
                        center,
                        ring_r,
                        Stroke::new(tk.px(4.0), fade_color(Color32::from_rgba_unmultiplied(255, 255, 255, 160), anim)),
                    );
                    ui.painter().circle_filled(center, tk.px(14.0), fg);
                } else {
                    let dot_r = if resp.hovered() {
                        tk.speed_dot_d * 0.65
                    } else {
                        tk.speed_dot_d * 0.5
                    };
                    ui.painter().circle_filled(center, dot_r, fg);
                }

                ui.painter().text(
                    Pos2::new(cx, track_y + tk.px(56.0)),
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(tk.px(24.0)),
                    if is_sel { fg } else { fg2 },
                );

                if resp.clicked() {
                    controller.set_speed(*val);
                }
            }
        });

    panel_rect
}

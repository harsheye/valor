use super::icons::{draw_icon, CinemaIcon};
use super::tokens::CinemaTokens;
use crate::player_controller::PlayerController;
use crate::series_provider::{EpisodeInfo, SeriesData};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, ScrollArea, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::time::Instant;
use valor_player::PlayerTrack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CinemaPanel {
    NextEpisode,
    Episodes,
    AudioSubtitles,
    PlaybackSpeed,
}

#[derive(Debug, Clone)]
pub struct CinemaState {
    pub active_panel: Option<CinemaPanel>,
    pub panel_pinned: bool,
    pub panel_hover_leave_at: Option<Instant>,
    pub season_picker_open: bool,
    pub selected_season: Option<u32>,
    pub scroll_current_ep_into_view: bool,
    pub volume_popup_open: bool,
    pub volume_hover_leave_at: Option<Instant>,
    pub last_mouse_move: Instant,
    pub last_pause_at: Option<Instant>,
    pub pending_click_at: Option<Instant>,
    pub dismissed_next_ep_for_item: Option<String>,
    pub dismissed_intro_for_item: Option<String>,
    pub next_ep_countdown_started: Option<(String, Instant)>,
    pub autoplay_triggered_for_item: Option<String>,
    pub is_dragging_seek: bool,
    pub seek_preview_time: Option<f64>,
    pub seek_hold: Option<(f64, Instant)>,
    pub seek_edge_anim: Option<(bool, f64, Instant)>,
    pub volume_osd_until: Option<Instant>,
    pub volume_osd_value: Option<(f64, bool)>,
    pub report_toast_until: Option<Instant>,
}

impl Default for CinemaState {
    fn default() -> Self {
        Self {
            active_panel: None,
            panel_pinned: false,
            panel_hover_leave_at: None,
            season_picker_open: false,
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
            autoplay_triggered_for_item: None,
            is_dragging_seek: false,
            seek_preview_time: None,
            seek_hold: None,
            seek_edge_anim: None,
            volume_osd_until: None,
            volume_osd_value: None,
            report_toast_until: None,
        }
    }
}

pub fn apply_dark_scrollbar_style(ui: &mut Ui, tk: &CinemaTokens) {
    let style = ui.style_mut();
    style.spacing.scroll.floating = false;
    style.spacing.scroll.bar_width = (6.0 * tk.scale).max(4.0);
    style.spacing.scroll.bar_inner_margin = 2.0 * tk.scale;
    style.spacing.scroll.bar_outer_margin = 2.0 * tk.scale;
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
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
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

pub fn render_next_episode_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    next_ep: &EpisodeInfo,
    countdown_progress: f32,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
) -> Rect {
    let panel_rect = Rect::from_min_size(
        Pos2::new(
            (win_rect.right() - tk.next_ep_right - tk.next_ep_w).max(win_rect.left() + tk.px(16.0)),
            (win_rect.bottom() - tk.panel_bottom_anchor - tk.next_ep_h).max(win_rect.top() + tk.px(16.0)),
        ),
        Vec2::new(
            tk.next_ep_w.min(win_rect.width() - tk.px(32.0)),
            tk.next_ep_h.min(win_rect.height() - tk.px(132.0)),
        ),
    );

    egui::Area::new(Id::new("cinema_panel_next_ep"))
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            let p = ui.painter();
            p.rect_filled(panel_rect, tk.panel_radius, tk.panel_bg);

            let header_rect = Rect::from_min_size(
                panel_rect.min,
                Vec2::new(panel_rect.width(), tk.next_ep_header_h.min(panel_rect.height() * 0.35)),
            );
            p.text(
                Pos2::new(header_rect.left() + tk.px(28.0), header_rect.center().y),
                Align2::LEFT_CENTER,
                "Next Episode",
                FontId::proportional(tk.px(36.0)),
                tk.text_primary,
            );

            let body_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left(), header_rect.bottom()),
                panel_rect.max,
            );
            p.rect_filled(body_rect, tk.panel_radius, tk.body_bg);

            let pad = tk.px(28.0);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(body_rect.left() + pad, body_rect.center().y - tk.next_ep_thumb_h * 0.5),
                Vec2::new(tk.next_ep_thumb_w, tk.next_ep_thumb_h),
            );
            p.rect_filled(thumb_rect, CornerRadius::ZERO, Color32::from_rgb(0x22, 0x22, 0x22));
            if let Some(tex_id) = controller.ui_state().episode_thumbnails.get(&next_ep.id).copied() {
                p.image(
                    tex_id,
                    thumb_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }

            let play_center = thumb_rect.center();
            let play_r = tk.next_ep_play_d * 0.5;
            p.circle_filled(play_center, play_r, Color32::from_rgba_unmultiplied(0, 0, 0, 175));
            p.circle_stroke(
                play_center,
                play_r,
                Stroke::new(tk.px(4.0), Color32::from_rgba_unmultiplied(255, 255, 255, 90)),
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
                p.add(Shape::line(pts, Stroke::new(tk.px(5.0), tk.accent)));
            }
            draw_icon(p, play_center, tk.px(42.0), tk.px(3.0), tk.text_primary, CinemaIcon::Play);

            let text_left = thumb_rect.right() + tk.px(24.0);
            let text_w = (body_rect.right() - pad - text_left).max(tk.px(80.0));
            let title_str = format!("{}  {}", next_ep.number, next_ep.title);
            let title_galley = p.layout(
                title_str,
                FontId::proportional(tk.px(26.0)),
                tk.text_primary,
                text_w,
            );
            let title_pos = Pos2::new(text_left, thumb_rect.top() + tk.px(8.0));
            p.galley(title_pos, title_galley.clone(), tk.text_primary);

            if !next_ep.description.trim().is_empty() {
                let desc_pos = Pos2::new(text_left, title_pos.y + title_galley.size().y + tk.px(14.0));
                let desc_galley = p.layout(
                    next_ep.description.clone(),
                    FontId::proportional(tk.px(22.0)),
                    tk.text_secondary,
                    text_w,
                );
                p.galley(desc_pos, desc_galley, tk.text_secondary);
            }

            let resp = accessible_button(
                ui,
                body_rect,
                Id::new("cinema_next_ep_play_btn"),
                &format!("Play next episode: {}", next_ep.title),
                tk,
            );
            if resp.clicked() {
                let ep_id = next_ep.id.clone();
                state.active_panel = None;
                state.next_ep_countdown_started = None;
                controller.play_item(&ep_id);
            }
        });

    panel_rect
}

pub fn render_episodes_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    series: &SeriesData,
    controller: &mut PlayerController<'_>,
    state: &mut CinemaState,
) -> Rect {
    let panel_w = tk.episodes_w.min(win_rect.width());
    let panel_h = tk.episodes_h.min(win_rect.height() - tk.panel_bottom_anchor - tk.px(16.0)).max(tk.px(240.0));
    let panel_rect = Rect::from_min_size(
        Pos2::new(
            win_rect.right() - panel_w,
            win_rect.bottom() - tk.panel_bottom_anchor - panel_h,
        ),
        Vec2::new(panel_w, panel_h),
    );

    let active_season_num = state.selected_season.unwrap_or(series.current_season);
    let prefers_reduced = controller.ui_state().prefers_reduced_motion;

    egui::Area::new(Id::new("cinema_panel_episodes"))
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            apply_dark_scrollbar_style(ui, tk);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, tk.panel_bg);

            let multi_season = series.seasons.len() > 1;
            let header_rect = Rect::from_min_size(
                panel_rect.min,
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
                    Id::new("cinema_episodes_back_btn"),
                    "Close episodes",
                    tk,
                );
                let header_resp = accessible_button(
                    ui,
                    title_hit,
                    Id::new("cinema_episodes_header_btn"),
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
                    state.panel_pinned = false;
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
            ScrollArea::vertical()
                .id_salt("cinema_episodes_scroll")
                .auto_shrink([false, false])
                .show(&mut child_ui, |ui| {
                    if state.season_picker_open {
                        for season in &series.seasons {
                            let (row_rect, resp) = ui.allocate_exact_size(
                                Vec2::new(content_rect.width(), tk.season_row_h),
                                Sense::click(),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    &season.title,
                                )
                            });
                            let is_sel = season.season_number == active_season_num;
                            if resp.hovered() {
                                ui.painter().rect_filled(row_rect, tk.panel_radius, tk.hover_bg);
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
                            let row_h = if ep.is_current {
                                tk.episodes_expanded_h
                            } else {
                                tk.episodes_row_h
                            };
                            let (row_rect, resp) = ui.allocate_exact_size(
                                Vec2::new(content_rect.width(), row_h),
                                Sense::click(),
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    &format!("Episode {}: {}", ep.number, ep.title),
                                )
                            });

                            if ep.is_current && state.scroll_current_ep_into_view {
                                resp.scroll_to_me(Some(Align::Center));
                                state.scroll_current_ep_into_view = false;
                            }

                            if ep.is_current {
                                ui.painter().rect_filled(row_rect, tk.panel_radius, tk.body_bg);
                                ui.painter().rect_stroke(
                                    row_rect.shrink(tk.px(1.5)),
                                    tk.panel_radius,
                                    Stroke::new(tk.px(3.0), tk.outline_white),
                                    StrokeKind::Inside,
                                );

                                let title_y = row_rect.top() + tk.px(34.0);
                                ui.painter().text(
                                    Pos2::new(row_rect.left() + tk.px(28.0), title_y),
                                    Align2::LEFT_CENTER,
                                    format!("{}   {}", ep.number, ep.title),
                                    FontId::proportional(tk.px(26.0)),
                                    tk.text_primary,
                                );

                                let thumb_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.left() + tk.px(28.0), row_rect.top() + tk.px(74.0)),
                                    Vec2::new(tk.episodes_thumb_w, tk.episodes_thumb_h),
                                );
                                ui.painter().rect_filled(
                                    thumb_rect,
                                    CornerRadius::ZERO,
                                    Color32::from_rgb(0x22, 0x22, 0x22),
                                );
                                if let Some(tex_id) =
                                    controller.ui_state().episode_thumbnails.get(&ep.id).copied()
                                {
                                    ui.painter().image(
                                        tex_id,
                                        thumb_rect,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                }
                                // Blackish backdrop over the thumbnail with centered equalizer + "Now Playing"
                                ui.painter().rect_filled(
                                    thumb_rect,
                                    CornerRadius::ZERO,
                                    Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                                );
                                let t = if prefers_reduced {
                                    0.5
                                } else {
                                    ctx.input(|i| i.time) as f32
                                };
                                let label_font = FontId::proportional(tk.px(20.0));
                                let label_galley = ui.painter().layout_no_wrap(
                                    "Now Playing".to_string(),
                                    label_font,
                                    tk.text_primary,
                                );
                                let eq_total_w = tk.px(22.0);
                                let gap = tk.px(10.0);
                                let total_w = eq_total_w + gap + label_galley.size().x;
                                let start_x = thumb_rect.center().x - total_w * 0.5;
                                let eq_base_y = thumb_rect.center().y + tk.px(9.0);
                                for b in 0..3 {
                                    let phase = t * 6.0 + b as f32 * 1.4;
                                    let h_frac = if prefers_reduced {
                                        0.6
                                    } else {
                                        0.35 + 0.65 * (phase.sin() * 0.5 + 0.5)
                                    };
                                    let bar_h = tk.px(18.0) * h_frac;
                                    let bar = Rect::from_min_size(
                                        Pos2::new(start_x + b as f32 * tk.px(7.0), eq_base_y - bar_h),
                                        Vec2::new(tk.px(4.0), bar_h),
                                    );
                                    ui.painter().rect_filled(bar, 0.0, tk.accent);
                                }
                                ui.painter().galley(
                                    Pos2::new(
                                        start_x + eq_total_w + gap,
                                        thumb_rect.center().y - label_galley.size().y * 0.5,
                                    ),
                                    label_galley,
                                    tk.text_primary,
                                );

                                let desc_left = thumb_rect.right() + tk.px(24.0);
                                let desc_w = (row_rect.right() - tk.px(28.0) - desc_left).max(tk.px(80.0));
                                if !ep.description.trim().is_empty() {
                                    let galley = ui.painter().layout(
                                        ep.description.clone(),
                                        FontId::proportional(tk.px(22.0)),
                                        tk.text_secondary,
                                        desc_w,
                                    );
                                    ui.painter().galley(
                                        Pos2::new(desc_left, thumb_rect.top()),
                                        galley,
                                        tk.text_secondary,
                                    );
                                }
                            } else {
                                if resp.hovered() {
                                    ui.painter().rect_filled(row_rect, tk.panel_radius, tk.hover_bg);
                                }
                                let has_desc = !ep.description.trim().is_empty();
                                let title_y = if has_desc {
                                    row_rect.center().y - tk.px(14.0)
                                } else {
                                    row_rect.center().y
                                };
                                ui.painter().text(
                                    Pos2::new(row_rect.left() + tk.px(28.0), title_y),
                                    Align2::LEFT_CENTER,
                                    format!("{}   {}", ep.number, ep.title),
                                    FontId::proportional(tk.px(26.0)),
                                    tk.text_primary,
                                );
                                if has_desc {
                                    let max_desc_w = (row_rect.width() - tk.px(250.0)).max(tk.px(100.0));
                                    let mut job = egui::text::LayoutJob::single_section(
                                        ep.description.clone(),
                                        egui::TextFormat {
                                            font_id: FontId::proportional(tk.px(18.0)),
                                            color: tk.text_secondary,
                                            ..Default::default()
                                        },
                                    );
                                    job.wrap.max_width = max_desc_w;
                                    job.wrap.max_rows = 1;
                                    let galley = ui.painter().layout_job(job);
                                    ui.painter().galley(
                                        Pos2::new(row_rect.left() + tk.px(56.0), row_rect.center().y + tk.px(8.0)),
                                        galley,
                                        tk.text_secondary,
                                    );
                                }

                                let prog_rect = Rect::from_min_size(
                                    Pos2::new(
                                        row_rect.right() - tk.px(28.0) - tk.episodes_progress_w,
                                        row_rect.center().y - tk.episodes_progress_h * 0.5,
                                    ),
                                    Vec2::new(tk.episodes_progress_w, tk.episodes_progress_h),
                                );
                                ui.painter().rect_filled(prog_rect, 0.0, tk.track_bg);
                                if ep.watched_fraction > 0.0 {
                                    let fill_w = prog_rect.width() * ep.watched_fraction.clamp(0.0, 1.0);
                                    let fill_rect = Rect::from_min_size(
                                        prog_rect.min,
                                        Vec2::new(fill_w, prog_rect.height()),
                                    );
                                    ui.painter().rect_filled(fill_rect, 0.0, tk.accent);
                                }

                                if resp.clicked() {
                                    let id = ep.id.clone();
                                    state.active_panel = None;
                                    controller.play_item(&id);
                                }
                            }
                        }
                    }
                });
        });

    panel_rect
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
) -> Rect {
    let panel_w = tk.tracks_w.min(win_rect.width() - tk.px(32.0));
    let panel_h = tk.tracks_h.min(win_rect.height() - tk.panel_bottom_anchor - tk.px(16.0)).max(tk.px(240.0));
    let left = (anchor_right_x - panel_w * 0.5)
        .clamp(win_rect.left() + tk.px(16.0), (win_rect.right() - panel_w - tk.px(16.0)).max(win_rect.left()));
    let panel_rect = Rect::from_min_size(
        Pos2::new(left, win_rect.bottom() - tk.panel_bottom_anchor - panel_h),
        Vec2::new(panel_w, panel_h),
    );

    let pref_audio = controller.ui_state().preferred_audio_lang.clone();
    let pref_sub = controller.ui_state().preferred_sub_lang.clone();
    let audio_tracks = controller.audio_tracks.clone();
    let sub_tracks = controller.subtitle_tracks.clone();
    let active_audio = controller.active_audio;
    let active_sub = controller.active_subtitle;

    egui::Area::new(Id::new("cinema_panel_audio_subs"))
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            apply_dark_scrollbar_style(ui, tk);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, tk.panel_bg);

            let audio_w = tk.tracks_audio_col_w.min(panel_rect.width() * 0.52);
            let sub_w = panel_rect.width() - audio_w;
            let pad_top = tk.px(28.0);
            let header_h = tk.px(56.0);

            ui.painter().text(
                Pos2::new(panel_rect.left() + tk.px(34.0), panel_rect.top() + pad_top),
                Align2::LEFT_TOP,
                "Audio",
                FontId::proportional(tk.px(34.0)),
                tk.text_primary,
            );
            ui.painter().text(
                Pos2::new(panel_rect.left() + audio_w + tk.px(28.0), panel_rect.top() + pad_top),
                Align2::LEFT_TOP,
                "Subtitles",
                FontId::proportional(tk.px(34.0)),
                tk.text_primary,
            );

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

            // Subtle column divider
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
            ScrollArea::vertical()
                .id_salt("cinema_audio_col_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .auto_shrink([false, false])
                .show(&mut audio_ui, |ui| {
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
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                        let selected = Some(tr.id) == active_audio;
                        if resp.hovered() {
                            ui.painter().rect_filled(row_r, tk.panel_radius, tk.hover_bg);
                        }
                        if selected {
                            draw_icon(
                                ui.painter(),
                                Pos2::new(row_r.left() + tk.px(44.0), row_r.center().y),
                                tk.px(24.0),
                                tk.px(3.0),
                                tk.text_primary,
                                CinemaIcon::Check,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(row_r.left() + tk.px(78.0), row_r.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(tk.px(26.0)),
                            if selected { tk.text_primary } else { tk.text_secondary },
                        );
                        if resp.clicked() {
                            controller.set_audio(tr.id);
                        }
                    }
                });

            let mut sub_ui = ui.new_child(egui::UiBuilder::new().max_rect(sub_rect));
            sub_ui.set_clip_rect(sub_rect);
            apply_dark_scrollbar_style(&mut sub_ui, tk);
            ScrollArea::vertical()
                .id_salt("cinema_sub_col_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .auto_shrink([false, false])
                .show(&mut sub_ui, |ui| {
                    let (off_r, off_resp) = ui.allocate_exact_size(Vec2::new(sub_row_w, tk.tracks_row_h), Sense::click());
                    off_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Subtitles Off"));
                    let off_sel = active_sub.is_none();
                    if off_resp.hovered() {
                        ui.painter().rect_filled(off_r, tk.panel_radius, tk.hover_bg);
                    }
                    if off_sel {
                        draw_icon(
                            ui.painter(),
                            Pos2::new(off_r.left() + tk.px(38.0), off_r.center().y),
                            tk.px(24.0),
                            tk.px(3.0),
                            tk.text_primary,
                            CinemaIcon::Check,
                        );
                    }
                    ui.painter().text(
                        Pos2::new(off_r.left() + tk.px(72.0), off_r.center().y),
                        Align2::LEFT_CENTER,
                        "Off",
                        FontId::proportional(tk.px(26.0)),
                        if off_sel { tk.text_primary } else { tk.text_secondary },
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
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                        let selected = Some(tr.id) == active_sub;
                        if resp.hovered() {
                            ui.painter().rect_filled(row_r, tk.panel_radius, tk.hover_bg);
                        }
                        if selected {
                            draw_icon(
                                ui.painter(),
                                Pos2::new(row_r.left() + tk.px(38.0), row_r.center().y),
                                tk.px(24.0),
                                tk.px(3.0),
                                tk.text_primary,
                                CinemaIcon::Check,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(row_r.left() + tk.px(72.0), row_r.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(tk.px(26.0)),
                            if selected { tk.text_primary } else { tk.text_secondary },
                        );
                        if resp.clicked() {
                            controller.set_subtitle(Some(tr.id));
                        }
                    }
                });

            let fade_h = tk.px(36.0);
            let fade_rect = Rect::from_min_max(
                Pos2::new(panel_rect.left(), panel_rect.bottom() - fade_h),
                panel_rect.max,
            );
            let mut mesh = egui::Mesh::default();
            let top_col = Color32::from_rgba_unmultiplied(0x26, 0x26, 0x26, 0);
            let bot_col = tk.panel_bg;
            let i0 = mesh.vertices.len() as u32;
            mesh.colored_vertex(fade_rect.left_top(), top_col);
            mesh.colored_vertex(fade_rect.right_top(), top_col);
            mesh.colored_vertex(fade_rect.right_bottom(), bot_col);
            mesh.colored_vertex(fade_rect.left_bottom(), bot_col);
            mesh.add_triangle(i0, i0 + 1, i0 + 2);
            mesh.add_triangle(i0, i0 + 2, i0 + 3);
            ui.painter().add(Shape::mesh(mesh));
        });

    panel_rect
}

pub fn render_speed_panel(
    ctx: &egui::Context,
    win_rect: Rect,
    tk: &CinemaTokens,
    anchor_right_x: f32,
    controller: &mut PlayerController<'_>,
) -> Rect {
    let panel_w = tk.speed_w.min(win_rect.width() - tk.px(32.0));
    let panel_h = tk.speed_h.min(win_rect.height() - tk.panel_bottom_anchor - tk.px(16.0));
    let left = (anchor_right_x - panel_w * 0.5)
        .clamp(win_rect.left() + tk.px(16.0), (win_rect.right() - panel_w - tk.px(16.0)).max(win_rect.left()));
    let panel_rect = Rect::from_min_size(
        Pos2::new(left, win_rect.bottom() - tk.panel_bottom_anchor - panel_h),
        Vec2::new(panel_w, panel_h),
    );

    const STOPS: [(f64, &str); 5] = [
        (0.5, "0.5x"),
        (0.75, "0.75x"),
        (1.0, "1x (Normal)"),
        (1.25, "1.25x"),
        (1.5, "1.5x"),
    ];

    egui::Area::new(Id::new("cinema_panel_speed"))
        .order(Order::Foreground)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(panel_rect);
            ui.painter().rect_filled(panel_rect, tk.panel_radius, tk.panel_bg);

            ui.painter().text(
                Pos2::new(panel_rect.left() + tk.px(44.0), panel_rect.top() + tk.px(34.0)),
                Align2::LEFT_TOP,
                "Playback Speed",
                FontId::proportional(tk.px(34.0)),
                tk.text_primary,
            );

            let track_left = panel_rect.left() + tk.px(96.0);
            let track_right = panel_rect.right() - tk.px(96.0);
            let track_y = panel_rect.top() + tk.px(148.0);
            ui.painter().line_segment(
                [Pos2::new(track_left, track_y), Pos2::new(track_right, track_y)],
                Stroke::new(tk.px(3.0), tk.track_bg),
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
                    Id::new(("cinema_speed_stop", i)),
                    &format!("Playback speed {label}"),
                    tk,
                );
                let is_sel = i == active_idx;
                if is_sel {
                    let ring_r = tk.speed_active_ring_d * 0.5;
                    ui.painter().circle_stroke(
                        center,
                        ring_r,
                        Stroke::new(tk.px(4.0), Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
                    );
                    ui.painter().circle_filled(center, tk.px(14.0), tk.text_primary);
                } else {
                    let dot_r = if resp.hovered() {
                        tk.speed_dot_d * 0.65
                    } else {
                        tk.speed_dot_d * 0.5
                    };
                    ui.painter().circle_filled(center, dot_r, tk.text_primary);
                }

                ui.painter().text(
                    Pos2::new(cx, track_y + tk.px(56.0)),
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(tk.px(24.0)),
                    if is_sel { tk.text_primary } else { tk.text_secondary },
                );

                if resp.clicked() {
                    controller.set_speed(*val);
                }
            }
        });

    panel_rect
}

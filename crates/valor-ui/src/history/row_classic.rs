
use crate::cnx_theme::{font_mono, font_outfit_medium, font_outfit_regular, font_outfit_semibold};
use crate::history::data::{elide_right, format_duration_short, HistoryItem};
use crate::history::trakt::TraktMarkPayload;
use crate::ui_kit::{
    layout_single_line_ellipsis, IconButton, LinkLabel, ProgressBar, TextButton,
};
use egui::{pos2, vec2, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use std::path::PathBuf;

pub enum RowOutcome {
    None,
    Resume { path: PathBuf, start_secs: f64 },
    RemoveSession { session_id: String, title: String },
    OpenSource(String),
    OpenFolder { file_path: PathBuf, folder_str: String },
    MarkTrakt(TraktMarkPayload),
}

pub fn measure_row_height(scale: f32) -> f32 {
    (14.0 + 22.0 + 8.0 + 24.0 + 10.0 + 20.0 + 14.0) * scale
}

#[expect(clippy::too_many_arguments, reason = "Preserve the public history renderer signature used by both layouts.")]
pub fn render_history_row(
    ui: &mut Ui,
    row_rect: Rect,
    item: &HistoryItem,
    state: &crate::shell_state::ShellState,
    trakt_connected: bool,
    pending: bool,
    show_progress_col: bool,
    show_trakt_label: bool,
    scale: f32,
) -> RowOutcome {
    let pal = crate::ui_kit::palette(ui.ctx());
    let mut outcome = RowOutcome::None;
    ui.painter().hline(
        row_rect.min.x..=row_rect.max.x,
        row_rect.max.y - 0.5,
        egui::Stroke::new(1.0, pal.line),
    );

    let pad_v = 14.0 * scale;
    let pad_h = 10.0 * scale;
    let col_gap = 20.0 * scale;
    let inner = Rect::from_min_max(
        pos2(row_rect.min.x + pad_h, row_rect.min.y + pad_v),
        pos2(row_rect.max.x - pad_h, row_rect.max.y - pad_v),
    );

    let btn_h = 32.0 * scale;
    let act_gap = 6.0 * scale;
    let dots_w = 32.0 * scale;
    let cross_w = 32.0 * scale;
    let now_unix = chrono::Utc::now().timestamp();
    let resume_target = item.resolve_resume_target(&state.live_temp_links, &state.saved_torrent_links, now_unix);
    let unavailable = resume_target.as_ref().err().copied();
    let replay = item.marked_done || item.progress >= 0.90;
    let resume_lbl = unavailable.unwrap_or(if replay { "Replay" } else { crate::tr("Resume") });
    let resume_btn = TextButton::accent_tint(resume_lbl);
    let resume_w = resume_btn.measure_width(ui.ctx(), 14.0, scale);

    let trakt_w = if trakt_connected { 32. * scale } else { 0. };
    let _ = show_trakt_label;

    let actions_w = cross_w
        + act_gap
        + dots_w
        + act_gap
        + resume_w
        + if trakt_connected {
            act_gap + trakt_w
        } else {
            0.0
        };
    let actions_x = (inner.max.x - actions_w).max(inner.min.x + 80.0 * scale);
    let act_y = inner.center().y - btn_h * 0.5;

    let mut ax = actions_x;
    if trakt_connected {
        let trakt_rect = Rect::from_min_size(pos2(ax, act_y), vec2(trakt_w, btn_h));
        if pending {
            egui::Spinner::new().color(pal.text).paint_at(ui, trakt_rect.shrink(6. * scale));
        } else {
            crate::icons::paint_asset(ui.painter(), trakt_rect.shrink(4. * scale),
                if item.trakt_watched { "trakt-watched" } else { "trakt" }, egui::Color32::WHITE);
        }
        if !pending && ui.interact(trakt_rect, ui.scope_id().with("trakt"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if item.trakt_watched { "Mark watched again on Trakt" } else { "Mark watched on Trakt" })
            .clicked() {
            outcome = RowOutcome::MarkTrakt(TraktMarkPayload {
                fingerprint: item.fingerprint.clone(),
                title: item.title.clone(),
                season_number: item.season_number,
                episode_number: item.episode_number,
                imdb_id: item.imdb_id.clone(),
                tmdb_id: item.tmdb_id,
            });
        }
        ax += trakt_w + act_gap;
    }

    let resume_rect = Rect::from_min_size(pos2(ax, act_y), vec2(resume_w, btn_h));
    if unavailable.is_some() {
        crate::design_tokens::paint_dashed_border(
            ui.painter(),
            resume_rect.shrink(2.0),
            4.0,
            3.0,
            Stroke::new(1.0, egui::Color32::from_white_alpha(64)),
        );
        ui.painter().text(resume_rect.center(), egui::Align2::CENTER_CENTER, resume_lbl,
            egui::FontId::proportional(13. * scale), ui.visuals().weak_text_color());
    } else if resume_btn.show(ui, resume_rect, scale).clicked() {
        let start_secs = if !replay {
            item.paused_at_secs as f64
        } else {
            0.0
        };
        let target_path = resume_target.clone().unwrap_or_else(|_| item.file_path.clone());
        outcome = RowOutcome::Resume {
            path: target_path,
            start_secs,
        };
    }
    ax += resume_w + act_gap;

    let dots_rect = Rect::from_min_size(pos2(ax, act_y), vec2(dots_w, btn_h));
    let dots_resp = ui
        .interact(dots_rect, ui.scope_id().with(("dots", &item.session_id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    crate::more::action_help(&dots_resp, "More options");
    if dots_resp.hovered() {
        ui.painter().rect_filled(dots_rect, CornerRadius::same((8.0 * scale).round() as u8), pal.subtle_btn_bg);
    }
    crate::icons::paint_asset(
        ui.painter(),
        Rect::from_center_size(dots_rect.center(), vec2(15.0 * scale, 15.0 * scale)),
        "dots-three",
        if dots_resp.hovered() { pal.text } else { pal.text_2 },
    );
    egui::Popup::menu(&dots_resp).width(210.0).frame(crate::more::menu_frame(ui.ctx())).show(|menu| {
        if let Ok(ref target_path) = resume_target {
            if super::netflix::menu_item(menu, "play", resume_lbl, false) {
                let start_secs = if !replay { item.paused_at_secs as f64 } else { 0.0 };
                outcome = RowOutcome::Resume { path: target_path.clone(), start_secs };
                menu.close();
            }
        }
        if !item.parent_folder_str.is_empty()
            && super::netflix::menu_item(menu, "folder-open", "Open file location", false)
        {
            outcome = RowOutcome::OpenFolder {
                file_path: item.file_path.clone(),
                folder_str: item.parent_folder_str.clone(),
            };
            menu.close();
        }
        if super::netflix::menu_item(menu, "trash", "Remove from history", false) {
            outcome = RowOutcome::RemoveSession {
                session_id: item.session_id.clone(),
                title: item.title.clone(),
            };
            menu.close();
        }
    });
    ax += dots_w + act_gap;

    let cross_rect = Rect::from_min_size(pos2(ax, act_y), vec2(cross_w, btn_h));
    if IconButton::show_cross(ui, cross_rect, true, scale, "Remove from history").clicked()
    {
        outcome = RowOutcome::RemoveSession {
            session_id: item.session_id.clone(),
            title: item.title.clone(),
        };
    }

    let prog_w = if show_progress_col && item.duration_secs > 0 { 150.0 * scale } else { 0.0 };
    let text_right = if show_progress_col && item.duration_secs > 0 {
        let prog_x = (actions_x - col_gap - prog_w).max(inner.min.x + 120.0 * scale);
        let prog_bar_h = 6.0 * scale;
        let prog_bar_rect = Rect::from_min_size(
            pos2(prog_x, inner.center().y - prog_bar_h - 3.0 * scale),
            vec2(prog_w, prog_bar_h),
        );
        ProgressBar::show(ui, prog_bar_rect, item.progress, scale);

        let pct = format!("{}%", (item.progress * 100.0).round() as u32);
        let g_pct = layout_single_line_ellipsis(
            ui.ctx(),
            &pct,
            font_mono(11.0 * scale),
            pal.text_3,
            prog_w,
        );
        ui.painter().galley(
            pos2(prog_bar_rect.max.x - g_pct.size().x, prog_bar_rect.max.y + 5.0 * scale),
            g_pct,
            pal.text_3,
        );
        prog_x - col_gap
    } else {
        actions_x - col_gap
    };

    let text_w = (text_right - inner.min.x).max(40.0 * scale);
    let mut y = inner.min.y;

    let line1_h = 22.0 * scale;
    let gap8 = 8.0 * scale;

    let mut trailing_w = 0.0f32;
    let ep_galley = item.episode.as_deref().map(|ep| {
        let g = layout_single_line_ellipsis(
            ui.ctx(),
            ep,
            font_outfit_medium(11.5 * scale),
            pal.text_2,
            100.0 * scale,
        );
        trailing_w += gap8 + g.size().x + 14.0 * scale;
        g
    });
    let plays_str = if item.plays > 1 {
        Some(format!("{} sessions", item.plays))
    } else {
        None
    };
    let plays_galley = plays_str.as_deref().map(|ps| {
        let g = layout_single_line_ellipsis(
            ui.ctx(),
            ps,
            font_outfit_regular(11.5 * scale),
            pal.text_3,
            60.0 * scale,
        );
        trailing_w += gap8 + g.size().x;
        g
    });
    let oled = state.settings.skin_id.eq_ignore_ascii_case("oled-black");
    let title_color = if oled { egui::Color32::WHITE } else { pal.accent_light };
    let rating_color = if oled { egui::Color32::from_rgb(255, 211, 90) } else { pal.accent_light };
    let link_color = if oled { egui::Color32::from_rgb(98, 194, 255) } else { pal.accent };
    let rating_str = item.rating.map(|r| format!("★ {r:.1}"));
    let rating_galley = rating_str.as_deref().map(|rs| {
        let g = layout_single_line_ellipsis(
            ui.ctx(),
            rs,
            font_outfit_medium(11.5 * scale),
            rating_color,
            80.0 * scale,
        );
        trailing_w += gap8 + g.size().x;
        g
    });

    let title_max_w = (text_w - trailing_w).max(30.0 * scale);
    let g_title = layout_single_line_ellipsis(
        ui.ctx(),
        &item.title,
        font_outfit_semibold(14.5 * scale),
        title_color,
        title_max_w,
    );
    let mut lx = inner.min.x;
    let line1_cy = y + line1_h * 0.5;
    ui.painter().galley(
        pos2(lx, line1_cy - g_title.size().y * 0.5),
        g_title.clone(),
        title_color,
    );
    lx += g_title.size().x;

    if let Some(g_ep) = ep_galley {
        lx += gap8;
        let badge_w = g_ep.size().x + 14.0 * scale;
        let badge_h = 18.0 * scale;
        let badge_rect = Rect::from_min_size(
            pos2(lx, line1_cy - badge_h * 0.5),
            vec2(badge_w, badge_h),
        );
        ui.painter().rect_filled(
            badge_rect,
            CornerRadius::same((6.0 * scale).round() as u8),
            pal.bg,
        );
        ui.painter().galley(
            pos2(
                badge_rect.center().x - g_ep.size().x * 0.5,
                badge_rect.center().y - g_ep.size().y * 0.5,
            ),
            g_ep,
            pal.text_2,
        );
        lx += badge_w;
    }

    if let Some(g_plays) = plays_galley {
        lx += gap8;
        ui.painter().galley(
            pos2(lx, line1_cy - g_plays.size().y * 0.5),
            g_plays.clone(),
            pal.text_3,
        );
        lx += g_plays.size().x;
    }

    if let Some(g_rat) = rating_galley {
        lx += gap8;
        let rat_rect = Rect::from_min_size(
            pos2(lx, line1_cy - g_rat.size().y * 0.5),
            g_rat.size(),
        );
        ui.painter().galley(rat_rect.min, g_rat, rating_color);
        let _ = ui.allocate_rect(rat_rect, Sense::hover()).on_hover_text("Rating");
    }

    y += line1_h + 8.0 * scale;

    let line2_h = 24.0 * scale;
    let chip_h = 22.0 * scale;
    let chip_pad_x = 9.0 * scale;
    let chip_gap = 12.0 * scale;
    let chip_radius = CornerRadius::same((6.0 * scale).round() as u8);
    let line2_cy = y + line2_h * 0.5;
    let mut cx = inner.min.x;
    let chip_max_x = inner.min.x + text_w;

    let watched_text = if item.duration_secs == 0 { format!("Watched {}", format_duration_short(item.watched_secs)) } else { format!(
        "Watched {} of {}",
        format_duration_short(item.watched_secs),
        format_duration_short(item.duration_secs),
    ) };
    let paused_text = format!("Paused at {}", format_duration_short(item.paused_at_secs));
    let info_text = if item.progress >= 0.90 {
        Some("Completed".to_string())
    } else if item.duration_secs > item.paused_at_secs {
        Some(format!(
            "{} remaining",
            format_duration_short(item.duration_secs - item.paused_at_secs)
        ))
    } else {
        None
    };

    let mut chips: Vec<(String, egui::Color32)> = vec![
        (watched_text, pal.text_2),
        (paused_text, pal.text),
    ];
    if let Some(t) = state.media_telemetry.get(&item.fingerprint) {
        let unit = if t.skips_used == 1 { "skip" } else { "skips" };
        chips.insert(1, (format!("{} {unit}", t.skips_used), pal.text_2));
    }
    if let Some(extra) = info_text {
        chips.push((extra, if oled { egui::Color32::from_rgb(104, 220, 177) } else { pal.text_3 }));
    }

    for (label, text_col) in chips {
        let avail_chip_w = (chip_max_x - cx).max(0.0);
        if avail_chip_w <= chip_pad_x * 2.0 + 18.0 * scale {
            break;
        }
        let g = layout_single_line_ellipsis(
            ui.ctx(),
            &label,
            font_outfit_regular(12.0 * scale),
            text_col,
            (avail_chip_w - chip_pad_x * 2.0).max(12.0 * scale),
        );
        let cw = (g.size().x + chip_pad_x * 2.0).min(avail_chip_w);
        let cr = Rect::from_min_size(pos2(cx, line2_cy - chip_h * 0.5), vec2(cw, chip_h));
        ui.painter().rect(
            cr,
            chip_radius,
            pal.subtle_btn_bg,
            Stroke::new(1.0, pal.line),
            StrokeKind::Inside,
        );
        ui.painter().galley(
            pos2(cr.min.x + chip_pad_x, cr.center().y - g.size().y * 0.5),
            g,
            text_col,
        );
        cx += cw + chip_gap;
    }

    y += line2_h + 10.0 * scale;

    if item.parent_folder_str.is_empty() {
        if let Some(url) = super::source_links(ui, state, item, Rect::from_min_size(pos2(inner.left(), y),
            vec2(inner.width(), 20. * scale)), link_color) {
            outcome = RowOutcome::OpenSource(url);
        }
    } else {
        let line3_h = 20.0 * scale;
        let g_path = elide_right(
            ui.ctx(),
            &item.parent_folder_str,
            font_mono(11.5 * scale),
            pal.text_3,
            text_w,
        );
        let link_w = g_path.size().x.min(text_w);
        let link_rect = Rect::from_min_size(pos2(inner.min.x, y), vec2(link_w, line3_h));
        let folder_exists = std::path::Path::new(&item.parent_folder_str).exists();
        let resp = LinkLabel::show(
            ui,
            link_rect,
            g_path,
            !folder_exists,
            &item.parent_folder_str,
            scale,
        );
        if resp.clicked() {
            outcome = RowOutcome::OpenFolder {
                file_path: item.file_path.clone(),
                folder_str: item.parent_folder_str.clone(),
            };
        }
    }

    outcome
}

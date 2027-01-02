use super::*;
use crate::history::data::MediaKind;
use crate::skins::vlc::{icons::draw_svg_icon, palette};
#[cfg(test)]
use std::path::PathBuf;
fn remove_entry(state: &mut ShellState, item: &HistoryItem) -> ShellAction {
    state
        .history_ui
        .removed_session_ids
        .insert(item.session_id.clone());
    for row in &item.sessions {
        state
            .history_ui
            .removed_session_ids
            .insert(row.session_id.clone());
    }
    state.history_ui.toast = Some(ToastState {
        message: format!("Removed {}", item.title),
        action_label: Some("Undo".into()),
        undo_session_id: Some(item.session_id.clone()),
        expires_at: std::time::Instant::now() + std::time::Duration::from_secs(5),
    });
    ShellAction::DeleteHistorySession(item.session_id.clone())
}
fn danger_button(ui: &mut Ui, width: f32, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.), Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(0xDC, 0x26, 0x26)
    } else {
        Color32::from_rgb(0xB9, 0x1C, 0x1C)
    };
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(4), bg);
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            crate::skins::vlc::fonts::inter_medium(14.),
            Color32::WHITE,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
pub(super) fn header(ui: &mut Ui, state: &mut ShellState, w: f32) -> (Rect, Rect) {
    let tk = palette(ui).tokens;
    let narrow = w < 640.;
    let (r, _) = ui.allocate_exact_size(vec2(w, if narrow { 132. } else { 98. }), Sense::hover());
    ui.painter().text(
        pos2(r.left(), r.top() + 22.),
        Align2::LEFT_CENTER,
        "Watch history",
        crate::skins::vlc::fonts::inter_semibold(24.),
        tk.fg_1,
    );
    ui.painter().text(
        pos2(r.left(), r.top() + 46.),
        Align2::LEFT_CENTER,
        "Recently played",
        crate::skins::vlc::fonts::inter_regular(12.5),
        tk.fg_a2,
    );
    let ctrl_y = if narrow { r.top() + 72. } else { r.top() + 26. };
    let clear = Rect::from_min_size(pos2(r.right() - 92., ctrl_y - 16.), vec2(92., 32.));
    let clear_resp = ui
        .interact(clear, ui.scope_id().with("vlc_clear_history_btn"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().text(
        clear.center(),
        Align2::CENTER_CENTER,
        "Clear history",
        crate::skins::vlc::fonts::inter_medium(12.5),
        if clear_resp.hovered() {
            Color32::from_rgb(0xEF, 0x44, 0x44)
        } else {
            Color32::from_rgb(0xDC, 0x50, 0x50)
        },
    );
    if clear_resp.clicked() {
        state.history_ui.clear_confirm_open = true;
    }
    let calendar = Rect::from_center_size(clear.left_center() - vec2(22., 0.), vec2(30., 30.));
    let date_button = ui
        .interact(calendar, ui.scope_id().with("date"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Pick a date");
    let active = date_button.hovered() || date_button.has_focus() || state.history_ui.date_picker_open;
    let stroke = Stroke::new(1.6, if active { tk.accent_main } else { tk.fg_1 });
    let glyph = calendar.shrink(6.);
    let p = ui.painter();
    p.rect_stroke(glyph, 3, stroke, egui::StrokeKind::Inside);
    p.hline(glyph.x_range(), glyph.top() + 6., stroke);
    for x in [glyph.left() + 5., glyph.right() - 5.] {
        p.vline(x, glyph.top() - 2. ..=glyph.top() + 3., stroke);
    }
    if date_button.clicked() {
        state.history_ui.date_picker_open = !state.history_ui.date_picker_open;
    }
    let search_w = if narrow { (calendar.left() - r.left() - 10.).clamp(96., 220.) } else { 220. };
    let search = Rect::from_min_max(
        pos2((calendar.left() - search_w - 10.).max(r.left()), ctrl_y - 16.),
        pos2(calendar.left() - 10., ctrl_y + 16.),
    );
    if search.width() >= 96. {
        crate::search_overlay::vlc_input(
            ui,
            search,
            egui::Id::unique("history_query"),
            &mut state.history_search,
            "Search history",
        );
    }
    let tabs = [
        (HistoryFilterPill::All, "All", 46.),
        (HistoryFilterPill::StoppedEarly, "Stopped early", 108.),
        (HistoryFilterPill::Finished, "Finished", 74.),
    ];
    let tab_y = r.bottom() - 20.;
    let mut tab_x = r.left();
    for (filter, name, tw) in tabs {
        let tr = Rect::from_center_size(pos2(tab_x + tw * 0.5, tab_y), vec2(tw, 28.));
        let active = state.history_filter == filter;
        let resp = ui
            .interact(tr, ui.scope_id().with(("hist_tab", name)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if active {
            ui.painter().rect_filled(tr, 6, tk.bg_accent_bright);
            ui.painter().rect_stroke(
                tr,
                6,
                Stroke::new(1., tk.accent_main.gamma_multiply(0.35)),
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(tr, 6, tk.bg_a2);
        }
        ui.painter().text(
            tr.center(),
            Align2::CENTER_CENTER,
            name,
            crate::skins::vlc::fonts::inter_medium(12.5),
            if active { tk.accent_main } else { tk.fg_a2 },
        );
        if resp.clicked() {
            state.history_filter = filter;
        }
        tab_x += tw + 6.;
    }
    if let Some(day) = state.history_selected_day {
        let mut chip = ui.new_child(egui::UiBuilder::new());
        if crate::skins::vlc::components::button(
            &mut chip,
            &tk,
            168.,
            Some("close"),
            &day.format("%d %b %Y").to_string(),
            false,
        )
        .on_hover_text("Clear date filter")
        .clicked()
        {
            state.history_selected_day = None;
        }
    }
    (calendar, clear)
}

pub(super) fn clear_confirm(
    ui: &mut Ui,
    state: &mut ShellState,
    anchor: Rect,
    bounds: Rect,
) -> Option<ShellAction> {
    let tk = palette(ui).tokens;
    let mut out = None;
    let w = 264.0;
    let h = 112.0;
    let pos = pos2(
        (anchor.right() - w).clamp(bounds.left() + 8.0, (bounds.right() - w - 8.0).max(bounds.left() + 8.0)),
        anchor.bottom() + 8.0,
    );
    let pop_rect = Rect::from_min_size(pos, vec2(w, h));
    egui::Area::new(ui.scope_id().with("vlc_clear_history_confirm"))
        .order(egui::Order::Foreground)
        .fade_in(false)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter();
            p.rect(
                r,
                8,
                tk.bg_a3,
                Stroke::new(1., tk.divider_bright),
                egui::StrokeKind::Inside,
            );
            p.text(
                pos2(r.left() + 16., r.top() + 24.),
                Align2::LEFT_CENTER,
                "Clear all watch history?",
                crate::skins::vlc::fonts::inter_medium(14.),
                tk.fg_1,
            );
            p.text(
                pos2(r.left() + 16., r.top() + 46.),
                Align2::LEFT_CENTER,
                "This cannot be undone.",
                crate::skins::vlc::fonts::inter_regular(12.5),
                tk.fg_a2,
            );
            let btn_y = r.bottom() - 16. - 32.;
            let cancel_r = Rect::from_min_size(pos2(r.left() + 16., btn_y), vec2(108., 32.));
            let confirm_r = Rect::from_min_size(pos2(r.right() - 16. - 108., btn_y), vec2(108., 32.));
            let mut cancel_ui = ui.new_child(egui::UiBuilder::new().max_rect(cancel_r));
            if crate::skins::vlc::components::button(&mut cancel_ui, &tk, 108., None, crate::tr("Cancel"), false)
                .clicked()
            {
                state.history_ui.clear_confirm_open = false;
            }
            let mut confirm_ui = ui.new_child(egui::UiBuilder::new().max_rect(confirm_r));
            if danger_button(&mut confirm_ui, 108., "Clear all").clicked() {
                state.history_ui.clear_confirm_open = false;
                state.history_ui.removed_session_ids.clear();
                out = Some(ShellAction::ClearHistory {
                    reset_positions: false,
                });
            }
        });
    if ui.input(|i| i.pointer.any_pressed())
        && !ui.rect_contains_pointer(pop_rect)
        && !ui.rect_contains_pointer(anchor)
    {
        state.history_ui.clear_confirm_open = false;
    }
    out
}

pub(super) fn show_toast(
    ui: &Ui,
    bounds: Rect,
    toast: &mut Option<ToastState>,
) -> ToastOutcome {
    let Some(t) = toast.as_ref() else {
        return ToastOutcome::None;
    };
    if std::time::Instant::now() >= t.expires_at {
        *toast = None;
        return ToastOutcome::None;
    }
    let tk = palette(ui).tokens;
    let message = t.message.clone();
    let has_undo = t.action_label.is_some() && t.undo_session_id.is_some();
    let undo_id = t.undo_session_id.clone();
    let w = (bounds.width() - 40.).clamp(200., 360.);
    let h = 44.;
    let pos = pos2(bounds.right() - w - 20., bounds.bottom() - h - 20.);
    let mut clicked_undo = false;
    egui::Area::new(ui.scope_id().with("vlc_history_toast"))
        .order(egui::Order::Tooltip)
        .fade_in(false)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter();
            p.rect(
                r,
                8,
                tk.bg_a3,
                Stroke::new(1., tk.divider_bright),
                egui::StrokeKind::Inside,
            );
            let max_msg_w = w - if has_undo { 88. } else { 32. };
            let g = layout_single_line_ellipsis(
                ui.ctx(),
                &message,
                crate::skins::vlc::fonts::inter_regular(13.),
                tk.fg_1,
                max_msg_w,
            );
            p.galley(pos2(r.left() + 14., r.center().y - g.size().y * 0.5), g, tk.fg_1);
            if has_undo {
                let br = Rect::from_center_size(pos2(r.right() - 40., r.center().y), vec2(58., 28.));
                let resp = ui
                    .interact(br, ui.scope_id().with("vlc_toast_undo"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(br, 4, tk.bg_a1);
                }
                p.text(
                    br.center(),
                    Align2::CENTER_CENTER,
                    "Undo",
                    crate::skins::vlc::fonts::inter_medium(13.),
                    tk.accent_main,
                );
                clicked_undo = resp.clicked();
            }
        });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(200));
    if clicked_undo {
        *toast = None;
        if let Some(id) = undo_id {
            return ToastOutcome::Undo(id);
        }
    }
    ToastOutcome::None
}
fn history_kind_label(item: &HistoryItem) -> &'static str {
    match item.kind {
        MediaKind::Show => crate::tr("Series"),
        MediaKind::Movie => "Movie",
        MediaKind::Video => "Video",
    }
}

fn history_episode_tag(item: &HistoryItem) -> Option<String> {
    match (item.season_number, item.episode_number) {
        (Some(s), Some(e)) => Some(format!("S{s:02}E{e:02}")),
        (Some(s), None) => Some(format!("S{s:02}")),
        (None, Some(e)) => Some(format!("E{e:02}")),
        (None, None) => item
            .episode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    }
}

fn history_display_title(item: &HistoryItem) -> String {
    if let Some(tag) = history_episode_tag(item) {
        if !item.title.to_ascii_uppercase().contains(&tag.to_ascii_uppercase()) {
            return format!("{} · {tag}", item.title);
        }
    }
    item.title.clone()
}

fn tmdb_url(item: &HistoryItem) -> Option<String> {
    let id = item.tmdb_id.filter(|&v| v > 0)?;
    let url = match item.kind {
        MediaKind::Show => match (item.season_number, item.episode_number) {
            (Some(s), Some(e)) => format!("https://www.themoviedb.org/tv/{id}/season/{s}/episode/{e}"),
            _ => format!("https://www.themoviedb.org/tv/{id}"),
        },
        MediaKind::Movie | MediaKind::Video => format!("https://www.themoviedb.org/movie/{id}"),
    };
    Some(url)
}

fn imdb_url(item: &HistoryItem) -> Option<String> {
    let raw = item.imdb_id.as_deref()?.trim();
    let digits = raw.strip_prefix("tt")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("https://www.imdb.com/title/{raw}/"))
}

fn paint_chip(
    ui: &Ui,
    x: f32,
    cy: f32,
    text: &str,
    bg: Color32,
    border: Color32,
    fg: Color32,
) -> Rect {
    let g = ui.painter().layout_no_wrap(
        text.to_owned(),
        crate::skins::vlc::fonts::inter_medium(10.5),
        fg,
    );
    let r = Rect::from_min_size(pos2(x, cy - 9.), vec2(g.size().x + 12., 18.));
    ui.painter().rect(
        r,
        CornerRadius::same(4),
        bg,
        Stroke::new(1., border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(r.left() + 6., r.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    r
}

pub(super) fn timeline(
    ui: &mut Ui,
    w: f32,
    groups: &[(&DayGroup, Vec<&HistoryItem>)],
    state: &mut ShellState,
    textures: &mut LruTextureCache,
) -> ShellAction {
    let tk = palette(ui).tokens;
    let mut action = ShellAction::None;
    let today = Local::now().date_naive();
    for (day, entries) in groups {
        let heading = if day.date == today {
            "Today".into()
        } else if day.date == today - chrono::Duration::days(1) {
            "Yesterday".into()
        } else {
            day.date.format("%B %-d, %Y").to_string()
        };
        ui.label(
            egui::RichText::new(heading)
                .font(crate::skins::vlc::fonts::inter_medium(15.))
                .color(tk.fg_2),
        );
        ui.add_space(10.);
        for item in entries {
            let (r, _) = ui.allocate_exact_size(vec2(w, 78.), Sense::hover());
            ui.add_space(8.);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let remove = Rect::from_center_size(r.right_center() - vec2(20., 0.), vec2(32., 32.));
            let trakt_btn = remove.translate(vec2(-38., 0.));
            let trakt_connected = !state.settings.trakt_access_token.trim().is_empty();
            let play = Rect::from_min_max(r.min, pos2(trakt_btn.left(), r.bottom()));
            let hovered = ui.rect_contains_pointer(r);
            ui.painter().rect_filled(
                r,
                CornerRadius::same(8),
                if hovered { tk.bg_a4 } else { tk.bg_a2 },
            );
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(8),
                Stroke::new(1., if hovered { tk.divider_bright } else { tk.divider_dim }),
                egui::StrokeKind::Inside,
            );
            let cover = Rect::from_min_size(
                r.min + vec2(12., 12.),
                vec2(if w < 460. { 64. } else { 96. }, 54.),
            );
            let image = [&item.thumbnail_path, &item.backdrop_path, &item.poster_path]
                .into_iter()
                .flatten()
                .find(|p| p.is_file());
            if let Some(tex) = image.and_then(|path| {
                textures.get_or_request(ui.ctx(), &path.to_string_lossy(), Some(path))
            }) {
                crate::design_tokens::paint_cover_image(ui, tex, cover, CornerRadius::same(5));
            } else {
                ui.painter().rect_filled(cover, 5, tk.bg_a1);
                draw_svg_icon(ui.painter(), cover.center(), 18., tk.fg_a1, "play");
            }
            let progress = if item.marked_done {
                1.
            } else {
                item.progress.clamp(0., 1.)
            };
            ui.painter()
                .hline(cover.x_range(), cover.bottom(), Stroke::new(3., tk.fg_a4));
            ui.painter().hline(
                cover.left()..=cover.left() + progress * cover.width(),
                cover.bottom(),
                Stroke::new(3., tk.accent_main),
            );
            let mut x = cover.right() + 14.;
            let target = item.resolve_resume_target(
                &state.live_temp_links,
                &state.saved_torrent_links,
                chrono::Utc::now().timestamp(),
            );
            let finished = item.marked_done || progress >= 0.9;
            let mut status = if finished {
                "Finished".into()
            } else {
                format!("{} watched", format_duration_short(item.watched_secs))
            };
            if let Some(ep_title) = item
                .episode_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                status = format!("{status} · {ep_title}");
            }
            let line1_y = r.center().y - 12.;
            let line2_y = r.center().y + 12.;
            if valor_player::is_network_source(&item.file_path) {
                draw_svg_icon(ui.painter(), pos2(x + 8., line1_y), 16., tk.accent_main, "streaming");
                x += 22.;
            }
            let right_reserve = if w > 460. { 88. } else { 8. };
            let avail_w = (trakt_btn.left() - x - right_reserve).max(40.);
            let kind_lbl = history_kind_label(item);
            let kind_reserve = if w > 460. { 58. } else { 0. };
            let display_title = history_display_title(item);
            let title_g = layout_single_line_ellipsis(
                ui.ctx(),
                &display_title,
                font_outfit_regular(14.5),
                tk.fg_2,
                (avail_w - kind_reserve).max(20.),
            );
            let title_end_x = x + title_g.size().x;
            ui.painter().galley(pos2(x, line1_y - title_g.size().y * 0.5), title_g, tk.fg_2);
            if w > 460. {
                let kind_bg = if item.kind == MediaKind::Show {
                    tk.bg_accent_bright
                } else {
                    tk.bg_a1
                };
                let kind_border = if item.kind == MediaKind::Show {
                    tk.accent_main
                } else {
                    tk.divider_dim
                };
                let kind_fg = if item.kind == MediaKind::Show {
                    tk.accent_main
                } else {
                    tk.fg_a2
                };
                paint_chip(ui, title_end_x + 8., line1_y, kind_lbl, kind_bg, kind_border, kind_fg);
            }
            let links_w = (if tmdb_url(item).is_some() { 52. } else { 0. })
                + (if imdb_url(item).is_some() { 50. } else { 0. });
            let status_g = layout_single_line_ellipsis(
                ui.ctx(),
                &status,
                font_outfit_regular(12.),
                tk.fg_a2,
                (avail_w - links_w).max(20.),
            );
            let mut meta_x = x + status_g.size().x + 8.;
            ui.painter().galley(pos2(x, line2_y - status_g.size().y * 0.5), status_g, tk.fg_a2);

            let mut link_clicked = false;
            if w > 460. {
                for (label, url_opt, id_tag) in [
                    ("TMDB", tmdb_url(item), "tmdb_link"),
                    ("IMDb", imdb_url(item), "imdb_link"),
                ] {
                    let Some(url) = url_opt else { continue };
                    if meta_x + 48. > trakt_btn.left() - right_reserve {
                        break;
                    }
                    let chip_g = ui.painter().layout_no_wrap(
                        label.to_owned(),
                        crate::skins::vlc::fonts::inter_medium(10.5),
                        tk.fg_a2,
                    );
                    let chip_r = Rect::from_min_size(pos2(meta_x, line2_y - 9.), vec2(chip_g.size().x + 12., 18.));
                    let resp = ui
                        .interact(chip_r, ui.scope_id().with((id_tag, item.id)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("Open on {label}"));
                    let active = resp.hovered();
                    paint_chip(
                        ui,
                        meta_x,
                        line2_y,
                        label,
                        if active { tk.bg_a1 } else { tk.bg_b2 },
                        if active { tk.accent_main } else { tk.divider_dim },
                        if active { tk.accent_main } else { tk.fg_a2 },
                    );
                    if resp.clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                        link_clicked = true;
                    }
                    meta_x = chip_r.right() + 6.;
                }
            }

            let hit = ui.interact(play, ui.scope_id().with(("watch", item.id)), Sense::click());
            if w > 460. {
                ui.painter().text(
                    trakt_btn.left_center() - vec2(14., 0.),
                    Align2::RIGHT_CENTER,
                    item.last_watched.format("%H:%M").to_string(),
                    font_outfit_regular(13.),
                    tk.fg_a2,
                );
            }
            match target {
                Ok(path) => {
                    if !link_clicked && hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        action = ShellAction::PlayMediaFromMiniBar {
                            path,
                            start_secs: if finished {
                                0.
                            } else {
                                item.paused_at_secs as f64
                            },
                            audio_only: false,
                        };
                    }
                }
                Err(reason) => {
                    let pill = Rect::from_center_size(
                        trakt_btn.left_center() - vec2(if w > 460. { 112. } else { 52. }, 0.),
                        vec2(88., 24.),
                    );
                    crate::design_tokens::paint_dashed_border(
                        ui.painter(),
                        pill,
                        4.,
                        3.,
                        Stroke::new(1., tk.divider_bright),
                    );
                    ui.painter().text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        if reason == "Missing" { "File missing" } else { reason },
                        crate::skins::vlc::fonts::inter_regular(11.5),
                        tk.fg_a2,
                    );
                    hit.on_hover_text(reason);
                }
            }
            let trakt_tip = if !trakt_connected {
                "Connect Trakt to mark watched"
            } else if item.trakt_watched {
                "Watched on Trakt"
            } else {
                "Mark watched on Trakt"
            };
            let trakt_resp = ui
                .interact(
                    trakt_btn,
                    ui.scope_id().with(("trakt", item.id)),
                    if trakt_connected {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                )
                .on_hover_text(trakt_tip);
            if trakt_connected && trakt_resp.hovered() {
                ui.painter().rect_filled(trakt_btn, 4, tk.bg_a1);
            }
            let trakt_col = if !trakt_connected {
                tk.fg_a4
            } else if item.trakt_watched || trakt_resp.hovered() {
                tk.accent_main
            } else {
                tk.fg_a2
            };
            draw_svg_icon(
                ui.painter(),
                trakt_btn.center(),
                18.,
                trakt_col,
                if item.trakt_watched {
                    "check-active"
                } else {
                    "check-selected"
                },
            );
            if trakt_connected && trakt_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = state.history_ui.request_watch(
                    trakt::TraktMarkPayload {
                        fingerprint: item.fingerprint.clone(),
                        title: item.title.clone(),
                        season_number: item.season_number,
                        episode_number: item.episode_number,
                        imdb_id: item.imdb_id.clone(),
                        tmdb_id: item.tmdb_id,
                    },
                    item.trakt_watched,
                );
            }
            let remove_resp = ui
                .interact(remove, ui.scope_id().with(("remove", item.id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Remove from history");
            if remove_resp.hovered() {
                ui.painter().rect_filled(remove, 4, tk.bg_a1);
            }
            draw_svg_icon(
                ui.painter(),
                remove.center(),
                18.,
                if remove_resp.hovered() {
                    Color32::from_rgb(0xE0, 0x52, 0x52)
                } else {
                    tk.fg_a2
                },
                "close",
            );
            if remove_resp.clicked() {
                action = remove_entry(state, item);
            }
            ui.painter()
                .hline(r.x_range(), r.bottom(), Stroke::new(1., tk.divider_dim));
        }
        ui.add_space(15.);
    }
    action
}

#[test]
fn vlc_history_formats_episode_and_external_links() {
    let base = HistoryItem {
        id: 1,
        session_id: "s1".into(),
        fingerprint: "fp1".into(),
        title: "The Riot".into(),
        episode: None,
        plays: 1,
        watched_secs: 600,
        duration_secs: 2400,
        paused_at_secs: 600,
        progress: 0.25,
        file_path: PathBuf::new(),
        parent_folder_str: String::new(),
        rating: None,
        marked_done: false,
        trakt_watched: false,
        day: Local::now().date_naive(),
        imdb_id: Some("tt1234567".into()),
        tmdb_id: Some(4242),
        season_number: Some(1),
        episode_number: Some(3),
        kind: MediaKind::Show,
        overview: String::new(),
        backdrop_path: None,
        poster_path: None,
        thumbnail_path: None,
        width: None,
        height: None,
        video_codec: None,
        audio_codec: None,
        source_label: String::new(),
        series_key: None,
        last_watched: Local::now(),
        sessions: Vec::new(),
        episode_title: Some("Signal".into()),
    };
    assert_eq!(history_kind_label(&base), "Series");
    assert_eq!(history_display_title(&base), "The Riot · S01E03");
    assert_eq!(
        tmdb_url(&base).as_deref(),
        Some("https://www.themoviedb.org/tv/4242/season/1/episode/3")
    );
    assert_eq!(
        imdb_url(&base).as_deref(),
        Some("https://www.imdb.com/title/tt1234567/")
    );

    let mut bad = base.clone();
    bad.kind = MediaKind::Movie;
    bad.season_number = None;
    bad.episode_number = None;
    bad.imdb_id = Some("tt123/../../evil".into());
    assert_eq!(history_kind_label(&bad), "Movie");
    assert_eq!(history_display_title(&bad), "The Riot");
    assert_eq!(
        tmdb_url(&bad).as_deref(),
        Some("https://www.themoviedb.org/movie/4242")
    );
    assert!(imdb_url(&bad).is_none());
}

#[test]
fn calendar_is_visible_and_opens_date_picker() {
    let ctx = egui::Context::default();
    let mut state = ShellState::new();
    let mut button = Rect::NOTHING;
    for frame in 0..3 {
        let mut events = Vec::new();
        if frame > 0 {
            events.push(egui::Event::PointerMoved(button.center()));
            events.push(egui::Event::PointerButton {
                pos: button.center(), button: egui::PointerButton::Primary,
                pressed: frame == 1, modifiers: Default::default(),
            });
        }
        let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            button = header(ui, &mut state, 640.).0;
        });
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect == button.shrink(6.) && r.stroke.color.a() > 0 && r.stroke.width > 0.)));
    }
    assert!(state.history_ui.date_picker_open);
}

#[test]
fn vlc_history_draws_dated_entries() {
    let ctx = egui::Context::default();
    let mut state = ShellState::new();
    state.settings.skin_id = "vlc".into();
    let now = chrono::Utc::now();
    let sessions = [WatchSession {
        id: "test".into(),
        fingerprint: "test".into(),
        item_title: "Night Crossing".into(),
        collection_id: None,
        start_time: now - chrono::Duration::minutes(5),
        end_time: now,
        start_pos_secs: 0.,
        end_pos_secs: 300.,
        completed: false,
        stopped_early: true,
    }];
    let mut textures = LruTextureCache::new();
    for width in [540., 1280.] {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 720.))),
                ..Default::default()
            },
            |ui| {
                render_history_page(ui, &mut textures, &mut state, &sessions, &[]);
            },
        );
        out.textures_delta.clear();
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(
            labels.contains(&"Watch history") && labels.contains(&"Night Crossing"),
            "{labels:?}"
        );
    }
}

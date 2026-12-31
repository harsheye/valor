use super::*;
use crate::skins::vlc::{icons::draw_svg_icon, palette};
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
    let narrow = w < 760.;
    let (r, _) = ui.allocate_exact_size(vec2(w, if narrow { 102. } else { 54. }), Sense::hover());
    let mut left = ui.new_child(
        egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + vec2(0., 9.), vec2(156., 36.))),
    );
    if crate::shell::vlc::back_button(&mut left, "Watch history") {
        state.selected_nav = crate::shell_state::NavItem::Home;
    }
    let y = if narrow { r.top() + 27. } else { r.bottom() - 27. };
    let clear = Rect::from_center_size(pos2(r.right() - 56., y), vec2(112., 32.));
    let mut buttons = ui.new_child(egui::UiBuilder::new().max_rect(clear));
    if danger_button(&mut buttons, 112., "Clear history").clicked() {
        state.history_ui.clear_confirm_open = true;
    }
    let calendar = Rect::from_center_size(clear.left_center() - vec2(22., 0.), vec2(32., 32.));
    draw_svg_icon(ui.painter(), calendar.center(), 20., tk.fg_a1, "recent");
    if ui
        .interact(calendar, ui.scope_id().with("date"), Sense::click())
        .on_hover_text("Pick a date")
        .clicked()
    {
        state.history_ui.date_picker_open = !state.history_ui.date_picker_open;
    }
    let search_w = if narrow { 170. } else { 220. };
    let search = Rect::from_min_max(
        pos2((calendar.left() - search_w - 8.).max(r.left() + if narrow { 156. } else { 0. }), y - 16.),
        pos2(calendar.left() - 8., y + 16.),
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
    // Filter tabs: All / Stopped early / Finished
    let tabs = [
        (HistoryFilterPill::All, "All", 44.),
        (HistoryFilterPill::StoppedEarly, "Stopped early", 112.),
        (HistoryFilterPill::Finished, "Finished", 74.),
    ];
    let tab_y = if narrow { r.bottom() - 24. } else { y };
    let mut tab_x = if narrow { r.left() } else { r.left() + 168. };
    for (filter, name, tw) in tabs {
        if !narrow && tab_x + tw > search.left() - 10. {
            break;
        }
        let tr = Rect::from_center_size(pos2(tab_x + tw * 0.5, tab_y), vec2(tw, 30.));
        let active = state.history_filter == filter;
        let resp = ui
            .interact(tr, ui.scope_id().with(("hist_tab", name)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if active {
            ui.painter().rect_filled(tr, 4, tk.bg_a1);
            ui.painter().hline(
                (tr.left() + 6.)..=(tr.right() - 6.),
                tr.bottom(),
                Stroke::new(2., tk.accent_main),
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(tr, 4, tk.bg_a4);
        }
        ui.painter().text(
            tr.center(),
            Align2::CENTER_CENTER,
            name,
            crate::skins::vlc::fonts::inter_regular(13.),
            if active { tk.fg_1 } else { tk.fg_a2 },
        );
        if resp.clicked() {
            state.history_filter = filter;
        }
        tab_x += tw + 4.;
    }
    ui.painter()
        .hline(r.x_range(), r.bottom(), Stroke::new(1., tk.divider_dim));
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
            if crate::skins::vlc::components::button(&mut cancel_ui, &tk, 108., None, "Cancel", false)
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
        ui.label(egui::RichText::new(heading).size(16.).color(tk.fg_2));
        ui.add_space(8.);
        for item in entries {
            let (r, _) = ui.allocate_exact_size(vec2(w, 72.), Sense::hover());
            ui.add_space(6.);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let remove = Rect::from_center_size(r.right_center() - vec2(18., 0.), vec2(32., 32.));
            let trakt_btn = remove.translate(vec2(-36., 0.));
            let trakt_connected = !state.settings.trakt_access_token.trim().is_empty();
            let play = Rect::from_min_max(r.min, pos2(trakt_btn.left(), r.bottom()));
            let hit = ui.interact(play, ui.scope_id().with(("watch", item.id)), Sense::click());
            ui.painter().rect_filled(
                r,
                CornerRadius::same(8),
                if hit.hovered() { tk.bg_a4 } else { tk.bg_a2 },
            );
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(8),
                Stroke::new(1., if hit.hovered() { tk.divider_bright } else { tk.divider_dim }),
                egui::StrokeKind::Inside,
            );
            let cover = Rect::from_min_size(
                r.min + vec2(6., 10.),
                vec2(if w < 460. { 56. } else { 90. }, 50.),
            );
            let image = [&item.thumbnail_path, &item.backdrop_path, &item.poster_path]
                .into_iter()
                .flatten()
                .find(|p| p.is_file());
            if let Some(tex) = image.and_then(|path| {
                textures.get_or_request(ui.ctx(), &path.to_string_lossy(), Some(path))
            }) {
                crate::design_tokens::paint_cover_image(ui, tex, cover, CornerRadius::same(4));
            } else {
                ui.painter().rect_filled(cover, 4, tk.bg_a1);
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
            let x = cover.right() + 12.;
            let target = item.resolve_resume_target(
                &state.live_temp_links,
                &state.saved_torrent_links,
                chrono::Utc::now().timestamp(),
            );
            let finished = item.marked_done || progress >= 0.9;
            let status = if finished {
                "Finished".into()
            } else {
                format!("{} watched", format_duration_short(item.watched_secs))
            };
            let mut x=x;
            if valor_player::is_network_source(&item.file_path) {
                draw_svg_icon(ui.painter(),pos2(x+8.,r.center().y-10.),16.,tk.accent_main,"streaming");
                x+=22.;
            }
            let max_w = (trakt_btn.left() - x - if w > 460. { 82. } else { 6. }).max(1.);
            for (label, y, size, col) in [
                (&item.title, r.center().y - 18., 14., tk.fg_2),
                (&status, r.center().y + 3., 12., tk.fg_a2),
            ] {
                let text = layout_single_line_ellipsis(
                    ui.ctx(),
                    label,
                    font_outfit_regular(size),
                    col,
                    max_w,
                );
                ui.painter().galley(pos2(x, y), text, col);
            }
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
                    if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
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
                        trakt_btn.left_center() - vec2(if w > 460. { 108. } else { 52. }, 0.),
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

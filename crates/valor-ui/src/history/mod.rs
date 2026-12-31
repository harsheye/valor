//! History pages, split by theme.
//!
//! - Classic design (default): `render_history_page` in this module —
//!   the pre-overhaul page restored from `e7fef41` (heatmap card,
//!   Watch activity toolbar, day-grouped rows).
//! - Netflix design: `netflix::render_history_page` — the heatmap/
//!   analytics redesign, used only when the `netflix` skin is active.
//!
//! The shell dispatches between the two on `settings.skin_id`.

mod vlc;
pub mod data;
pub mod heatmap;
pub mod heatmap_classic;
pub mod netflix;
pub mod row;
pub mod row_classic;
pub mod trakt;

pub use netflix::BookmarkRequest;

use crate::cnx_theme::{font_outfit_medium, font_outfit_regular, font_outfit_semibold};
use crate::history::data::{
    format_duration_short, DayGroup, HistoryItem, HistoryState,
};
use crate::history::heatmap_classic::{heatmap_card_height, render_heatmap_card, HeatmapOutcome};
use crate::history::row_classic::{measure_row_height, render_history_row, RowOutcome};
use crate::history::heatmap::RangeKind;
use crate::history::trakt::TraktHistoryState;
use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::texture_cache::LruTextureCache;
use crate::ui_kit::{
    layout_single_line_ellipsis, tokens, DebugOverlayState, Popover, Segmented, TextButton, Toast,
    ToastOutcome, ToastState,
};
use crate::view_models::HistoryFilterPill;
use chrono::{Datelike, Local, NaiveDate};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Key, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use std::collections::HashSet;
use std::sync::Arc;
use valor_core::models::{MediaItem, WatchSession};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoryLayout {
    pub rail_w: f32,
    pub toolbar_h: f32,
    pub content_pad_x: f32,
    pub inner_max_w: f32,
    pub show_progress_col: bool,
    pub show_trakt_label: bool,
    pub show_toolbar_pills: bool,
    pub show_file_btn: bool,
    pub filter_below_search: bool,
}

pub fn compute_layout(win_w: f32, scale: f32) -> HistoryLayout {
    let logical_w = win_w / scale.max(0.5);
    let compact = logical_w < 760.0;
    let (rail, padding, inner) = if logical_w >= 1100.0 {
        (60.0, 32.0, 980.0)
    } else if !compact {
        (60.0, 24.0, (logical_w - 108.0).clamp(320.0, 980.0))
    } else {
        (52.0, 16.0, (logical_w - 84.0).max(200.0))
    };
    HistoryLayout {
        rail_w: rail * scale,
        toolbar_h: 52.0 * scale,
        content_pad_x: padding * scale,
        inner_max_w: inner * scale,
        show_progress_col: !compact,
        show_trakt_label: logical_w >= 480.0,
        show_toolbar_pills: !compact,
        show_file_btn: !compact,
        filter_below_search: compact,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaFilter {
    #[default]
    All,
    Shows,
    Movies,
    Videos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKind {
    #[default]
    Newest,
    Oldest,
    Title,
    Duration,
    Progress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusFilter {
    #[default]
    Any,
    Completed,
    InProgress,
}

#[derive(Debug, Default)]
pub struct HistoryUiState {
    pub selected_year: Option<i32>,
    pub removed_session_ids: HashSet<String>,
    pub trakt: TraktHistoryState,
    pub repeat_watch: Option<trakt::TraktMarkPayload>,
    pub toast: Option<ToastState>,
    pub date_picker_open: bool,
    pub date_picker_ym: Option<(i32, u32)>,
    pub clear_confirm_open: bool,
    pub export_menu_open: bool,
    pub filters_open: bool,
    pub debug: DebugOverlayState,
    pub cached_snapshot: Option<Arc<HistoryState>>,
    pub cached_revision: u64,
    pub durations: std::collections::HashMap<String,u32>,
    pub duration_revision: Option<(u64,usize)>,
    pub cached_key: (usize, usize, i32, bool, usize, usize, usize),
    // new redesign state
    pub media_filter: MediaFilter,
    pub sort: SortKind,
    pub status_filter: StatusFilter,
    pub min_duration_secs: u32,
    pub range: RangeKind,
    pub bookmarks: HashSet<String>,
    pub analytics_open: bool,
}

impl HistoryUiState {
    pub(crate) fn request_watch(&mut self, payload: trakt::TraktMarkPayload, watched: bool) -> ShellAction {
        if self.trakt.pending.contains(&payload.fingerprint) {
            return ShellAction::None;
        }
        if watched || self.trakt.watched_keys.contains(&payload.fingerprint)
            || self.trakt.confirmed_marks.contains(&payload.fingerprint)
        {
            self.repeat_watch = Some(payload);
            return ShellAction::None;
        }
        self.trakt.pending.insert(payload.fingerprint.clone());
        ShellAction::MarkTraktWatched(payload)
    }
}

enum FlatRow<'a> {
    DayHeader {
        group: &'a DayGroup,
        filtered_videos: usize,
    },
    Item(&'a HistoryItem),
}

pub fn render_history_page(
    outer_ui: &mut Ui,
    _textures: &mut LruTextureCache,
    state: &mut ShellState,
    sessions: &[WatchSession],
    items: &[MediaItem],
) -> ShellAction {
    crate::cnx_theme::install_cnx_fonts(outer_ui.ctx());
    let scale = 1.0_f32;
    let available = outer_ui.max_rect();
    let mut action = ShellAction::None;

    if outer_ui.input(|i| i.key_pressed(Key::Escape)) {
        if state.history_ui.date_picker_open {
            state.history_ui.date_picker_open = false;
        } else if state.history_ui.clear_confirm_open {
            state.history_ui.clear_confirm_open = false;
        } else if state.history_selected_day.is_some() {
            state.history_selected_day = None;
        } else if !state.history_search.is_empty() {
            state.history_search.clear();
        }
    }

    let reason = if outer_ui.input(|i| !i.events.is_empty()) {
        "input"
    } else {
        "data"
    };
    state.history_ui.debug.begin_frame(outer_ui.ctx(), reason);

    // The shell paints one continuous gradient across the sidebar and History.
    // Only the sticky header needs an opaque backing over scrolling rows.
    let pal = crate::ui_kit::palette(outer_ui.ctx());

    let win_w = outer_ui.ctx().content_rect().width();
    let layout = compute_layout(win_w, scale);
    state.history_ui.debug.track("history_page", available);

    let current_year = Local::now().date_naive().year();
    let selected_year = state.history_ui.selected_year.unwrap_or(current_year);
    let trakt_connected = !state.settings.trakt_access_token.is_empty();

    let cache_key = (
        sessions.len(),
        items.len(),
        selected_year,
        trakt_connected,
        state.history_ui.removed_session_ids.len(),
        state.history_ui.trakt.confirmed_marks.len()
            + state.history_ui.trakt.watched_keys.len(),
        state.tmdb_series_cache.len(),
    );
    if state.history_ui.cached_snapshot.is_none() || state.history_ui.cached_key != cache_key || state.history_ui.cached_revision != state.data_revision {
        state.history_ui.cached_revision = state.data_revision;
        let snap = data::snapshot_with_durations(
            sessions,
            items,
            &state.tmdb_series_cache,
            &state.tmdb_library_details,
            &state.history_ui.trakt.watched_keys,
            &state.history_ui.trakt.confirmed_marks,
            &state.history_ui.removed_session_ids,
            selected_year,
            trakt_connected,
            &state.history_ui.durations,
        );
        state.history_ui.cached_snapshot = Some(snap);
        state.history_ui.cached_key = cache_key;
    }
    let snapshot = state.history_ui.cached_snapshot.clone().unwrap();

    let vlc = state.settings.skin_id == "vlc";
    if vlc { outer_ui.painter().rect_filled(available, 0, crate::skins::vlc::palette(outer_ui).tokens.bg_b1); }
    let pad_top = if vlc { 0. } else { 26.0 * scale };
    let pad_bottom = 60.0 * scale;
    let col_w = (available.width() - layout.content_pad_x * 2.0)
        .min(layout.inner_max_w)
        .max(200.0 * scale);
    let col_w = if vlc {
        (available.width() - 64.).min(780.).max(200.)
    } else {
        col_w
    };
    let side_pad = if vlc {
        ((available.width() - col_w) * 0.5).max(32.)
    } else {
        ((available.width() - col_w) * 0.5).max(layout.content_pad_x)
    };

    let mut scroll_ui = outer_ui.new_child(egui::UiBuilder::new().max_rect(available));
    scroll_ui.shrink_clip_rect(available);
    let orig_visuals = scroll_ui.visuals().clone();
    crate::ui_helpers::apply_slim_dark_scrollbar_style(scroll_ui.style_mut());

    let mut date_btn_rect: Option<Rect> = None;
    let mut clear_btn_rect: Option<Rect> = None;

    let scroll_out = egui::ScrollArea::vertical()
        .id_salt("cnx_history_scroll")
        .auto_shrink([false; 2])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(&mut scroll_ui, |ui| {
            *ui.visuals_mut() = orig_visuals.clone();
            ui.add_space(pad_top);
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(
                    vec2(col_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(col_w);

                        let vlc = state.settings.skin_id == "vlc";
                        if !vlc {
                        let hm_h = heatmap_card_height(scale);
                        let (_, hm_rect) = ui.allocate_space(vec2(col_w, hm_h));
                        state.history_ui.debug.track("heatmap_card", hm_rect);
                        let mut hm_ui = ui.new_child(egui::UiBuilder::new().max_rect(hm_rect).id_salt("hm_card_child"));
                        match render_heatmap_card(
                            &mut hm_ui,
                            hm_rect,
                            &snapshot.heatmap_counts,
                            snapshot.total_sessions_year,
                            selected_year,
                            state.history_selected_day,
                            scale,
                        ) {
                            HeatmapOutcome::SelectYear(yr) => {
                                state.history_ui.selected_year = Some(yr);
                                state.history_selected_day = None;
                            }
                            HeatmapOutcome::ToggleDay(d) => {
                                if state.history_selected_day == Some(d) {
                                    state.history_selected_day = None;
                                } else {
                                    state.history_selected_day = Some(d);
                                }
                            }
                            HeatmapOutcome::None => {}
                        }

                        }
                        if !vlc {ui.add_space(30.0 * scale); }
                        let (d_rect, c_rect) =
                            if vlc {vlc::header(ui,state,col_w)} else {render_watch_toolbar(ui, state, col_w, &layout, scale)};
                        date_btn_rect = Some(d_rect);
                        clear_btn_rect = Some(c_rect);
                        ui.add_space(18.0 * scale);

                        let search_q = state.history_search.trim().to_lowercase();
                        let filtered_groups: Vec<(&DayGroup, Vec<&HistoryItem>)> = snapshot
                            .day_groups
                            .iter()
                            .filter(|g| {
                                state.history_selected_day.is_none_or(|d| g.date == d)
                            })
                            .filter_map(|g| {
                                let matched: Vec<&HistoryItem> = g
                                    .items
                                    .iter()
                                    .filter(|item| {
                                        let seg_ok = match state.history_filter {
                                            HistoryFilterPill::All => true,
                                            HistoryFilterPill::StoppedEarly => {
                                                !item.marked_done && item.progress < 0.90
                                            }
                                            HistoryFilterPill::Finished => {
                                                item.marked_done || item.progress >= 0.90
                                            }
                                            _ => true,
                                        };
                                        let q_ok = search_q.is_empty()
                                            || item.title.to_lowercase().contains(&search_q)
                                            || item
                                                .parent_folder_str
                                                .to_lowercase()
                                                .contains(&search_q);
                                        let media_ok = true;
                                        seg_ok && q_ok && media_ok
                                    })
                                    .collect();
                                if matched.is_empty() {
                                    None
                                } else {
                                    Some((g, matched))
                                }
                            })
                            .collect();

                        if vlc && !filtered_groups.is_empty() {
                            action=vlc::timeline(ui,col_w,&filtered_groups,state,_textures);
                        } else if filtered_groups.is_empty() {
                            let empty_msg = match state.history_filter {
                                HistoryFilterPill::Finished => {
                                    "Nothing finished yet. Keep watching to the credits."
                                }
                                _ => "No sessions match. Clear the filters to see everything.",
                            };
                            let (er, _) = ui.allocate_exact_size(
                                vec2(col_w, 100.0 * scale),
                                Sense::hover(),
                            );
                            let g = layout_single_line_ellipsis(
                                ui.ctx(),
                                empty_msg,
                                font_outfit_regular(13.0 * scale),
                                tokens::TEXT_2,
                                col_w - 32.0 * scale,
                            );
                            ui.painter().galley(
                                pos2(er.center().x - g.size().x * 0.5, er.center().y - g.size().y * 0.5),
                                g,
                                tokens::TEXT_2,
                            );
                        } else {
                            let mut flat: Vec<FlatRow<'_>> = Vec::new();
                            let mut header_offsets: Vec<(f32, &DayGroup, usize)> = Vec::new();
                            let hdr_h = 62.0 * scale;
                            let row_h = measure_row_height(scale);
                            let mut cur_y = 0.0f32;

                            for (g, matched) in &filtered_groups {
                                let mut uniq = HashSet::new();
                                for it in matched {
                                    uniq.insert(it.fingerprint.as_str());
                                }
                                let vid_count = uniq.len();
                                header_offsets.push((cur_y, g, vid_count));
                                flat.push(FlatRow::DayHeader {
                                    group: g,
                                    filtered_videos: vid_count,
                                });
                                cur_y += hdr_h;
                                for it in matched {
                                    flat.push(FlatRow::Item(it));
                                    cur_y += row_h;
                                }
                            }

                            let (_, list_rect) = ui.allocate_space(vec2(col_w, cur_y));
                            let clip = ui.clip_rect();
                            let vis_top = clip.min.y;
                            let vis_bottom = clip.max.y;

                            let mut y = list_rect.min.y;
                            for (row_i, entry) in flat.iter().enumerate() {
                                let h = match entry {
                                    FlatRow::DayHeader { .. } => hdr_h,
                                    FlatRow::Item(_) => row_h,
                                };
                                if y + h >= vis_top && y <= vis_bottom {
                                    let r = Rect::from_min_size(pos2(list_rect.min.x, y), vec2(col_w, h));
                                    let mut item_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(r)
                                            .id_salt(("hist_row", row_i)),
                                    );
                                    match entry {
                                        FlatRow::DayHeader {
                                            group,
                                            filtered_videos,
                                        } => {
                                            render_day_header(
                                                &mut item_ui,
                                                r,
                                                group,
                                                *filtered_videos,
                                                scale,
                                            );
                                        }
                                        FlatRow::Item(item) => {
                                            match render_history_row(
                                                &mut item_ui,
                                                r,
                                                item,
                                                state,
                                                trakt_connected,
                                                state.history_ui.trakt.pending.contains(&item.fingerprint),
                                                layout.show_progress_col,
                                                layout.show_trakt_label,
                                                scale,
                                            ) {
                                                RowOutcome::Resume { path, start_secs } => {
                                                    action = ShellAction::PlayMediaFromMiniBar {
                                                        path,
                                                        start_secs,
                                                        audio_only: false,
                                                    };
                                                }
                                                RowOutcome::RemoveSession { session_id, title } => {
                                                    state
                                                        .history_ui
                                                        .removed_session_ids
                                                        .insert(session_id.clone());
                                                    state.history_ui.toast = Some(ToastState {
                                                        message: format!("Removed {title}"),
                                                        action_label: Some("Undo".to_string()),
                                                        undo_session_id: Some(session_id.clone()),
                                                        expires_at: std::time::Instant::now()
                                                            + std::time::Duration::from_secs(5),
                                                    });
                                                    action = ShellAction::DeleteHistorySession(
                                                        session_id,
                                                    );
                                                }
                                                RowOutcome::OpenSource(url) => action = ShellAction::OpenHistorySource(url),
                                                RowOutcome::OpenFolder {
                                                    file_path,
                                                    folder_str,
                                                } => {
                                                    if !open_folder_in_os(&file_path, &folder_str) {
                                                        state.history_ui.toast = Some(ToastState {
                                                            message: "Folder not found".to_string(),
                                                            action_label: None,
                                                            undo_session_id: None,
                                                            expires_at: std::time::Instant::now()
                                                                + std::time::Duration::from_secs(4),
                                                        });
                                                    }
                                                }
                                                RowOutcome::MarkTrakt(payload) => {
                                                    action = state.history_ui.request_watch(payload, item.trakt_watched);
                                                }
                                                RowOutcome::None => {}
                                            }
                                        }
                                    }
                                }
                                y += h;
                            }

                            if let Some(&(_, sticky_grp, sticky_vids)) = header_offsets
                                .iter()
                                .rev()
                                .find(|&&(off, _, _)| list_rect.min.y + off < vis_top)
                            {
                                let sticky_rect = Rect::from_min_size(
                                    pos2(list_rect.min.x, vis_top),
                                    vec2(col_w, hdr_h),
                                );
                                ui.painter().rect_filled(
                                    sticky_rect,
                                    CornerRadius::ZERO,
                                    pal.bg,
                                );
                                render_day_header(
                                    ui,
                                    sticky_rect,
                                    sticky_grp,
                                    sticky_vids,
                                    scale,
                                );
                            }
                        }
                    },
                );
            });
            ui.add_space(pad_bottom);
        });
    let _ = scroll_out;

    if state.history_ui.date_picker_open {
        if let Some(d_rect) = date_btn_rect {
            render_date_picker_popover(outer_ui, state, d_rect, available, &snapshot, scale);
        }
    }
    if state.history_ui.clear_confirm_open {
        if let Some(c_rect) = clear_btn_rect {
            let clear_act = if vlc {
                vlc::clear_confirm(outer_ui, state, c_rect, available)
            } else {
                render_clear_confirm_popover(outer_ui, state, c_rect, available, scale)
            };
            if let Some(clear_act) = clear_act {
                action = clear_act;
            }
        }
    }

    let toast_outcome = if vlc {
        vlc::show_toast(outer_ui, available, &mut state.history_ui.toast)
    } else {
        Toast::show(outer_ui, available, &mut state.history_ui.toast, scale)
    };
    if let ToastOutcome::Undo(session_id) = toast_outcome {
        state.history_ui.removed_session_ids.remove(&session_id);
        action = ShellAction::UndoDeleteHistorySession(session_id);
    }

    state.history_ui.debug.paint(outer_ui, available, scale);

    action
}

fn render_watch_toolbar(
    ui: &mut Ui,
    state: &mut ShellState,
    col_w: f32,
    layout: &HistoryLayout,
    scale: f32,
) -> (Rect, Rect) {
    let h = 34.0 * scale;
    let gap = 10.0 * scale;

    let seg_opts = ["All", "Stopped early", "Finished"];
    let active_seg = match state.history_filter {
        HistoryFilterPill::StoppedEarly => 1,
        HistoryFilterPill::Finished => 2,
        _ => 0,
    };
    let seg = Segmented::new(&seg_opts, active_seg);
    let seg_w = seg.measure_width(ui.ctx(), scale);

    let row_h = if layout.filter_below_search {
        h * 2.0 + 10.0 * scale
    } else {
        h
    };
    let (_, tb_rect) = ui.allocate_space(vec2(col_w, row_h));
    let mut tb_ui = ui.new_child(egui::UiBuilder::new().max_rect(tb_rect).id_salt("watch_tb_child"));
    let ui = &mut tb_ui;

    let pal = crate::ui_kit::palette(ui.ctx());
    let mut x = tb_rect.min.x;
    let y = tb_rect.min.y;

    let g_title = layout_single_line_ellipsis(
        ui.ctx(),
        "Watch activity",
        font_outfit_semibold(17.0 * scale),
        pal.text,
        200.0 * scale,
    );
    ui.painter().galley(
        pos2(x, y + (h - g_title.size().y) * 0.5),
        g_title.clone(),
        pal.text,
    );
    x += g_title.size().x + gap;

    if let Some(sel_day) = state.history_selected_day {
        let chip_txt = format!("{}  ×", sel_day.format("%d %b %Y"));
        let g_chip = layout_single_line_ellipsis(
            ui.ctx(),
            &chip_txt,
            font_outfit_medium(12.0 * scale),
            pal.accent,
            140.0 * scale,
        );
        let cw = g_chip.size().x + 20.0 * scale;
        let chip_r = Rect::from_min_size(pos2(x, y + 3.0 * scale), vec2(cw, 28.0 * scale));
        let c_resp = ui.allocate_rect(chip_r, Sense::click()).on_hover_text("Clear day filter");
        if c_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        ui.painter().rect_filled(
            chip_r,
            CornerRadius::same((9.0 * scale).round() as u8),
            pal.accent_tint,
        );
        ui.painter().galley(
            pos2(chip_r.center().x - g_chip.size().x * 0.5, chip_r.center().y - g_chip.size().y * 0.5),
            g_chip,
            pal.accent,
        );
        if c_resp.clicked() {
            state.history_selected_day = None;
        }
        x += cw + gap;
    }

    let pick_btn = TextButton::primary_accent("Pick date");
    let pick_w = pick_btn.measure_width(ui.ctx(), 14.0, scale);
    let date_btn_rect = Rect::from_min_size(pos2(x, y), vec2(pick_w, h));
    if pick_btn.show(ui, date_btn_rect, scale).clicked() {
        state.history_ui.date_picker_open = !state.history_ui.date_picker_open;
        state.history_ui.clear_confirm_open = false;
    }
    x += pick_w + gap;

    let clear_btn = TextButton::danger_subtle("Clear history");
    let clear_w = clear_btn.measure_width(ui.ctx(), 14.0, scale);
    let clear_btn_rect = Rect::from_min_size(pos2(x, y), vec2(clear_w, h));
    if clear_btn.show(ui, clear_btn_rect, scale).clicked() {
        state.history_ui.clear_confirm_open = !state.history_ui.clear_confirm_open;
        state.history_ui.date_picker_open = false;
    }
    x += clear_w + gap;

    let right_limit = if layout.filter_below_search {
        tb_rect.max.x
    } else {
        (tb_rect.max.x - seg_w - gap).max(x + 80.0 * scale)
    };
    let search_w = (190.0 * scale).min((right_limit - x).max(80.0 * scale));
    let search_rect = Rect::from_min_size(pos2(x, y), vec2(search_w, h));
    ui.painter().rect(
        search_rect,
        CornerRadius::same((11.0 * scale).round() as u8),
        pal.card,
        Stroke::new(1.0, pal.line),
        StrokeKind::Inside,
    );
    let gc = pos2(search_rect.min.x + 16.0 * scale, search_rect.center().y);
    ui.painter().circle_stroke(gc - vec2(1.0, 1.0) * scale, 4.5 * scale, Stroke::new(1.5 * scale, pal.text_3));
    ui.painter().line_segment(
        [gc + vec2(2.3, 2.3) * scale, gc + vec2(5.5, 5.5) * scale],
        Stroke::new(1.5 * scale, pal.text_3),
    );
    let edit_rect = Rect::from_min_max(
        pos2(search_rect.min.x + 30.0 * scale, search_rect.min.y + 4.0 * scale),
        pos2(search_rect.max.x - 10.0 * scale, search_rect.max.y - 4.0 * scale),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    edit_ui.add(
        egui::TextEdit::singleline(&mut state.history_search)
            .hint_text(
                egui::RichText::new("Search title")
                    .font(font_outfit_regular(13.0 * scale))
                    .color(tokens::TEXT_3),
            )
            .font(font_outfit_regular(13.0 * scale))
            .text_color(tokens::TEXT)
            .frame(egui::Frame::NONE),
    );

    let seg_rect = if layout.filter_below_search {
        Rect::from_min_size(pos2(tb_rect.min.x, y + h + 10.0 * scale), vec2(seg_w, h))
    } else {
        Rect::from_min_size(pos2(tb_rect.max.x - seg_w, y), vec2(seg_w, h))
    };
    if let Some(idx) = seg.show(ui, seg_rect, scale) {
        state.history_filter = match idx {
            1 => HistoryFilterPill::StoppedEarly,
            2 => HistoryFilterPill::Finished,
            _ => HistoryFilterPill::All,
        };
    }

    (date_btn_rect, clear_btn_rect)
}

fn render_day_header(
    ui: &mut Ui,
    rect: Rect,
    group: &DayGroup,
    filtered_videos: usize,
    scale: f32,
) {
    let today = Local::now().date_naive();
    let yesterday = today - chrono::Duration::days(1);
    let (prefix_opt, date_str) = if group.date == today {
        (Some("Today "), group.date.format("%d %b %Y").to_string())
    } else if group.date == yesterday {
        (Some("Yesterday "), group.date.format("%d %b %Y").to_string())
    } else {
        (None, group.date.format("%d %b %Y").to_string())
    };

    let pal = crate::ui_kit::palette(ui.ctx());
    let top_y = rect.min.y + 10.0 * scale;
    let line1_cy = top_y + 10.0 * scale;
    let mut lx = rect.min.x;

    if let Some(prefix) = prefix_opt {
        let gp = layout_single_line_ellipsis(
            ui.ctx(),
            prefix,
            font_outfit_semibold(15.0 * scale),
            pal.accent,
            120.0 * scale,
        );
        ui.painter().galley(
            pos2(lx, line1_cy - gp.size().y * 0.5),
            gp.clone(),
            pal.accent,
        );
        lx += gp.size().x;
    }

    let gd = layout_single_line_ellipsis(
        ui.ctx(),
        &date_str,
        font_outfit_semibold(15.0 * scale),
        pal.text,
        160.0 * scale,
    );
    ui.painter().galley(
        pos2(lx, line1_cy - gd.size().y * 0.5),
        gd.clone(),
        pal.text,
    );
    lx += gd.size().x + 14.0 * scale;

    let sess_word = if group.sessions == 1 { "session" } else { "sessions" };
    let totals = format!("{} · {} {sess_word}", format_duration_short(group.total_secs), group.sessions);
    let gt = layout_single_line_ellipsis(
        ui.ctx(),
        &totals,
        font_outfit_regular(13.0 * scale),
        pal.text_3,
        180.0 * scale,
    );
    let rx = rect.max.x - gt.size().x;
    ui.painter().galley(
        pos2(rx, line1_cy - gt.size().y * 0.5),
        gt,
        pal.text_3,
    );

    if rx - 14.0 * scale > lx {
        ui.painter().hline(
            lx..=(rx - 14.0 * scale),
            line1_cy,
            Stroke::new(1.0, pal.line),
        );
    }

    let vid_word = if filtered_videos == 1 { "video" } else { "videos" };
    let watched_line = format!("Watched {filtered_videos} {vid_word}");
    let gw = layout_single_line_ellipsis(
        ui.ctx(),
        &watched_line,
        font_outfit_regular(13.0 * scale),
        pal.text_2,
        rect.width(),
    );
    ui.painter().galley(
        pos2(rect.min.x, top_y + 24.0 * scale),
        gw,
        pal.text_2,
    );

    ui.painter().hline(
        rect.min.x..=rect.max.x,
        rect.max.y - 0.5,
        Stroke::new(1.0, pal.line),
    );
}

fn render_date_picker_popover(
    ui: &mut Ui,
    state: &mut ShellState,
    anchor: Rect,
    bounds: Rect,
    snapshot: &HistoryState,
    scale: f32,
) {
    let today = Local::now().date_naive();
    let (mut cal_year, mut cal_month) = state
        .history_ui
        .date_picker_ym
        .unwrap_or((today.year(), today.month()));
    let cal_w = 272.0 * scale;
    let cal_h = 264.0 * scale;
    let pos = pos2(
        anchor.min.x.min(bounds.max.x - cal_w - 8.0),
        anchor.max.y + 6.0 * scale,
    );
    let pop_rect = Rect::from_min_size(pos, vec2(cal_w, cal_h));

    egui::Area::new(ui.scope_id().with("cnx_history_date_picker"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(cal_w, cal_h), Sense::hover());
            let is_vlc = state.settings.skin_id == "vlc";
            let vlc_tk = is_vlc.then(|| crate::skins::vlc::palette(ui).tokens);
            if let Some(tk) = vlc_tk {
                ui.painter().rect(
                    r,
                    8,
                    tk.bg_a3,
                    Stroke::new(1., tk.divider_bright),
                    egui::StrokeKind::Inside,
                );
            } else {
                Popover::paint_frame(ui, r, scale);
            }
            let text_main = vlc_tk.map(|t| t.fg_1).unwrap_or(tokens::TEXT);
            let text_2 = vlc_tk.map(|t| t.fg_a2).unwrap_or(tokens::TEXT_2);
            let text_3 = vlc_tk.map(|t| t.fg_a3).unwrap_or(tokens::TEXT_3);
            let accent = vlc_tk.map(|t| t.accent_main).unwrap_or(tokens::ACCENT);
            let accent_bg = vlc_tk.map(|t| t.bg_a1).unwrap_or(tokens::ACCENT_TINT);
            let hover_bg = vlc_tk.map(|t| t.bg_a4).unwrap_or(tokens::CARD_HOVER);

            let pad = 12.0 * scale;
            let first = NaiveDate::from_ymd_opt(cal_year, cal_month, 1).unwrap_or(today);
            let prev_r = Rect::from_min_size(pos2(r.min.x + pad, r.min.y + pad), vec2(26.0 * scale, 24.0 * scale));
            let next_r = Rect::from_min_size(pos2(r.max.x - pad - 26.0 * scale, r.min.y + pad), vec2(26.0 * scale, 24.0 * scale));
            if TextButton::subtle("<").show(ui, prev_r, scale).clicked() {
                if cal_month == 1 {
                    cal_month = 12;
                    cal_year -= 1;
                } else {
                    cal_month -= 1;
                }
            }
            if TextButton::subtle(">").show(ui, next_r, scale).clicked() {
                if cal_month == 12 {
                    cal_month = 1;
                    cal_year += 1;
                } else {
                    cal_month += 1;
                }
            }
            let gm = layout_single_line_ellipsis(
                ui.ctx(),
                &first.format("%B %Y").to_string(),
                font_outfit_semibold(13.0 * scale),
                text_main,
                160.0 * scale,
            );
            ui.painter().galley(
                pos2(r.center().x - gm.size().x * 0.5, prev_r.center().y - gm.size().y * 0.5),
                gm,
                text_main,
            );

            let cell_sz = 32.0 * scale;
            let start_y = prev_r.max.y + 8.0 * scale;
            let start_x = r.min.x + pad;
            for (ci, wd) in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].iter().enumerate() {
                let cr = Rect::from_min_size(pos2(start_x + ci as f32 * (cell_sz + 2.0), start_y), vec2(cell_sz, 18.0 * scale));
                ui.painter().text(cr.center(), Align2::CENTER_CENTER, *wd, font_outfit_regular(11.0 * scale), text_3);
            }

            let start_offset = first.weekday().num_days_from_sunday() as i64;
            let next_m = if cal_month == 12 {
                NaiveDate::from_ymd_opt(cal_year + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(cal_year, cal_month + 1, 1)
            }.unwrap_or(today);
            let days_in_m = next_m.signed_duration_since(first).num_days();
            for day_num in 1..=days_in_m {
                let idx = start_offset + day_num - 1;
                let row = idx / 7;
                let col = idx % 7;
                let d = NaiveDate::from_ymd_opt(cal_year, cal_month, day_num as u32).unwrap_or(today);
                let cr = Rect::from_min_size(
                    pos2(
                        start_x + col as f32 * (cell_sz + 2.0),
                        start_y + 22.0 * scale + row as f32 * (cell_sz + 2.0),
                    ),
                    vec2(cell_sz, cell_sz),
                );
                let resp = ui.allocate_rect(cr, Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let is_sel = state.history_selected_day == Some(d);
                let has_data = snapshot.heatmap_counts.get(&d).copied().unwrap_or(0) > 0;
                let bg = if is_sel {
                    accent
                } else if resp.hovered() {
                    hover_bg
                } else if has_data {
                    accent_bg
                } else {
                    Color32::TRANSPARENT
                };
                if bg != Color32::TRANSPARENT {
                    ui.painter().rect_filled(cr, CornerRadius::same(6), bg);
                }
                let fg = if is_sel {
                    Color32::WHITE
                } else if has_data {
                    accent
                } else {
                    text_2
                };
                ui.painter().text(cr.center(), Align2::CENTER_CENTER, day_num.to_string(), font_outfit_regular(12.0 * scale), fg);
                if resp.clicked() {
                    state.history_selected_day = Some(d);
                    state.history_ui.date_picker_open = false;
                }
            }
        });

    state.history_ui.date_picker_ym = Some((cal_year, cal_month));
    if ui.input(|i| i.pointer.any_pressed())
        && !ui.rect_contains_pointer(pop_rect)
        && !ui.rect_contains_pointer(anchor)
    {
        state.history_ui.date_picker_open = false;
    }
}

fn render_clear_confirm_popover(
    ui: &mut Ui,
    state: &mut ShellState,
    anchor: Rect,
    bounds: Rect,
    scale: f32,
) -> Option<ShellAction> {
    let mut out = None;
    let w = 236.0 * scale;
    let h = 92.0 * scale;
    let pos = pos2(
        anchor.min.x.min(bounds.max.x - w - 8.0),
        anchor.max.y + 6.0 * scale,
    );
    let pop_rect = Rect::from_min_size(pos, vec2(w, h));

    egui::Area::new(ui.scope_id().with("cnx_clear_history_confirm"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            Popover::paint_frame(ui, r, scale);
            let pad = 14.0 * scale;
            let gm = layout_single_line_ellipsis(
                ui.ctx(),
                "Clear all watch history?",
                font_outfit_semibold(13.0 * scale),
                tokens::TEXT,
                w - pad * 2.0,
            );
            ui.painter().galley(pos2(r.min.x + pad, r.min.y + pad), gm, tokens::TEXT);

            let btn_y = r.max.y - pad - 30.0 * scale;
            let cancel_r = Rect::from_min_size(pos2(r.min.x + pad, btn_y), vec2(92.0 * scale, 30.0 * scale));
            let confirm_r = Rect::from_min_size(pos2(r.max.x - pad - 96.0 * scale, btn_y), vec2(96.0 * scale, 30.0 * scale));
            if TextButton::subtle("Cancel").show(ui, cancel_r, scale).clicked() {
                state.history_ui.clear_confirm_open = false;
            }
            if TextButton::danger_subtle("Clear all").show(ui, confirm_r, scale).clicked() {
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

fn open_folder_in_os(file_path: &std::path::Path, folder_str: &str) -> bool {
    let folder = std::path::Path::new(folder_str);
    if !folder.exists() && !file_path.exists() {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        if file_path.exists() && file_path.is_file() {
            use std::os::windows::process::CommandExt;
            let arg = explorer_selection(file_path);
            let _ = std::process::Command::new("explorer").raw_arg(&arg).spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(folder_str).spawn();
        }
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = file_path;
        let _ = std::process::Command::new("xdg-open").arg(folder_str).spawn();
        true
    }
}

#[cfg(any(windows, test))]
fn explorer_selection(path: &std::path::Path) -> String {
    format!("/select,\"{}\"", path.display())
}

#[test]
fn explorer_keeps_the_selected_file_in_one_quoted_argument() {
    let file = std::path::Path::new(r"C:\My Videos\Show S01E01.mkv");
    assert_eq!(explorer_selection(file), r#"/select,"C:\My Videos\Show S01E01.mkv""#);
}

#[test]
fn history_layout_scales_at_each_breakpoint() {
    for scale in [0.5, 1., 1.5, 2.] {
        for width in [479., 480., 481., 759., 760., 761., 1099., 1100., 1101.] {
            let layout = netflix::compute_layout(width * scale, scale);
            assert_eq!(layout.show_trakt_label, width >= 480.);
            assert_eq!(layout.show_file_btn, width >= 760.);
            assert_eq!(layout.filter_below_search, width < 760.);
            let pad = if width < 760. { 16. } else if width < 1100. { 24. } else { 32. };
            assert_eq!(layout.content_pad_x, pad * scale);
            assert!(layout.inner_max_w <= 980. * scale);
        }
    }
}

// Keep playback URLs separate from browser destinations. ZIP and torrent
// playback uses a local proxy, while the original source can be multi-part.
fn source_links(ui: &mut Ui, state: &ShellState, item: &HistoryItem, rect: Rect, color: egui::Color32) -> Option<String> {
    let fp = &item.fingerprint;
    let now = chrono::Utc::now().timestamp();
    let source = state.history_zip_links.get(fp).map(|s| s.as_str())
        .or_else(|| state.saved_torrent_links.get(fp).map(String::as_str))
        .or_else(|| state.live_temp_links.get(fp).filter(|(_, expiry)| expiry.is_none_or(|t| t > now)).map(|(url, _)|url.as_str()))
        .unwrap_or_else(|| if valor_core::network_history::is_network(fp) { fp.as_str() }
            else { item.file_path.to_str().unwrap_or_default() });
    let links: Vec<_> = source.lines().map(str::trim).filter_map(|raw| {
        let info = crate::media_stats::inspect_url(raw);
        if !matches!(info.scheme.as_str(), "http" | "https") || info.host.is_empty()
            || raw.contains("/valor-zip/") || raw.contains("/valor-torrent/")
            || raw.split('/').nth(2).is_some_and(|host| host.contains('@')) { return None; }
        Some((raw, info.host, info.sanitized_url))
    }).collect();
    if links.is_empty() || rect.width() < 20. { return None; }
    let width = rect.width() / links.len() as f32;
    for (i, (url, host, label)) in links.iter().enumerate() {
        let short_label = if width < 100. || host.is_empty() {
            format!("Link {}", i + 1)
        } else if links.len() > 1 {
            format!("{host} ({})", i + 1)
        } else {
            host.clone()
        };
        let icon_sz = 12.0;
        let icon_gap = 5.0;
        let text_max_w = (width - icon_sz - icon_gap - 6.).max(1.);
        let g = data::elide_right(ui.ctx(), &short_label, egui::FontId::proportional(12.), color, text_max_w);
        let total_w = icon_sz + icon_gap + g.size().x;
        let r = Rect::from_min_size(rect.min + vec2(width * i as f32, 0.), vec2(total_w, rect.height()));
        let icon_r = Rect::from_center_size(pos2(r.left() + icon_sz * 0.5, r.center().y), vec2(icon_sz, icon_sz));
        crate::icons::paint_asset(ui.painter(), icon_r, "settings.external", color);
        ui.painter().galley(pos2(r.left() + icon_sz + icon_gap, r.center().y - g.size().y / 2.), g, color);
        if ui.interact(r, ui.scope_id().with(("source", &item.session_id, i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked() {
            return Some((*url).to_owned());
        }
    }
    None
}

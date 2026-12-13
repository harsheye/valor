
use crate::history::data::{
    build_history_snapshot, format_duration_short, DayGroup, HistoryState,
};
use crate::history::heatmap::{
    chart_height, heatmap_height, most_height, render_analytics_panel, tools_height,
    RailOutcome, RangeKind,
};
use crate::history::row::{
    measure_expanded_header_height, measure_expanded_height,
    measure_row_height_for_width, render_expanded_panel, render_history_row, RowOutcome, ACCENT,
    ACCENT_DEEP, ACCENT_PRIMARY,
    ACCENT_SURFACE, BG, BORDER, CARD, CONTROL, HOVER, MUTED, PANEL_GAP, ROW_GAP, SECONDARY,
    SUCCESS, TEXT,
};
use crate::history::trakt::TraktHistoryState;
use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::texture_cache::LruTextureCache;
use crate::ui_kit::{DebugOverlayState, ToastState};
use chrono::{Datelike, Local, NaiveDate};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind,
    Ui,
};
use std::collections::HashSet;
use std::sync::Arc;
use valor_core::models::{MediaItem, WatchSession};

pub mod data;
pub mod heatmap;
pub mod row;
pub mod trakt;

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

impl SortKind {
    pub fn label(self) -> &'static str {
        match self {
            SortKind::Newest => "Date (Newest)",
            SortKind::Oldest => "Date (Oldest)",
            SortKind::Title => "Title (A–Z)",
            SortKind::Duration => "Watch duration",
            SortKind::Progress => "Progress",
        }
    }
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
    pub toast: Option<ToastState>,
    pub date_picker_open: bool,
    pub date_picker_ym: Option<(i32, u32)>,
    pub clear_confirm_open: bool,
    pub export_menu_open: bool,
    pub filters_open: bool,
    pub debug: DebugOverlayState,
    pub cached_snapshot: Option<Arc<HistoryState>>,
    pub cached_revision: u64,
    pub cached_key: (usize, usize, i32, bool, usize, usize, usize),
    // new redesign state
    pub media_filter: MediaFilter,
    pub sort: SortKind,
    pub status_filter: StatusFilter,
    pub min_duration_secs: u32,
    pub range: RangeKind,
    pub expanded: HashSet<String>,
    pub collapsed_days: HashSet<NaiveDate>,
    pub bookmarks: HashSet<String>,
    pub analytics_open: bool,
    pub syncing: bool,
}


#[derive(Debug, Clone, Copy)]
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
    if logical_w >= 1100.0 {
        HistoryLayout {
            rail_w: 60.0 * scale,
            toolbar_h: 52.0 * scale,
            content_pad_x: 32.0 * scale,
            inner_max_w: 980.0 * scale,
            show_progress_col: true,
            show_trakt_label: true,
            show_toolbar_pills: true,
            show_file_btn: true,
            filter_below_search: false,
        }
    } else if logical_w >= 760.0 {
        HistoryLayout {
            rail_w: 60.0 * scale,
            toolbar_h: 52.0 * scale,
            content_pad_x: 24.0 * scale,
            inner_max_w: ((logical_w - 60.0 - 48.0).clamp(320.0, 980.0)) * scale,
            show_progress_col: true,
            show_trakt_label: true,
            show_toolbar_pills: true,
            show_file_btn: true,
            filter_below_search: false,
        }
    } else {
        HistoryLayout {
            rail_w: 52.0 * scale,
            toolbar_h: 52.0 * scale,
            content_pad_x: 16.0 * scale,
            inner_max_w: ((logical_w - 52.0 - 32.0).max(200.0)) * scale,
            show_progress_col: false,
            show_trakt_label: logical_w >= 480.0,
            show_toolbar_pills: false,
            show_file_btn: false,
            filter_below_search: true,
        }
    }
}

fn r(v: f32) -> CornerRadius {
    CornerRadius::same(v.round() as u8)
}

fn f(size: f32, semi: bool) -> egui::FontId {
    // VALOR History typography: Inter (bundled Regular only). Semibold is
    // requested via the same face; egui renders Regular — matches reference
    // weight closely without adding new font assets to the History scope.
    let _ = semi;
    egui::FontId::new(size, egui::FontFamily::Proportional)
}

fn text_w(ui: &Ui, t: &str, font: &egui::FontId) -> f32 {
    ui.ctx()
        .fonts_mut(|fu| fu.layout_no_wrap(t.to_string(), font.clone(), TEXT).size().x)
}

/// Left-to-right gradient fill for a card rect (egui mesh), clipped to the
/// rounded rect. Used for the VALOR History stat cards and the selected
/// toolbar pill so the colour change stays inside the History theme.
fn paint_lr_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: CornerRadius,
    left: Color32,
    mid: Color32,
    right: Color32,
) {
    // Phase 4 P0: delegate to the rounded-path gradient. The previous
    // implementation painted a square-cornered 6-vertex mesh over a rounded
    // fill with only an axis-aligned clip — the mesh corners (and its
    // diagonal triangle split) showed outside the rounded boundary.
    // `mid` is kept for signature compatibility; the rounded painter
    // interpolates left -> right smoothly with no visible seam.
    let _ = mid;
    crate::history::row::paint_rounded_h_gradient(painter, rect, radius, left, right);
}

fn delta_text(cur: u64, prev: u64, unit_period: &str) -> (String, Color32) {
    if prev == 0 {
        if cur == 0 {
            return (format!("— vs last {unit_period}"), MUTED);
        }
        return (format!("New vs last {unit_period}"), SUCCESS);
    }
    let diff = cur as i64 - prev as i64;
    if diff == 0 {
        return (format!("→ same vs last {unit_period}"), MUTED);
    }
    let pct = ((diff.abs() as f64 / prev as f64) * 100.0).round() as i64;
    if diff > 0 {
        (format!("↑ +{pct}% vs last {unit_period}"), SUCCESS)
    } else {
        (format!("↓ -{pct}% vs last {unit_period}"), Color32::from_rgb(0xFF, 0x33, 0x4F))
    }
}

fn kind_matches(filter: MediaFilter, item: &crate::history::data::HistoryItem) -> bool {
    use crate::history::data::MediaKind;
    match filter {
        MediaFilter::All => true,
        MediaFilter::Shows => item.kind == MediaKind::Show,
        MediaFilter::Movies => item.kind == MediaKind::Movie,
        MediaFilter::Videos => item.kind == MediaKind::Video,
    }
}

pub fn render_history_page(
    outer_ui: &mut Ui,
    textures: &mut LruTextureCache,
    state: &mut ShellState,
    sessions: &[WatchSession],
    items: &[MediaItem],
) -> ShellAction {
    crate::cnx_theme::install_cnx_fonts(outer_ui.ctx());
    let available = outer_ui.max_rect();
    let mut action = ShellAction::None;
    let trakt_connected = !state.settings.trakt_access_token.is_empty();

    if outer_ui.input(|i| i.key_pressed(Key::Escape)) {
        if state.history_ui.filters_open {
            state.history_ui.filters_open = false;
        } else if state.history_ui.export_menu_open {
            state.history_ui.export_menu_open = false;
        } else if state.history_ui.clear_confirm_open {
            state.history_ui.clear_confirm_open = false;
        } else if state.history_selected_day.is_some() {
            state.history_selected_day = None;
        } else if !state.history_search.is_empty() {
            state.history_search.clear();
        }
    }

    outer_ui.painter().rect_filled(available, CornerRadius::ZERO, BG);
    {
        // Cinematic ambient: deep burgundy near the top fading into BG.
        // Cheap vertical strip mesh (no blur), clipped to the page rect.
        let painter = outer_ui.painter();
        let mut mesh = egui::epaint::Mesh::default();
        let top = Color32::from_rgba_unmultiplied(0x2A, 0x0E, 0x14, 110);
        let zero = Color32::from_rgba_unmultiplied(0xA5, 0x1C, 0x30, 0);
        let h = (available.height() * 0.38).max(120.0);
        let y1 = available.min.y + h * 0.45;
        let y2 = available.min.y + h;
        for (y, c) in [(available.min.y, top), (y1, Color32::from_rgba_unmultiplied(0x2A, 0x0E, 0x14, 40)), (y2, zero)] {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.push(egui::epaint::Vertex { pos: pos2(available.min.x, y), uv: egui::epaint::WHITE_UV, color: c });
            mesh.vertices.push(egui::epaint::Vertex { pos: pos2(available.max.x, y), uv: egui::epaint::WHITE_UV, color: c });
            if base >= 2 { mesh.indices.extend_from_slice(&[base - 2, base - 1, base + 1, base - 2, base + 1, base]); }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    let current_year = Local::now().date_naive().year();
    let selected_year = state.history_ui.selected_year.unwrap_or(current_year);
    let cache_key = (
        sessions.len(),
        items.len(),
        selected_year,
        trakt_connected,
        state.history_ui.removed_session_ids.len(),
        state.history_ui.trakt.optimistically_done.len()
            + state.history_ui.trakt.watched_keys.len(),
        state.tmdb_series_cache.len(),
    );
    // Session counts stay unchanged while playback updates an existing record.
    // Include values so returning to History never displays stale progress.
    use std::hash::{Hash, Hasher};
    let mut revision = std::collections::hash_map::DefaultHasher::new();
    for session in sessions {
        session.id.hash(&mut revision);
        session.end_time.hash(&mut revision);
        session.end_pos_secs.to_bits().hash(&mut revision);
        session.start_pos_secs.to_bits().hash(&mut revision);
    }
    let revision = revision.finish();
    if state.history_ui.cached_snapshot.is_none() || state.history_ui.cached_key != cache_key || state.history_ui.cached_revision != revision {
        let snap = build_history_snapshot(
            sessions,
            items,
            &state.tmdb_series_cache,
            &state.history_ui.trakt.watched_keys,
            &state.history_ui.trakt.optimistically_done,
            &state.history_ui.removed_session_ids,
            selected_year,
            trakt_connected,
        );
        state.history_ui.cached_snapshot = Some(snap);
        state.history_ui.cached_key = cache_key;
        state.history_ui.cached_revision = revision;
    }
    let snapshot = state.history_ui.cached_snapshot.clone().unwrap();

    let most_watched = data::most_watched_in_range(&snapshot.day_groups, state.history_ui.range.days());

    // Counts across ALL items (unique media) for pills
    let mut count_all: HashSet<String> = HashSet::new();
    let mut count_shows: HashSet<String> = HashSet::new();
    let mut count_movies: HashSet<String> = HashSet::new();
    let mut count_videos: HashSet<String> = HashSet::new();
    for g in &snapshot.day_groups {
        for it in &g.items {
            count_all.insert(it.fingerprint.clone());
            use crate::history::data::MediaKind;
            match it.kind {
                MediaKind::Show => {
                    count_shows.insert(it.fingerprint.clone());
                }
                MediaKind::Movie => {
                    count_movies.insert(it.fingerprint.clone());
                }
                MediaKind::Video => {
                    count_videos.insert(it.fingerprint.clone());
                }
            }
        }
    }

    let win_w = available.width();
    let total_w = win_w;
    let pad_x = if total_w < 760.0 { 16.0 } else { 24.0 };
    // Content-width breakpoints (available rect already excludes the sidebar):
    //   >1350  full desktop (rail 300-340)
    //   1050-1350 adaptive two-column (rail 258-300, main >= 640)
    //   760-1050 main-first, analytics in the expandable sheet below
    //   <760   compact stacked
    let rail_w = if total_w > 1350.0 {
        (total_w * 0.22).clamp(300.0, 340.0)
    } else if total_w >= 1050.0 {
        (total_w * 0.225).clamp(258.0, 300.0)
    } else {
        0.0
    };
    let show_rail = rail_w > 0.0;
    let _ = show_rail;
    let rail_gap = if rail_w > 0.0 { 24.0 } else { 0.0 };
    let main_w = (total_w - pad_x * 2.0 - rail_w - rail_gap).max(280.0);
    let main_rect = Rect::from_min_size(available.min + vec2(pad_x, 18.0), vec2(main_w, available.height() - 18.0));
    let mut scroll_ui = outer_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(main_rect)
            .id_salt("hist_main_child"),
    );
    scroll_ui.shrink_clip_rect(main_rect);
    crate::ui_helpers::apply_slim_dark_scrollbar_style(scroll_ui.style_mut());


    let scroll_out = scroll_ui.scope(|ui| {
            ui.set_width(ui.available_width());
            // ---- Header (reference geometry) ----
            // Eyebrow y≈20 h14, heading y≈35 h39, description y≈79 h17,
            // all relative to the top of the content area.
            let p = ui.painter().clone();
            let mut y = 0.0f32;
            let x = ui.cursor().min.x;
            let avail = ui.available_width();
            let top_y = ui.cursor().min.y;
            p.text(
                pos2(x, top_y + y + 7.0),
                Align2::LEFT_CENTER,
                "YOUR WATCHING HISTORY",
                f(12.5, true),
                ACCENT_PRIMARY,
            );
            y += 15.0;
            p.text(pos2(x, top_y + y + 19.0), Align2::LEFT_CENTER, "Watch History", f(35.0, true), TEXT);
            y += 39.0;
            p.text(
                pos2(x, top_y + y + 9.0),
                Align2::LEFT_CENTER,
                "Everything you've watched on VALOR — track, filter, and revisit anytime.",
                f(14.5, false),
                MUTED,
            );
            y += 18.0;

            // header right buttons (sync + overflow) — 130×36 / 40×36, 10px apart
            let sync_label = if state.history_ui.syncing { "Syncing…" } else { "Sync History" };
            let sf = f(13.0, false);
            let sw = 130.0f32;
            let sh = 36.0f32;
            let menu_w = 40.0f32;
            let menu_gap = 10.0f32;
            let sync_rect = Rect::from_min_size(pos2(x + avail - sw - menu_w - menu_gap, top_y + 2.0), vec2(sw, sh));
            let sresp = ui.interact(sync_rect, ui.id().with(("history_control", sync_rect.min.x.to_bits(), sync_rect.min.y.to_bits())), Sense::click());
            let sp = ui.painter();
            sp.rect_filled(sync_rect, r(8.0), if sresp.hovered() { HOVER } else { CONTROL });
            sp.rect_stroke(sync_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            // refresh icon (16px, 8px icon-to-text gap)
            let ic = pos2(sync_rect.min.x + 16.0, sync_rect.center().y);
            let st = Stroke::new(1.6, TEXT);
            sp.line_segment([pos2(ic.x - 5.0, ic.y - 1.5), pos2(ic.x + 1.0, ic.y - 1.5)], st);
            sp.line_segment([pos2(ic.x - 1.0, ic.y - 5.0), pos2(ic.x + 2.0, ic.y - 1.5)], st);
            sp.line_segment([pos2(ic.x - 1.0, ic.y + 2.0), pos2(ic.x + 2.0, ic.y - 1.5)], st);
            sp.line_segment([pos2(ic.x + 5.0, ic.y + 1.5), pos2(ic.x - 1.0, ic.y + 1.5)], st);
            sp.line_segment([pos2(ic.x + 1.0, ic.y + 5.0), pos2(ic.x - 2.0, ic.y + 1.5)], st);
            sp.line_segment([pos2(ic.x + 1.0, ic.y - 2.0), pos2(ic.x - 2.0, ic.y + 1.5)], st);
            sp.text(
                pos2(sync_rect.min.x + 28.0, sync_rect.center().y),
                Align2::LEFT_CENTER,
                sync_label,
                sf.clone(),
                TEXT,
            );
            if sresp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if sresp.clicked() {
                if trakt_connected && !state.history_ui.syncing {
                    state.history_ui.syncing = true;
                    action = ShellAction::SyncTraktHistory;
                } else if !trakt_connected {
                    state.history_ui.toast = Some(ToastState {
                        message: "Connect Trakt in Settings to sync history".to_string(),
                        action_label: None,
                        undo_session_id: None,
                        expires_at: std::time::Instant::now() + std::time::Duration::from_secs(4),
                    });
                }
            }
            sresp.on_hover_text("Sync watch history with Trakt");

            let menu_rect = Rect::from_min_size(pos2(x + avail - menu_w, top_y + 2.0), vec2(menu_w, sh));
            let mresp = ui.interact(menu_rect, ui.id().with(("history_control", menu_rect.min.x.to_bits(), menu_rect.min.y.to_bits())), Sense::click());
            let mp = ui.painter();
            mp.rect_filled(menu_rect, r(8.0), if mresp.hovered() { HOVER } else { CONTROL });
            mp.rect_stroke(menu_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            let mc = menu_rect.center();
            for dy in [-6.0, 0.0, 6.0] {
                mp.circle_filled(pos2(mc.x, mc.y + dy), 2.0, TEXT);
            }
            if mresp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let _ = mresp.clone().on_hover_text("More actions");
            let mut menu_action = ShellAction::None;
            egui::Popup::menu(&mresp).show(|menu| {
                menu.set_min_width(200.0);
                if menu.button("Export history…").clicked() {
                    // handled below via export popover toggle in tools; here open filters area export
                    state.history_ui.export_menu_open = true;
                    menu.close();
                }
                if menu.button("Clear history…").clicked() {
                    state.history_ui.clear_confirm_open = true;
                    menu.close();
                }
                if trakt_connected && menu.button("Sync with Trakt").clicked() {
                    menu_action = ShellAction::SyncTraktHistory;
                    menu.close();
                }
            });
            if !matches!(menu_action, ShellAction::None) {
                action = menu_action;
            }

            // move cursor below header block
            ui.allocate_space(vec2(avail, y + 14.0));

            // ---- Stat cards (88px, r11, 16px gaps, gradient on 1 & 4 only) ----
            let gap4 = 16.0;
            let stat_columns = if avail < 760.0 { 2 } else { 4 };
            let card_w = (avail - gap4 * (stat_columns - 1) as f32) / stat_columns as f32;
            let card_h = 88.0;
            let stats_y = ui.cursor().min.y;
            let stats = &snapshot.stats;
            let (d1t, d1c) = delta_text(stats.unique_items as u64, stats.unique_items_prev as u64, "month");
            let (d2t, d2c) = delta_text(stats.total_watch_secs as u64, stats.total_watch_secs_prev as u64, "month");
            // Card 3 support line reads "This year" in the reference.
            let d3t = if stats.active_days_year == 0 {
                "This year".to_string()
            } else {
                "This year".to_string()
            };
            let cards: Vec<StatCard> = vec![
                StatCard { icon: StatIcon::Play, value: stats.unique_items.to_string(), label: "Items Watched".into(), sub: d1t, sub_color: d1c, streak: None },
                StatCard { icon: StatIcon::Clock, value: format_duration_short(stats.total_watch_secs), label: "Total Watch Time".into(), sub: d2t, sub_color: d2c, streak: None },
                StatCard { icon: StatIcon::Calendar, value: stats.active_days_year.to_string(), label: "Active Days".into(), sub: d3t, sub_color: MUTED, streak: None },
                StatCard { icon: StatIcon::Flame, value: stats.streak_days.to_string(), label: "Watching Streak".into(), sub: String::new(), sub_color: MUTED, streak: Some(stats.streak_recent.clone()) },
            ];
            for (i, card) in cards.iter().enumerate() {
                let cx = x + (i % stat_columns) as f32 * (card_w + gap4);
                let cr = Rect::from_min_size(pos2(cx, stats_y + (i / stat_columns) as f32 * (card_h + gap4)), vec2(card_w, card_h));
                let p2 = ui.painter();
                let is_red_card = matches!(card.icon, StatIcon::Play | StatIcon::Flame);
                if is_red_card {
                    paint_lr_gradient(
                        p2,
                        cr,
                        r(11.0),
                        Color32::from_rgb(0x29, 0x14, 0x19),
                        Color32::from_rgb(0x1B, 0x14, 0x17),
                        Color32::from_rgb(0x14, 0x14, 0x16),
                    );
                    let border_col = Color32::from_rgb(0x45, 0x1E, 0x24);
                    p2.rect_stroke(cr, r(11.0), Stroke::new(1.0, border_col), StrokeKind::Inside);
                } else if matches!(card.icon, StatIcon::Calendar) {
                    // Subtle warm undertone.
                    paint_lr_gradient(
                        p2,
                        cr,
                        r(11.0),
                        Color32::from_rgb(0x1C, 0x18, 0x15),
                        Color32::from_rgb(0x17, 0x15, 0x14),
                        CARD,
                    );
                    p2.rect_stroke(cr, r(11.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                } else {
                    p2.rect_filled(cr, r(11.0), CARD);
                    p2.rect_stroke(cr, r(11.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                }
                // Icon column (26–28px glyph), text starts 20px right of it.
                draw_stat_icon(p2, pos2(cr.min.x + 28.0, cr.min.y + 44.0), card.icon);
                p2.text(
                    pos2(cr.min.x + 50.0, cr.min.y + 24.0),
                    Align2::LEFT_CENTER,
                    &card.value,
                    f(25.0, true),
                    TEXT,
                );
                p2.text(
                    pos2(cr.min.x + 50.0, cr.min.y + 48.0),
                    Align2::LEFT_CENTER,
                    &card.label,
                    f(12.5, false),
                    SECONDARY,
                );
                if let Some(recent) = &card.streak {
                    // 16×16 squares, r4, 4px gaps (reference streak indicators).
                    let dot = 16.0;
                    let dg = 4.0;
                    let mut dx = cr.min.x + 50.0;
                    let dy = cr.min.y + 60.0;
                    for on in recent.iter().take(5) {
                        let col = if *on { ACCENT_PRIMARY } else { Color32::from_rgb(0x2E, 0x2E, 0x33) };
                        p2.rect_filled(Rect::from_min_size(pos2(dx, dy), vec2(dot, dot)), r(4.0), col);
                        dx += dot + dg;
                    }
                } else if !card.sub.is_empty() {
                    // Reference shows "This year" alone for Active Days;
                    // suppress the year suffix duplication handled above.
                    let sub_disp = if matches!(card.icon, StatIcon::Calendar) {
                        card.sub.clone()
                    } else {
                        card.sub.clone()
                    };
                    p2.text(
                        pos2(cr.min.x + 50.0, cr.min.y + 66.0),
                        Align2::LEFT_CENTER,
                        &sub_disp,
                        f(11.5, false),
                        card.sub_color,
                    );
                }
            }
            ui.allocate_space(vec2(avail, (4 / stat_columns) as f32 * (card_h + gap4) + 2.0));

            // ---- Toolbar ----
            let toolbar_y = ui.cursor().min.y;
            let search_q = state.history_search.trim().to_lowercase();
            let pills: [(MediaFilter, String); 4] = [
                (MediaFilter::All, format!("All ({})", count_all.len())),
                (MediaFilter::Shows, format!("Shows ({})", count_shows.len())),
                (MediaFilter::Movies, format!("Movies ({})", count_movies.len())),
                (MediaFilter::Videos, format!("Videos ({})", count_videos.len())),
            ];
            let pill_f = f(13.0, false);
            let mut px = x;
            let pill_h = 34.0;
            let ctrl_h = 36.0;
            for (kind, label) in pills.iter() {
                let w = text_w(ui, label, &pill_f) + 30.0;
                let active = state.history_ui.media_filter == *kind;
                let pr = Rect::from_min_size(pos2(px, toolbar_y + (ctrl_h - pill_h) * 0.5), vec2(w, pill_h));
                let resp = ui.interact(pr, ui.id().with(("history_control", pr.min.x.to_bits(), pr.min.y.to_bits())), Sense::click());
                let p3 = ui.painter();
                if active {
                    paint_lr_gradient(
                        p3,
                        pr,
                        r(10.0),
                        Color32::from_rgb(0xFF, 0x30, 0x45),
                        Color32::from_rgb(0xE8, 0x1E, 0x33),
                        Color32::from_rgb(0xD9, 0x16, 0x2B),
                    );
                } else {
                    p3.rect_filled(pr, r(10.0), if resp.hovered() { HOVER } else { CONTROL });
                    p3.rect_stroke(pr, r(10.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                }
                p3.text(pr.center(), Align2::CENTER_CENTER, label, pill_f.clone(), if active { Color32::WHITE } else { TEXT });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    state.history_ui.media_filter = *kind;
                }
                px += w + 9.0;
            }

            // Right side measured from content: Filters compact (96),
            // Sort content-driven, Search flexible (shrinks before wrapping).
            let sort_text = state.history_ui.sort.label().to_string();
            let sort_f = f(13.0, false);
            let filt_w = 96.0f32;
            let sort_w = (text_w(ui, &sort_text, &sort_f) + 52.0).clamp(118.0, 190.0);
            let gap8 = 8.0;
            let fixed_controls = filt_w + gap8 + sort_w + gap8;
            let remaining = avail - (px - x) - 12.0;
            let search_w = (remaining - fixed_controls).clamp(120.0, 228.0);
            let controls_w = search_w + gap8 + sort_w + gap8 + filt_w;
            let wrapped = px + 12.0 + controls_w > x + avail;
            let toolbar_y = if wrapped { toolbar_y + ctrl_h + 10.0 } else { toolbar_y };
            let mut rx = if wrapped { x } else { (x + avail - controls_w).max(x) };
            // Filters button
            let filt_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(filt_w, ctrl_h));
            let fres = ui.interact(filt_rect, ui.id().with(("history_control", filt_rect.min.x.to_bits(), filt_rect.min.y.to_bits())), Sense::click());
            let fp = ui.painter();
            let filt_active = state.history_ui.filters_open || state.history_ui.status_filter != StatusFilter::Any || state.history_ui.min_duration_secs > 0 || state.history_selected_day.is_some();
            fp.rect_filled(filt_rect, r(8.0), if filt_active { ACCENT_SURFACE } else if fres.hovered() { HOVER } else { CONTROL });
            fp.rect_stroke(filt_rect, r(8.0), Stroke::new(1.0, if filt_active { ACCENT_PRIMARY } else { BORDER }), StrokeKind::Inside);
            // funnel icon (18px)
            let fc = pos2(filt_rect.min.x + 17.0, filt_rect.center().y);
            let fst = Stroke::new(1.7, TEXT);
            fp.line_segment([pos2(fc.x - 8.0, fc.y - 6.0), pos2(fc.x + 8.0, fc.y - 6.0)], fst);
            fp.line_segment([pos2(fc.x - 8.0, fc.y - 6.0), pos2(fc.x - 1.0, fc.y + 1.0)], fst);
            fp.line_segment([pos2(fc.x + 8.0, fc.y - 6.0), pos2(fc.x + 1.0, fc.y + 1.0)], fst);
            fp.line_segment([pos2(fc.x - 1.0, fc.y + 1.0), pos2(fc.x, fc.y + 8.0)], fst);
            fp.line_segment([pos2(fc.x + 1.0, fc.y + 1.0), pos2(fc.x, fc.y + 8.0)], fst);
            fp.text(pos2(filt_rect.min.x + 32.0, filt_rect.center().y), Align2::LEFT_CENTER, "Filters", f(13.0, false), TEXT);
            if fres.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if fres.clicked() {
                state.history_ui.filters_open = !state.history_ui.filters_open;
            }
            rx += filt_w + gap8;

            // Sort dropdown (context menu)
            let sort_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(sort_w, ctrl_h));
            let sores = ui.interact(sort_rect, ui.id().with(("history_control", sort_rect.min.x.to_bits(), sort_rect.min.y.to_bits())), Sense::click());
            let sop = ui.painter();
            sop.rect_filled(sort_rect, r(8.0), if sores.hovered() { HOVER } else { CONTROL });
            sop.rect_stroke(sort_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            // sort icon: up/down arrows (reference "⇕")
            let sic = pos2(sort_rect.min.x + 16.0, sort_rect.center().y);
            let sst = Stroke::new(1.6, TEXT);
            // up arrow
            sop.line_segment([pos2(sic.x - 3.0, sic.y - 3.0), pos2(sic.x, sic.y - 7.0)], sst);
            sop.line_segment([pos2(sic.x + 3.0, sic.y - 3.0), pos2(sic.x, sic.y - 7.0)], sst);
            sop.line_segment([pos2(sic.x, sic.y - 7.0), pos2(sic.x, sic.y + 7.0)], sst);
            // down arrowhead at bottom
            sop.line_segment([pos2(sic.x - 3.0, sic.y + 3.0), pos2(sic.x, sic.y + 7.0)], sst);
            sop.line_segment([pos2(sic.x + 3.0, sic.y + 3.0), pos2(sic.x, sic.y + 7.0)], sst);
            sop.text(pos2(sort_rect.min.x + 28.0, sort_rect.center().y), Align2::LEFT_CENTER, &sort_text, sort_f.clone(), TEXT);
            // trailing chevron
            let chc = pos2(sort_rect.max.x - 14.0, sort_rect.center().y);
            sop.line_segment([pos2(chc.x - 4.0, chc.y - 2.5), chc], Stroke::new(1.6, MUTED));
            sop.line_segment([chc, pos2(chc.x + 4.0, chc.y - 2.5)], Stroke::new(1.6, MUTED));
            if sores.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let mut chosen_sort: Option<SortKind> = None;
            egui::Popup::menu(&sores).show(|menu| {
                menu.set_min_width(190.0);
                for opt in [SortKind::Newest, SortKind::Oldest, SortKind::Title, SortKind::Duration, SortKind::Progress] {
                    let mark = if opt == state.history_ui.sort { "✓ " } else { "  " };
                    if menu.button(format!("{mark}{}", opt.label())).clicked() {
                        chosen_sort = Some(opt);
                        menu.close();
                    }
                }
            });
            if let Some(s) = chosen_sort {
                state.history_ui.sort = s;
            }
            rx += sort_w + gap8;

            // Search
            let search_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(search_w, ctrl_h));
            let sp_search = ui.painter();
            sp_search.rect_filled(search_rect, r(8.0), CONTROL);
            sp_search.rect_stroke(search_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            let gc = pos2(search_rect.min.x + 17.0, search_rect.center().y);
            sp_search.circle_stroke(gc - vec2(1.0, 1.0), 5.0, Stroke::new(1.5, MUTED));
            sp_search.line_segment([gc + vec2(2.5, 2.5), gc + vec2(6.0, 6.0)], Stroke::new(1.5, MUTED));
            let edit_rect = Rect::from_min_max(
                pos2(search_rect.min.x + 30.0, search_rect.min.y + 4.0),
                pos2(search_rect.max.x - 10.0, search_rect.max.y - 4.0),
            );
            let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            edit_ui.add(
                egui::TextEdit::singleline(&mut state.history_search)
                    .hint_text(egui::RichText::new("Search history…").font(f(13.0, false)).color(MUTED))
                    .font(f(13.0, false))
                    .text_color(TEXT)
                    .frame(egui::Frame::NONE),
            );
            ui.allocate_space(vec2(avail, toolbar_y - ui.cursor().min.y + ctrl_h + 18.0));

            egui::ScrollArea::vertical()
                .id_salt("history_entries_scroll")
                .auto_shrink([false; 2])
                .show(ui, |ui| {
            let avail = ui.available_width();
            // Filters panel (expanded)
            if state.history_ui.filters_open {
                // Cohesive filter surface: header (icon, title, reset, close),
                // grouped chips that wrap naturally inside the panel width.
                let pad = 16.0;
                let chip_f = f(12.5, false);
                let chip_h = 30.0;
                let group_gap = 12.0;
                let inner_w = avail - pad * 2.0;
                // Measure rows first so height is content-driven.
                let status_opts: [(&str, StatusFilter); 3] = [("Any status", StatusFilter::Any), ("Completed", StatusFilter::Completed), ("In progress", StatusFilter::InProgress)];
                let dur_opts: [(&str, u32); 5] = [("Any", 0), ("5m+", 300), ("15m+", 900), ("30m+", 1800), ("1h+", 3600)];
                let chip_w = |ui: &Ui, label: &str| text_w(ui, label, &chip_f) + 24.0;
                let rows_for = |widths: &[f32]| -> usize {
                    let mut rows = 1usize; let mut xrow = 0.0f32;
                    for w in widths {
                        if xrow > 0.0 && xrow + 8.0 + *w > inner_w { rows += 1; xrow = 0.0; }
                        xrow += *w + 8.0;
                    }
                    rows
                };
                let status_widths: Vec<f32> = status_opts.iter().map(|(l, _)| chip_w(ui, l)).collect();
                let dur_widths: Vec<f32> = dur_opts.iter().map(|(l, _)| chip_w(ui, l)).collect();
                let has_day = state.history_selected_day.is_some();
                let header_h = 24.0;
                let fh = pad * 2.0 + header_h + group_gap
                    + rows_for(&status_widths) as f32 * chip_h
                    + group_gap
                    + 16.0
                    + rows_for(&dur_widths) as f32 * chip_h
                    + if has_day { group_gap + chip_h } else { 0.0 };
                let fy = ui.cursor().min.y;
                let fr = Rect::from_min_size(pos2(x, fy), vec2(avail, fh));
                let p4 = ui.painter().clone();
                p4.rect_filled(fr, r(10.0), CARD);
                p4.rect_stroke(fr, r(10.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                // Header: funnel icon + title + reset + close
                let hx = fr.min.x + pad;
                let hy = fr.min.y + pad + 12.0;
                let fc = pos2(hx + 8.0, hy);
                let fst = Stroke::new(1.8, TEXT);
                p4.line_segment([pos2(fc.x - 8.0, fc.y - 6.0), pos2(fc.x + 8.0, fc.y - 6.0)], fst);
                p4.line_segment([pos2(fc.x - 8.0, fc.y - 6.0), pos2(fc.x - 1.0, fc.y + 1.0)], fst);
                p4.line_segment([pos2(fc.x + 8.0, fc.y - 6.0), pos2(fc.x + 1.0, fc.y + 1.0)], fst);
                p4.line_segment([pos2(fc.x - 1.0, fc.y + 1.0), pos2(fc.x, fc.y + 8.0)], fst);
                p4.line_segment([pos2(fc.x + 1.0, fc.y + 1.0), pos2(fc.x, fc.y + 8.0)], fst);
                p4.text(pos2(hx + 26.0, hy), Align2::LEFT_CENTER, "Filter history", f(13.5, true), TEXT);
                let filters_active = state.history_ui.status_filter != StatusFilter::Any || state.history_ui.min_duration_secs > 0 || has_day;
                let reset_label = "Reset filters";
                let rw = text_w(ui, reset_label, &chip_f) + 22.0;
                let close_w = 30.0;
                let reset_rect = Rect::from_min_size(pos2(fr.max.x - pad - close_w - 8.0 - rw, hy - 14.0), vec2(rw, 28.0));
                let rres = ui.interact(reset_rect, ui.id().with(("history_control", reset_rect.min.x.to_bits(), reset_rect.min.y.to_bits())), Sense::click());
                let rp = ui.painter();
                rp.rect_filled(reset_rect, r(8.0), if rres.hovered() { HOVER } else { Color32::from_rgb(0x20, 0x20, 0x23) });
                rp.rect_stroke(reset_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                if !filters_active { rp.text(reset_rect.center(), Align2::CENTER_CENTER, reset_label, chip_f.clone(), MUTED); }
                else { rp.text(reset_rect.center(), Align2::CENTER_CENTER, reset_label, chip_f.clone(), TEXT); }
                if rres.clicked() && filters_active {
                    state.history_ui.status_filter = StatusFilter::Any;
                    state.history_ui.min_duration_secs = 0;
                    state.history_selected_day = None;
                }
                let close_rect = Rect::from_min_size(pos2(fr.max.x - pad - close_w, hy - 14.0), vec2(close_w, 28.0));
                let cres2 = ui.interact(close_rect, ui.id().with(("history_control", close_rect.min.x.to_bits(), close_rect.min.y.to_bits())), Sense::click());
                let cp2 = ui.painter();
                if cres2.hovered() { cp2.rect_filled(close_rect, r(8.0), HOVER); }
                let cc = close_rect.center();
                let xst = Stroke::new(1.7, TEXT);
                cp2.line_segment([pos2(cc.x - 5.0, cc.y - 5.0), pos2(cc.x + 5.0, cc.y + 5.0)], xst);
                cp2.line_segment([pos2(cc.x + 5.0, cc.y - 5.0), pos2(cc.x - 5.0, cc.y + 5.0)], xst);
                if cres2.clicked() { state.history_ui.filters_open = false; }
                // Group helper closure inline: draw chips with wrap.
                let mut cy = fr.min.y + pad + header_h + group_gap;
                // --- Playback status ---
                p4.text(pos2(fr.min.x + pad, cy + 8.0), Align2::LEFT_CENTER, "Playback status", f(12.0, true), MUTED);
                cy += 20.0;
                let mut cx = fr.min.x + pad;
                let mut row_y = cy;
                for (label, val) in status_opts {
                    let w = chip_w(ui, label);
                    if cx > fr.min.x + pad && cx + w > fr.max.x - pad { cx = fr.min.x + pad; row_y += chip_h + 8.0; }
                    let active = state.history_ui.status_filter == val;
                    let br = Rect::from_min_size(pos2(cx, row_y), vec2(w, chip_h));
                    let br_res = ui.interact(br, ui.id().with(("history_control", br.min.x.to_bits(), br.min.y.to_bits())), Sense::click());
                    let bp = ui.painter();
                    if active {
                        bp.rect_filled(br, r(10.0), ACCENT_DEEP);
                        bp.rect_stroke(br, r(10.0), Stroke::new(1.0, ACCENT_PRIMARY), StrokeKind::Inside);
                    } else {
                        bp.rect_filled(br, r(10.0), if br_res.hovered() { HOVER } else { Color32::from_rgb(0x20, 0x20, 0x23) });
                        bp.rect_stroke(br, r(10.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                    }
                    bp.text(br.center(), Align2::CENTER_CENTER, label, chip_f.clone(), if active { Color32::WHITE } else { TEXT });
                    if br_res.clicked() { state.history_ui.status_filter = val; }
                    cx += w + 8.0;
                }
                cy = row_y + chip_h + group_gap;
                // --- Minimum watch time ---
                p4.text(pos2(fr.min.x + pad, cy + 8.0), Align2::LEFT_CENTER, "Minimum watch time", f(12.0, true), MUTED);
                cy += 20.0;
                let mut cx2 = fr.min.x + pad;
                let mut row_y2 = cy;
                for (label, secs) in dur_opts {
                    let w = chip_w(ui, label);
                    if cx2 > fr.min.x + pad && cx2 + w > fr.max.x - pad { cx2 = fr.min.x + pad; row_y2 += chip_h + 8.0; }
                    let active = state.history_ui.min_duration_secs == secs;
                    let br = Rect::from_min_size(pos2(cx2, row_y2), vec2(w, chip_h));
                    let br_res = ui.interact(br, ui.id().with(("history_control", br.min.x.to_bits(), br.min.y.to_bits())), Sense::click());
                    let bp = ui.painter();
                    if active {
                        bp.rect_filled(br, r(10.0), ACCENT_DEEP);
                        bp.rect_stroke(br, r(10.0), Stroke::new(1.0, ACCENT_PRIMARY), StrokeKind::Inside);
                    } else {
                        bp.rect_filled(br, r(10.0), if br_res.hovered() { HOVER } else { Color32::from_rgb(0x20, 0x20, 0x23) });
                        bp.rect_stroke(br, r(10.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                    }
                    bp.text(br.center(), Align2::CENTER_CENTER, label, chip_f.clone(), if active { Color32::WHITE } else { TEXT });
                    if br_res.clicked() { state.history_ui.min_duration_secs = secs; }
                    cx2 += w + 8.0;
                }
                // --- Selected day (existing semantics) ---
                if let Some(sel_day) = state.history_selected_day {
                    let dy = row_y2 + chip_h + group_gap;
                    p4.text(pos2(fr.min.x + pad, dy + 8.0), Align2::LEFT_CENTER, "Day", f(12.0, true), MUTED);
                    let chip = format!("{}  x", sel_day.format("%d %b %Y"));
                    let w = text_w(ui, &chip, &chip_f) + 24.0;
                    let br = Rect::from_min_size(pos2(fr.min.x + pad + 52.0, dy - 6.0), vec2(w, chip_h));
                    let br_res = ui.interact(br, ui.id().with(("history_control", br.min.x.to_bits(), br.min.y.to_bits())), Sense::click());
                    let bp = ui.painter();
                    bp.rect_filled(br, r(10.0), ACCENT_DEEP);
                    bp.rect_stroke(br, r(10.0), Stroke::new(1.0, ACCENT_PRIMARY), StrokeKind::Inside);
                    bp.text(br.center(), Align2::CENTER_CENTER, chip, chip_f.clone(), Color32::WHITE);
                    let _ = br_res.clone().on_hover_text("Clear day filter");
                    if br_res.clicked() { state.history_selected_day = None; }
                }
                ui.allocate_space(vec2(avail, fh + 12.0));
            }

            // ---- Filter + group ----
            let media_filter = state.history_ui.media_filter;
            let status_filter = state.history_ui.status_filter;
            let min_dur = state.history_ui.min_duration_secs;
            let mut filtered: Vec<(&DayGroup, Vec<&crate::history::data::HistoryItem>)> = Vec::new();
            for g in snapshot.day_groups.iter() {
                if let Some(sel) = state.history_selected_day {
                    if g.date != sel {
                        continue;
                    }
                }
                let mut matched: Vec<&crate::history::data::HistoryItem> = g
                    .items
                    .iter()
                    .filter(|item| {
                        // legacy pill still honored
                        let seg_ok = match state.history_filter {
                            crate::view_models::HistoryFilterPill::StoppedEarly => !item.marked_done && item.progress < 0.90,
                            crate::view_models::HistoryFilterPill::Finished => item.marked_done || item.progress >= 0.90,
                            _ => true,
                        };
                        let kind_ok = kind_matches(media_filter, item);
                        let q_ok = search_q.is_empty()
                            || item.title.to_lowercase().contains(&search_q)
                            || item.parent_folder_str.to_lowercase().contains(&search_q)
                            || item.episode.as_deref().map(|e| e.to_lowercase().contains(&search_q)).unwrap_or(false);
                        let status_ok = match status_filter {
                            StatusFilter::Any => true,
                            StatusFilter::Completed => item.marked_done || item.progress >= 0.90,
                            StatusFilter::InProgress => !(item.marked_done || item.progress >= 0.90),
                        };
                        let dur_ok = item.watched_secs >= min_dur;
                        seg_ok && kind_ok && q_ok && status_ok && dur_ok
                    })
                    .collect();
                match state.history_ui.sort {
                    SortKind::Newest => matched.sort_by(|a, b| b.last_watched.cmp(&a.last_watched)),
                    SortKind::Oldest => matched.sort_by(|a, b| a.last_watched.cmp(&b.last_watched)),
                    SortKind::Title => matched.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
                    SortKind::Duration => matched.sort_by(|a, b| b.watched_secs.cmp(&a.watched_secs)),
                    SortKind::Progress => matched.sort_by(|a, b| b.progress.partial_cmp(&a.progress).unwrap_or(std::cmp::Ordering::Equal)),
                }
                if !matched.is_empty() {
                    filtered.push((g, matched));
                }
            }
            // Oldest sort reverses day order display
            if state.history_ui.sort == SortKind::Oldest {
                filtered.reverse();
            }

            if filtered.is_empty() {
                let ey = ui.cursor().min.y;
                let eh = 180.0;
                let er = Rect::from_min_size(pos2(x, ey), vec2(avail, eh));
                let ep = ui.painter();
                ep.rect_filled(er, r(12.0), CARD);
                ep.rect_stroke(er, r(12.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                let has_data = snapshot.day_groups.iter().any(|g| !g.items.is_empty());
                let (ttl, sub) = if !has_data {
                    ("No watch history yet", "Play something and your history, progress and stats will appear here.")
                } else {
                    ("No history matches your filters", "Try a different search, category or filter.")
                };
                ep.text(er.center() + vec2(0.0, -14.0), Align2::CENTER_CENTER, ttl, f(16.0, true), TEXT);
                ep.text(er.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, sub, f(13.0, false), MUTED);
                if has_data {
                    let bl = "Clear filters";
                    let bw = text_w(ui, bl, &f(12.5, true)) + 28.0;
                    let br = Rect::from_min_size(pos2(er.center().x - bw * 0.5, er.center().y + 30.0), vec2(bw, 32.0));
                    let bres = ui.interact(br, ui.id().with(("history_control", br.min.x.to_bits(), br.min.y.to_bits())), Sense::click());
                    let bp = ui.painter();
                    bp.rect_filled(br, r(8.0), ACCENT);
                    bp.text(br.center(), Align2::CENTER_CENTER, bl, f(12.5, true), Color32::WHITE);
                    if bres.clicked() {
                        state.history_ui.media_filter = MediaFilter::All;
                        state.history_ui.status_filter = StatusFilter::Any;
                        state.history_ui.min_duration_secs = 0;
                        state.history_selected_day = None;
                        state.history_search.clear();
                        state.history_filter = crate::view_models::HistoryFilterPill::All;
                    }
                }
                ui.allocate_space(vec2(avail, eh + 12.0));
            } else {
                // Virtualized flat list
                enum Flat<'a> {
                    Header { group: &'a DayGroup, count: usize, total_secs: u32 },
                    Row { item: &'a crate::history::data::HistoryItem, key: String, height: f32 },
                    Panel { item: &'a crate::history::data::HistoryItem, key: String },
                }
                let hdr_h = 34.0f32;
                let row_h = measure_row_height_for_width(avail, 1.0);
                let expanded_h = measure_expanded_header_height(1.0);
                let panel_h = measure_expanded_height(1.0);
                let group_gap = 6.0f32;
                let tail = 30.0f32;

                let mut flat: Vec<Flat> = Vec::new();
                let mut total_h = 0.0f32;
                for (g, matched) in &filtered {
                    let mut uniq: HashSet<&str> = HashSet::new();
                    let mut tot: u32 = 0;
                    for it in matched.iter() {
                        uniq.insert(it.fingerprint.as_str());
                        tot = tot.saturating_add(it.watched_secs);
                    }
                    flat.push(Flat::Header { group: g, count: uniq.len(), total_secs: tot });
                    total_h += hdr_h;
                    if !state.history_ui.collapsed_days.contains(&g.date) {
                        for it in matched.iter() {
                            let key = format!("{}|{}", it.fingerprint, it.day);
                            let is_exp = state.history_ui.expanded.contains(&key);
                            let rh = if is_exp { expanded_h } else { row_h };
                            flat.push(Flat::Row { item: it, key: key.clone(), height: rh });
                            // Expanded header touches its panel (unified container).
                            total_h += rh + if is_exp { PANEL_GAP } else { ROW_GAP };
                            if is_exp {
                                flat.push(Flat::Panel { item: it, key });
                                total_h += panel_h + PANEL_GAP;
                            }
                        }
                    }
                    total_h += group_gap;
                }
                total_h += tail;

                let list_top = ui.cursor().min.y;
                let (_, list_rect) = ui.allocate_space(vec2(avail, total_h));
                let clip = ui.clip_rect();
                let vis_top = clip.min.y;
                let vis_bottom = clip.max.y;
                let mut yy = list_rect.min.y;
                let _ = list_top;

                // sticky header candidate
                let mut sticky: Option<(Rect, &DayGroup, usize, u32)> = None;
                let mut first_visible_header_top: Option<f32> = None;

                for (idx, entry) in flat.iter().enumerate() {
                    // Expanded header->panel gap is PANEL_GAP; every other row
                    // step is ROW_GAP (pre-gap applied via yy offset below).
                    let h = match entry {
                        Flat::Header { .. } => hdr_h,
                        Flat::Row { height, key, .. } => *height + if state.history_ui.expanded.contains(key) { PANEL_GAP } else { ROW_GAP },
                        Flat::Panel { .. } => panel_h + PANEL_GAP,
                    };
                    let rrect = Rect::from_min_size(pos2(list_rect.min.x, yy), vec2(avail, h));
                    let visible = yy + h >= vis_top - 40.0 && yy <= vis_bottom + 40.0;
                    if visible {
                        let mut item_ui = ui.new_child(
                            egui::UiBuilder::new().max_rect(rrect).id_salt(("hist_flat", idx)),
                        );
                        match entry {
                            Flat::Header { group, count, total_secs } => {
                                if first_visible_header_top.is_none() {
                                    first_visible_header_top = Some(yy);
                                }
                                render_day_header(&mut item_ui, rrect, group, *count, *total_secs, state.history_ui.collapsed_days.contains(&group.date), 1.0);
                                // click toggles collapse: use transparent overlay
                                let resp = item_ui.allocate_rect(rrect, Sense::click());
                                if resp.clicked() {
                                    if state.history_ui.collapsed_days.contains(&group.date) {
                                        state.history_ui.collapsed_days.remove(&group.date);
                                    } else {
                                        state.history_ui.collapsed_days.insert(group.date);
                                    }
                                }
                                if resp.hovered() {
                                    item_ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                            }
                            Flat::Row { item, key, height } => {
                                let inner_rect = Rect::from_min_size(rrect.min, vec2(avail, *height));
                                let is_exp = state.history_ui.expanded.contains(key);
                                let is_fav = state.favourites.contains(&item.fingerprint);
                                let has_bm = state.history_ui.bookmarks.contains(&item.fingerprint);
                                let out = render_history_row(
                                    &mut item_ui,
                                    textures,
                                    inner_rect,
                                    item,
                                    trakt_connected,
                                    true,
                                    true,
                                    is_fav,
                                    has_bm,
                                    is_exp,
                                    1.0,
                                );
                                let was_expand = matches!(out, RowOutcome::ToggleExpand);
                                handle_row_outcome(out, item, state, &mut action, trakt_connected);
                                if was_expand {
                                    if is_exp {
                                        state.history_ui.expanded.remove(key);
                                    } else {
                                        state.history_ui.expanded.insert(key.clone());
                                    }
                                }
                            }
                            Flat::Panel { item, key } => {
                                let _ = key;
                                let inner_rect = Rect::from_min_size(rrect.min, vec2(avail, panel_h));
                                let is_fav = state.favourites.contains(&item.fingerprint);
                                let has_bm = state.history_ui.bookmarks.contains(&item.fingerprint);
                                let out = render_expanded_panel(
                                    &mut item_ui,
                                    textures,
                                    inner_rect,
                                    item,
                                    is_fav,
                                    has_bm,
                                    trakt_connected,
                                    1.0,
                                );
                                let was_expand = matches!(out, RowOutcome::ToggleExpand);
                                handle_row_outcome(out, item, state, &mut action, trakt_connected);
                                let _ = was_expand;
                            }
                        }
                    } else if let Flat::Header { group, count, total_secs } = entry {
                        if yy + h < vis_top {
                            sticky = Some((rrect, group, *count, *total_secs));
                        }
                    }
                    yy += h;
                }

                if let Some((_, sgroup, scount, stot)) = sticky {
                    // Only stick if the next visible header hasn't scrolled into place
                    let stick_top = vis_top.max(list_rect.min.y);
                    let show_sticky = first_visible_header_top.map(|t| t > stick_top + hdr_h).unwrap_or(true);
                    if show_sticky {
                        let srect = Rect::from_min_size(pos2(list_rect.min.x, stick_top), vec2(avail, hdr_h));
                        let sp2 = ui.painter();
                        sp2.rect_filled(srect, r(8.0), BG);
                        render_day_header(ui, srect, sgroup, scount, stot, state.history_ui.collapsed_days.contains(&sgroup.date), 1.0);
                        let resp = ui.allocate_rect(srect, Sense::click());
                        if resp.clicked() {
                            if state.history_ui.collapsed_days.contains(&sgroup.date) {
                                state.history_ui.collapsed_days.remove(&sgroup.date);
                            } else {
                                state.history_ui.collapsed_days.insert(sgroup.date);
                            }
                        }
                    }
                }
            }
        });
    });
    let _ = scroll_out;

    // ---- Right rail ----
    if rail_w > 0.0 {
        let rail_x = pad_x + main_w + rail_gap;
        let rail_rect = Rect::from_min_size(
            pos2(available.min.x + rail_x, available.min.y + 52.0),
            vec2(rail_w, available.height() - 52.0),
        );
        let mut rail_ui = outer_ui.new_child(
            egui::UiBuilder::new().max_rect(rail_rect).id_salt("hist_rail_child"),
        );
        rail_ui.shrink_clip_rect(rail_rect);
        crate::ui_helpers::apply_slim_dark_scrollbar_style(rail_ui.style_mut());
        let total_rail_h = heatmap_height(state.history_ui.range)
            + chart_height()
            + 10.0
            + most_height(most_watched.len())
            + 10.0
            + tools_height(trakt_connected)
            + 10.0;
        let rail_scroll = egui::ScrollArea::vertical()
            .id_salt("hist_rail_scroll")
            .auto_shrink([false; 2])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(&mut rail_ui, |ui| {
                ui.set_width(rail_w);
                let (inner, _) = ui.allocate_exact_size(vec2(rail_w, total_rail_h), Sense::hover());
                let mut panel_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("hist_panel_child"));
                let out = render_analytics_panel(
                    &mut panel_ui,
                    textures,
                    inner,
                    &snapshot.day_stats,
                    &most_watched,
                    state.history_ui.range,
                    state.history_selected_day,
                    trakt_connected,
                    1.0,
                );
                match out {
                    RailOutcome::ToggleDay(d) => {
                        if state.history_selected_day == Some(d) {
                            state.history_selected_day = None;
                        } else {
                            state.history_selected_day = Some(d);
                        }
                        if state.history_selected_day.is_some() {
                            state.history_ui.filters_open = true;
                        }
                    }
                    RailOutcome::SelectRange(rg) => {
                        state.history_ui.range = rg;
                    }
                    RailOutcome::ExportHistory => {
                        state.history_ui.export_menu_open = true;
                    }
                    RailOutcome::ClearHistory => {
                        state.history_ui.clear_confirm_open = true;
                    }
                    RailOutcome::SyncHistory => {
                        if trakt_connected && !state.history_ui.syncing {
                            state.history_ui.syncing = true;
                            action = ShellAction::SyncTraktHistory;
                        }
                    }
                    RailOutcome::OpenMostWatched(fp) => {
                        state.selected_media_info = Some(fp);
                    }
                    RailOutcome::None => {}
                }
            });
        let _ = rail_scroll;
    } else if total_w < 1080.0 {
        // Analytics toggle (small screens): button top-right of main area toggles drawer below header
        // Rendered as overlay button; panel itself shown inside main scroll end is complex,
        // so use a collapsible section appended via a floating button that toggles into a bottom sheet.
        // Implementation: small "Analytics" button in header area handled by filters panel;
        // simplest robust approach: show panel as second ScrollArea at bottom when toggled.
        let btn_label = if state.history_ui.analytics_open { "Hide analytics" } else { "Analytics" };
        let bf = f(12.5, true);
        let bw = text_w(outer_ui, btn_label, &bf) + 28.0;
        let brect = Rect::from_min_size(pos2(available.max.x - pad_x - bw, available.min.y + 10.0), vec2(bw, 32.0));
        let bresp = outer_ui.allocate_rect(brect, Sense::click());
        let bp = outer_ui.painter();
        bp.rect_filled(brect, r(8.0), CARD);
        bp.rect_stroke(brect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
        bp.text(brect.center(), Align2::CENTER_CENTER, btn_label, bf, TEXT);
        if bresp.hovered() {
            outer_ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if bresp.clicked() {
            state.history_ui.analytics_open = !state.history_ui.analytics_open;
        }
        if state.history_ui.analytics_open {
            let sheet_h = (available.height() * 0.55).clamp(320.0, 560.0);
            let sheet = Rect::from_min_size(
                pos2(available.min.x + pad_x, available.max.y - sheet_h - 12.0),
                vec2(main_w, sheet_h),
            );
            let sp = outer_ui.painter();
            sp.rect_filled(sheet, r(12.0), Color32::from_rgb(0x11, 0x11, 0x13));
            sp.rect_stroke(sheet, r(12.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            let mut sheet_ui = outer_ui.new_child(egui::UiBuilder::new().max_rect(sheet).id_salt("hist_sheet_child"));
            sheet_ui.shrink_clip_rect(sheet);
            crate::ui_helpers::apply_slim_dark_scrollbar_style(sheet_ui.style_mut());
            let total_rail_h = heatmap_height(state.history_ui.range)
                + chart_height()
                + 10.0
                + most_height(most_watched.len())
                + 10.0
                + tools_height(trakt_connected)
                + 10.0;
            let _ = egui::ScrollArea::vertical()
                .id_salt("hist_sheet_scroll")
                .auto_shrink([false; 2])
                .show(&mut sheet_ui, |ui| {
                    ui.set_width(main_w);
                    ui.add_space(10.0);
                    let (inner, _) = ui.allocate_exact_size(vec2(main_w - 20.0, total_rail_h), Sense::hover());
                    let inner = inner.translate(vec2(10.0, 0.0));
                    let mut panel_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("hist_sheet_panel"));
                    let out = render_analytics_panel(
                        &mut panel_ui,
                        textures,
                        inner,
                        &snapshot.day_stats,
                        &most_watched,
                        state.history_ui.range,
                        state.history_selected_day,
                        trakt_connected,
                        1.0,
                    );
                    match out {
                        RailOutcome::ToggleDay(d) => {
                            if state.history_selected_day == Some(d) {
                                state.history_selected_day = None;
                            } else {
                                state.history_selected_day = Some(d);
                            }
                        }
                        RailOutcome::SelectRange(rg) => {
                            state.history_ui.range = rg;
                        }
                        RailOutcome::ExportHistory => {
                            state.history_ui.export_menu_open = true;
                        }
                        RailOutcome::ClearHistory => {
                            state.history_ui.clear_confirm_open = true;
                        }
                        RailOutcome::SyncHistory => {
                            if trakt_connected && !state.history_ui.syncing {
                                state.history_ui.syncing = true;
                                action = ShellAction::SyncTraktHistory;
                            }
                        }
                        RailOutcome::OpenMostWatched(fp) => {
                            state.selected_media_info = Some(fp);
                        }
                        RailOutcome::None => {}
                    }
                });
        }
    }

    // ---- Export popover ----
    if state.history_ui.export_menu_open {
        if let Some(act) = render_export_popover(outer_ui, state, available, 1.0) {
            action = act;
        }
    }
    // ---- Clear confirm popover ----
    if state.history_ui.clear_confirm_open {
        let anchor = Rect::from_min_size(pos2(available.min.x + pad_x + main_w - 240.0, available.min.y + 56.0), vec2(240.0, 34.0));
        if let Some(act) = render_clear_confirm_popover_anchor(outer_ui, state, anchor, available, 1.0) {
            action = act;
        }
    }

    if let crate::ui_kit::ToastOutcome::Undo(session_id) =
        crate::ui_kit::Toast::show(outer_ui, available, &mut state.history_ui.toast, 1.0)
    {
        state.history_ui.removed_session_ids.remove(&session_id);
        action = ShellAction::UndoDeleteHistorySession(session_id);
    }

    state.history_ui.debug.paint(outer_ui, available, 1.0);
    action
}

fn handle_row_outcome(
    out: RowOutcome,
    item: &crate::history::data::HistoryItem,
    state: &mut ShellState,
    action: &mut ShellAction,
    trakt_connected: bool,
) {
    match out {
        RowOutcome::None | RowOutcome::ToggleExpand => {}
        RowOutcome::Resume { path, start_secs } => {
            *action = ShellAction::PlayMediaFromMiniBar {
                path,
                start_secs,
                audio_only: false,
            };
        }
        RowOutcome::RemoveSession { session_id, title } => {
            state.history_ui.removed_session_ids.insert(session_id.clone());
            state.history_ui.toast = Some(ToastState {
                message: format!("Removed {title}"),
                action_label: Some("Undo".to_string()),
                undo_session_id: Some(session_id.clone()),
                expires_at: std::time::Instant::now() + std::time::Duration::from_secs(5),
            });
            *action = ShellAction::DeleteHistorySession(session_id);
        }
        RowOutcome::OpenFolder { file_path, folder_str } => {
            if !open_folder_in_os(&file_path, &folder_str) {
                state.history_ui.toast = Some(ToastState {
                    message: "Folder not found".to_string(),
                    action_label: None,
                    undo_session_id: None,
                    expires_at: std::time::Instant::now() + std::time::Duration::from_secs(4),
                });
            }
        }
        RowOutcome::ToggleFavourite(fp) => {
            *action = ShellAction::ToggleFavourite(fp);
        }
        RowOutcome::OpenDetails(fp) => {
            state.selected_media_info = Some(fp);
        }
        RowOutcome::ToggleBookmark(fp) => {
            // handled after scroll via pending channel (needs ctx); stash title in toast-less action:
            // directly flip local set and emit Save/Delete here — title/pos from item.
            if state.history_ui.bookmarks.contains(&fp) {
                state.history_ui.bookmarks.remove(&fp);
                *action = ShellAction::DeleteBookmark(fp);
            } else {
                state.history_ui.bookmarks.insert(fp.clone());
                *action = ShellAction::SaveBookmark(crate::history::BookmarkRequest {
                    fingerprint: fp,
                    title: item.title.clone(),
                    start_secs: item.paused_at_secs as f64,
                });
            }
        }
        RowOutcome::MarkTrakt(payload) => {
            if trakt_connected {
                state.history_ui.trakt.mark_optimistic(&payload.fingerprint);
                state.history_ui.toast = Some(ToastState {
                    message: "Marked watched on Trakt".to_string(),
                    action_label: None,
                    undo_session_id: None,
                    expires_at: std::time::Instant::now() + std::time::Duration::from_secs(4),
                });
                *action = ShellAction::MarkTraktWatched(payload);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum StatIcon {
    Play,
    Clock,
    Calendar,
    Flame,
}

struct StatCard {
    icon: StatIcon,
    value: String,
    label: String,
    sub: String,
    sub_color: Color32,
    streak: Option<Vec<bool>>,
}

fn draw_stat_icon(p: &egui::Painter, c: egui::Pos2, icon: StatIcon) {
    // ~26–28px glyphs. Play/clock/calendar are outlined in muted grey;
    // flame is outlined in the primary red on its burgundy card.
    let st = Stroke::new(1.9, MUTED);
    match icon {
        StatIcon::Play => {
            // Outlined play triangle (~26px tall), reference-style.
            let pts = vec![
                pos2(c.x - 8.0, c.y - 11.0),
                pos2(c.x - 8.0, c.y + 11.0),
                pos2(c.x + 12.0, c.y),
            ];
            p.add(egui::Shape::closed_line(pts, st));
        }
        StatIcon::Clock => {
            p.circle_stroke(c, 13.0, st);
            p.line_segment([c, pos2(c.x, c.y - 8.0)], st);
            p.line_segment([c, pos2(c.x + 6.0, c.y + 2.0)], st);
        }
        StatIcon::Calendar => {
            let rect = Rect::from_center_size(c, vec2(24.0, 22.0));
            p.rect_stroke(rect, r(3.0), st, StrokeKind::Inside);
            p.line_segment([pos2(rect.min.x, rect.min.y + 7.0), pos2(rect.max.x, rect.min.y + 7.0)], st);
            p.line_segment([pos2(c.x - 6.0, rect.min.y - 3.0), pos2(c.x - 6.0, rect.min.y + 3.0)], st);
            p.line_segment([pos2(c.x + 6.0, rect.min.y - 3.0), pos2(c.x + 6.0, rect.min.y + 3.0)], st);
        }
        StatIcon::Flame => {
            // Lucide `flame`: teardrop body with an inner notch, sampled
            // along smooth arcs (recognisable silhouette, not an octagon).
            let mut pts = Vec::with_capacity(30);
            for i in 0..30 {
                let t = (i as f32 / 30.0) * std::f32::consts::TAU;
                // Radius modulated to form the flame tip + right bulge.
                let r = 10.0 + 3.2 * (-t).sin() - 2.0 * (2.0 * t).sin();
                let rr = r.clamp(6.0, 14.0);
                pts.push(pos2(c.x + t.cos() * rr * 0.82, c.y + t.sin() * rr - 1.5));
            }
            // Pull the top point into the characteristic flame tip.
            for pt in pts.iter_mut() {
                let dy = pt.y - (c.y - 14.0);
                if dy.abs() < 3.0 { pt.x += (3.0 - dy.abs()) * 0.35; }
            }
            p.add(egui::Shape::closed_line(pts, Stroke::new(1.9, ACCENT_PRIMARY)));
        }
    }
}

fn render_day_header(
    ui: &mut Ui,
    rect: Rect,
    group: &DayGroup,
    filtered_videos: usize,
    total_secs: u32,
    collapsed: bool,
    scale: f32,
) {
    let _ = scale;
    let today = Local::now().date_naive();
    let yesterday = today - chrono::Duration::days(1);
    let (prefix, pcol) = if group.date == today {
        ("Today  ", ACCENT_PRIMARY)
    } else if group.date == yesterday {
        ("Yesterday  ", ACCENT_PRIMARY)
    } else {
        ("", TEXT)
    };
    let p = ui.painter();
    let cy = rect.center().y;
    let mut x = rect.min.x + 2.0;
    // calendar icon
    let ic = pos2(x + 8.0, cy);
    let ist = Stroke::new(1.6, ACCENT_PRIMARY);
    let irect = Rect::from_center_size(ic, vec2(14.0, 13.0));
    p.rect_stroke(irect, r(2.0), ist, StrokeKind::Inside);
    p.line_segment([pos2(irect.min.x, irect.min.y + 4.0), pos2(irect.max.x, irect.min.y + 4.0)], ist);
    x += 22.0;
    // Reference: 15px semibold, red calendar icon + relative label, white date.
    if !prefix.is_empty() {
        let w = text_w(ui, prefix, &f(15.0, true));
        p.text(pos2(x, cy), Align2::LEFT_CENTER, prefix, f(15.0, true), pcol);
        x += w;
    }
    let ds = group.date.format("%d %b %Y").to_string();
    p.text(pos2(x, cy), Align2::LEFT_CENTER, &ds, f(15.0, true), TEXT);
    x += text_w(ui, &ds, &f(15.0, true)) + 10.0;
    // right meta
    let item_word = if filtered_videos == 1 { "item" } else { "items" };
    let right = format!("{filtered_videos} {item_word} · {}", format_duration_short(total_secs));
    p.text(pos2(rect.max.x - 22.0, cy), Align2::RIGHT_CENTER, &right, f(12.0, false), MUTED);
    // chevron
    let cc = pos2(rect.max.x - 8.0, cy);
    let dy = if collapsed { 4.0 } else { -4.0 };
    let cst = Stroke::new(1.8, MUTED);
    p.line_segment([pos2(cc.x - 5.0, cc.y - dy), pos2(cc.x, cc.y + dy)], cst);
    p.line_segment([pos2(cc.x, cc.y + dy), pos2(cc.x + 5.0, cc.y - dy)], cst);
    let _ = x;
    let _ = HOVER;
}

fn render_export_popover(
    ui: &mut Ui,
    state: &mut ShellState,
    bounds: Rect,
    scale: f32,
) -> Option<ShellAction> {
    let _ = scale;
    let w = 212.0f32;
    let h = 150.0f32;
    let pos = pos2(
        (bounds.max.x - w - 24.0).max(bounds.min.x + 8.0),
        (bounds.min.y + 150.0).min(bounds.max.y - h - 8.0),
    );
    let pop_rect = Rect::from_min_size(pos, vec2(w, h));
    let mut out = None;
    egui::Area::new(ui.scope_id().with("hist_export_pop"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter().clone();
            p.rect_filled(rect, r(10.0), Color32::from_rgb(0x1B, 0x1B, 0x1E));
            p.rect_stroke(rect, r(10.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            p.text(pos2(rect.min.x + 14.0, rect.min.y + 18.0), Align2::LEFT_CENTER, "Export as…", f(13.0, true), TEXT);
            let opts = [
                ("JSON", crate::history::BookmarkRequest::EXPORT_JSON),
                ("CSV", crate::history::BookmarkRequest::EXPORT_CSV),
                ("Text", crate::history::BookmarkRequest::EXPORT_TXT),
            ];
            let mut yy = rect.min.y + 34.0;
            for (label, kind) in opts {
                let br = Rect::from_min_size(pos2(rect.min.x + 12.0, yy), vec2(w - 24.0, 32.0));
                let resp = ui.allocate_rect(br, Sense::click());
                if resp.hovered() {
                    p.rect_filled(br, r(8.0), HOVER);
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                p.text(pos2(br.min.x + 10.0, br.center().y), Align2::LEFT_CENTER, label, f(12.5, false), TEXT);
                if resp.clicked() {
                    out = Some(ShellAction::ExportHistory(kind));
                    state.history_ui.export_menu_open = false;
                }
                yy += 36.0;
            }
        });
    if ui.input(|i| i.pointer.any_pressed())
        && !ui.rect_contains_pointer(pop_rect)
    {
        state.history_ui.export_menu_open = false;
    }
    out
}

fn render_clear_confirm_popover_anchor(
    ui: &mut Ui,
    state: &mut ShellState,
    anchor: Rect,
    bounds: Rect,
    scale: f32,
) -> Option<ShellAction> {
    let _ = scale;
    let w = 248.0f32;
    let h = 102.0f32;
    let pos = pos2(
        anchor.min.x.clamp(bounds.min.x + 8.0, (bounds.max.x - w - 8.0).max(bounds.min.x + 8.0)),
        anchor.max.y + 6.0,
    );
    let pop_rect = Rect::from_min_size(pos, vec2(w, h));
    let mut out = None;
    egui::Area::new(ui.scope_id().with("hist_clear_pop"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, r(10.0), Color32::from_rgb(0x1B, 0x1B, 0x1E));
            p.rect_stroke(rect, r(10.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            p.text(
                pos2(rect.min.x + 14.0, rect.min.y + 18.0),
                Align2::LEFT_CENTER,
                "Clear all watch history?",
                f(13.0, true),
                TEXT,
            );
            p.text(
                pos2(rect.min.x + 14.0, rect.min.y + 38.0),
                Align2::LEFT_CENTER,
                "This removes every watch record.",
                f(11.5, false),
                MUTED,
            );
            let by = rect.max.y - 42.0;
            let cancel = Rect::from_min_size(pos2(rect.min.x + 14.0, by), vec2(92.0, 30.0));
            let confirm = Rect::from_min_size(pos2(rect.max.x - 106.0, by), vec2(92.0, 30.0));
            let cres = ui.allocate_rect(cancel, Sense::click());
            let cp = ui.painter();
            cp.rect_filled(cancel, r(8.0), CARD);
            cp.rect_stroke(cancel, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
            cp.text(cancel.center(), Align2::CENTER_CENTER, "Cancel", f(12.5, false), TEXT);
            if cres.clicked() {
                state.history_ui.clear_confirm_open = false;
            }
            let dres = ui.allocate_rect(confirm, Sense::click());
            let dp = ui.painter();
            dp.rect_filled(confirm, r(8.0), ACCENT);
            dp.text(confirm.center(), Align2::CENTER_CENTER, "Clear all", f(12.5, true), Color32::WHITE);
            if dres.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if dres.clicked() {
                state.history_ui.clear_confirm_open = false;
                state.history_ui.removed_session_ids.clear();
                out = Some(ShellAction::ClearHistory { reset_positions: false });
            }
        });
    if ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(pop_rect) && !ui.rect_contains_pointer(anchor) {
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
            let arg = format!("/select,\"{}\"", file_path.display());
            let _ = std::process::Command::new("explorer").raw_arg_compat(&arg).spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(folder_str).spawn();
        }
        return true;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = file_path;
        let _ = std::process::Command::new("xdg-open").arg(folder_str).spawn();
        true
    }
}

#[cfg(target_os = "windows")]
trait CommandRawArgCompat {
    fn raw_arg_compat(&mut self, arg: &str) -> &mut Self;
}

#[cfg(target_os = "windows")]
impl CommandRawArgCompat for std::process::Command {
    fn raw_arg_compat(&mut self, arg: &str) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.raw_arg(arg)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BookmarkRequest {
    pub fingerprint: String,
    pub title: String,
    pub start_secs: f64,
}

impl BookmarkRequest {
    pub const EXPORT_JSON: u8 = 0;
    pub const EXPORT_CSV: u8 = 1;
    pub const EXPORT_TXT: u8 = 2;
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn sort_menu_opens_with_primary_click() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let mut textures = LruTextureCache::new();
        let mut click_at = None;
        let mut menu_visible = false;
        for frame in 0..5 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1680.0, 960.0))),
                ..Default::default()
            };
            if frame == 2 || frame == 3 {
                let pos = click_at.expect("sort control was rendered");
                input.events = vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed: frame == 2,
                    modifiers: egui::Modifiers::default(),
                }];
            }
            let mut output = ctx.run_ui(input, |ui| {
                let bounds = Rect::from_min_max(pos2(280.0, 40.0), pos2(1680.0, 960.0));
                let mut content = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                render_history_page(&mut content, &mut textures, &mut state, &[], &[]);
            });
            output.textures_delta.clear();
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    if text.galley.job.text.starts_with("Date (Newest)") {
                        click_at = Some(text.pos + vec2(10.0, 6.0));
                    }
                    if frame >= 3 && text.galley.job.text.contains("Date (Oldest)") {
                        menu_visible = true;
                    }
                }
            }
        }
        assert!(menu_visible, "sort menu must open on ordinary left click");
    }

    #[test]
    fn history_header_and_analytics_respect_content_origin() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let mut textures = LruTextureCache::new();
        let mut found_header = false;
        let mut found_activity = false;
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1680.0, 960.0))),
                ..Default::default()
            }, |ui| {
                let bounds = Rect::from_min_max(pos2(280.0, 40.0), pos2(1680.0, 960.0));
                let mut content = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                render_history_page(&mut content, &mut textures, &mut state, &[], &[]);
            });
            output.textures_delta.clear();
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    match text.galley.job.text.as_str() {
                        "Watch History" => {
                            assert!(text.pos.x >= 302.0, "history header overlapped the sidebar");
                            found_header = true;
                        }
                        "Activity" => {
                            assert!(text.pos.x >= 1350.0, "analytics did not use the content origin");
                            found_activity = true;
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(found_header && found_activity);
    }
}

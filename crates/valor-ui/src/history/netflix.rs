use crate::history::data::{build_history_snapshot, format_duration_short, most_watched_in_range, DayGroup};
use crate::history::heatmap::{
    activity_days, activity_height, chart_height, most_height, render_analytics_panel, tools_height, RailOutcome,
};
use crate::history::row::{
    detail_height, measure_row_height_for_width, render_expanded_panel, render_history_row,
    RowOutcome, ACCENT, ACCENT_PRIMARY, ACCENT_SURFACE, BG, BORDER, CARD, CONTROL, HOVER, MUTED, PANEL_GAP, ROW_GAP,
    TEXT,
};
use crate::history::{MediaFilter, SortKind, StatusFilter};

use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::texture_cache::LruTextureCache;
use crate::ui_kit::ToastState;
use chrono::{Datelike, Local};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind, Ui};
use std::collections::HashSet;

use valor_core::models::{MediaItem, WatchSession};

mod media_info;
pub(crate) use media_info::media_info;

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

pub(super) fn history_menu<'a>(button: &'a egui::Response) -> egui::Popup<'a> {
    egui::Popup::menu(button).frame(egui::Frame::popup(&button.ctx.global_style())
        .fill(Color32::from_rgb(31, 26, 32)).stroke(Stroke::new(1., Color32::from_rgb(70, 53, 62)))
        .corner_radius(11).inner_margin(5))
}

pub(super) fn menu_item(ui: &mut Ui, icon: &'static str, label: &str, selected: bool) -> bool {
    let color = if icon == "trash" || selected { Color32::from_rgb(255, 131, 145) } else { TEXT };
    crate::ui_kit::menu_action(ui, if selected { "check" } else { icon }, label, color,
        Color32::from_rgb(56, 43, 51), selected.then_some(ACCENT_SURFACE))
}

fn filter_choices<T: Copy + PartialEq>(ui: &mut Ui, title: &str, options: &[(&str, T)], selected: &mut T) {
    ui.label(egui::RichText::new(title).size(12.0).color(MUTED));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.spacing_mut().button_padding = vec2(10.0, 7.0);
        for &(label, value) in options {
            let active = *selected == value;
            let button = egui::Button::new(egui::RichText::new(label).size(12.5).color(TEXT))
                .fill(if active { ACCENT_SURFACE } else { CONTROL })
                .stroke(Stroke::new(1.0, if active { ACCENT_PRIMARY } else { BORDER }))
                .corner_radius(7);
            if ui.add(button).clicked() {
                *selected = value;
            }
        }
    });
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

    if state.history_ui.repeat_watch.is_none() && state.selected_media_info.is_none() && outer_ui.input(|i| i.key_pressed(Key::Escape)) {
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

    // The shell paints the gradient across the entire window before centering this page.

    let current_year = Local::now().date_naive().year();
    let selected_year = state.history_ui.selected_year.unwrap_or(current_year);
    let cache_key = (
        sessions.len(),
        items.len(),
        selected_year,
        trakt_connected,
        state.history_ui.removed_session_ids.len(),
        state.history_ui.trakt.confirmed_marks.len() + state.history_ui.trakt.watched_keys.len(),
        state.tmdb_series_cache.len(),
    );
    // Session counts stay unchanged while playback updates an existing record.
    // Include values so returning to History never displays stale progress.
    use std::hash::{Hash, Hasher};
    let mut revision = std::collections::hash_map::DefaultHasher::new();
    state.data_revision.hash(&mut revision);
    for session in sessions {
        session.id.hash(&mut revision);
        session.end_time.hash(&mut revision);
        session.end_pos_secs.to_bits().hash(&mut revision);
        session.start_pos_secs.to_bits().hash(&mut revision);
    }
    let revision = revision.finish();
    if state.history_ui.cached_snapshot.is_none()
        || state.history_ui.cached_key != cache_key
        || state.history_ui.cached_revision != revision
    {
        let snap = build_history_snapshot(
            sessions,
            items,
            &state.tmdb_series_cache,
            &state.tmdb_library_details,
            &state.history_ui.trakt.watched_keys,
            &state.history_ui.trakt.confirmed_marks,
            &state.history_ui.removed_session_ids,
            selected_year,
            trakt_connected,
        );
        state.history_ui.cached_snapshot = Some(snap);
        state.history_ui.cached_key = cache_key;
        state.history_ui.cached_revision = revision;
    }
    let snapshot = state.history_ui.cached_snapshot.clone().unwrap();

    let days = activity_days(state.history_ui.range, &snapshot.day_stats, Local::now().date_naive());
    let most_watched = most_watched_in_range(&snapshot.day_groups, days);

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
    let pad_x = if total_w < 760.0 { 12.0 } else { 24.0 };
    // Width already excludes the navigation sidebar.
    let show_rail = total_w >= 1280.0 && available.height() >= 580.0;
    let rail_w = if show_rail {
        (total_w * 0.22).clamp(300.0, 340.0)
    } else {
        0.0
    };
    let rail_gap = if show_rail { 24.0 } else { 0.0 };
    let main_w = (total_w - pad_x * 2.0 - rail_w - rail_gap).max(1.0);
    // Give the scrollbar its own gutter. Keep the header and cards aligned.
    let gutter = if show_rail { rail_gap * 0.5 } else { pad_x };
    let main_rect = Rect::from_min_size(
        available.min + vec2(pad_x, 18.0),
        vec2(main_w + gutter, available.height() - 18.0),
    );
    let mut scroll_ui = outer_ui.new_child(egui::UiBuilder::new().max_rect(main_rect).id_salt("hist_main_child"));
    scroll_ui.shrink_clip_rect(main_rect);
    crate::ui_helpers::apply_slim_dark_scrollbar_style(scroll_ui.style_mut());

    let scroll_out = scroll_ui.scope(|ui| {
        ui.set_width(ui.available_width());
        let p = ui.painter().clone();
        let x = ui.cursor().min.x;
        let avail = main_w;
        let top_y = ui.cursor().min.y;
        let compact = avail < 410.0;
        p.text(
            pos2(x, top_y + 20.0),
            Align2::LEFT_CENTER,
            "Watch History",
            f(if compact { 21.0 } else { 28.0 }, true),
            TEXT,
        );
        let sync_label = if state.history_ui.syncing {
            "Syncing…"
        } else {
            "Sync History"
        };
        let sf = f(13.0, false);
        let sw = if compact { 34.0 } else { 128.0 };
        let sh = 36.0f32;
        let menu_w = 40.0f32;
        let menu_gap = 10.0f32;
        let sync_rect = Rect::from_min_size(pos2(x + avail - sw - menu_w - menu_gap, top_y + 2.0), vec2(sw, sh));
        let sresp = ui.interact(
            sync_rect,
            ui.id()
                .with(("history_control", sync_rect.min.x.to_bits(), sync_rect.min.y.to_bits())),
            Sense::click(),
        );
        let sp = ui.painter();
        sp.rect_filled(sync_rect, r(8.0), if sresp.hovered() { HOVER } else { CONTROL });
        sp.rect_stroke(sync_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
        // refresh icon (16px, 8px icon-to-text gap)
        let ic = pos2(sync_rect.min.x + 16.0, sync_rect.center().y);
        crate::icons::paint_asset(&sp, Rect::from_center_size(ic, vec2(19., 19.)), "arrows-clockwise", TEXT);
        if !compact {
            sp.text(
                pos2(sync_rect.min.x + 30.0, sync_rect.center().y),
                Align2::LEFT_CENTER,
                sync_label,
                sf,
                TEXT,
            );
        }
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
        let mresp = ui.interact(
            menu_rect,
            ui.id()
                .with(("history_control", menu_rect.min.x.to_bits(), menu_rect.min.y.to_bits())),
            Sense::click(),
        );
        let mp = ui.painter();
        mp.rect_filled(menu_rect, r(8.0), if mresp.hovered() { HOVER } else { CONTROL });
        mp.rect_stroke(menu_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
        crate::icons::paint_asset(mp, Rect::from_center_size(menu_rect.center(), vec2(20., 20.)), "dots-three-vertical", TEXT);
        if mresp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let _ = mresp.clone().on_hover_text("More actions");
        let mut menu_action = ShellAction::None;
        history_menu(&mresp).show(|menu| {
            menu.set_min_width(200.0);
            if menu_item(menu, "folder-open", "Export history…", false) {
                // handled below via export popover toggle in tools; here open filters area export
                state.history_ui.export_menu_open = true;
                menu.close();
            }
            if menu_item(menu, "trash", "Clear history…", false) {
                state.history_ui.clear_confirm_open = true;
                menu.close();
            }
            if trakt_connected && menu_item(menu, "arrows-clockwise", "Sync with Trakt", false) {
                menu_action = ShellAction::SyncTraktHistory;
                menu.close();
            }
        });
        if !matches!(menu_action, ShellAction::None) {
            action = menu_action;
        }

        ui.allocate_space(vec2(avail, 53.0));
        if show_rail {
            let stats = &snapshot.stats;
            let summary = [
                ("Items watched", stats.unique_items.to_string()),
                ("Watch time", format_duration_short(stats.total_watch_secs)),
                ("Active days this year", stats.active_days_year.to_string()),
                ("Streak in days", stats.streak_days.to_string()),
            ];
            let strip = Rect::from_min_size(ui.cursor().min, vec2(avail, 76.0));
            let palette = [
                ("film-strip", Color32::from_rgb(255, 111, 129)),
                ("clock-counter-clockwise", Color32::from_rgb(181, 150, 255)),
                ("check", Color32::from_rgb(103, 217, 196)),
                ("flag", Color32::from_rgb(255, 183, 102)),
            ];
            for (i, (label, value)) in summary.iter().enumerate() {
                let left = x + (avail + 8.) * i as f32 / 4.;
                let tile = Rect::from_min_size(pos2(left, strip.top()), vec2((avail - 24.) / 4., strip.height()));
                let (icon, color) = palette[i];
                let shade = |weight| super::row::lerp_color(CARD, color, weight);
                super::row::paint_rounded_h_gradient(&p, tile, r(10.), shade(0.13), shade(0.025));
                p.rect_stroke(tile, r(10.), Stroke::new(1., shade(0.22)), StrokeKind::Inside);
                let center = pos2(tile.right() - 25., tile.center().y);
                p.circle_filled(center, 16., shade(0.15));
                crate::icons::paint_asset(&p, Rect::from_center_size(center, vec2(19., 19.)), icon, color);
                p.text(
                    pos2(left + 18.0, strip.top() + 22.0),
                    Align2::LEFT_CENTER,
                    label,
                    f(12.0, false),
                    Color32::from_gray(195),
                );
                p.text(
                    pos2(left + 18.0, strip.top() + 49.0),
                    Align2::LEFT_CENTER,
                    value,
                    f(21.0, true),
                    color,
                );
            }
            ui.allocate_space(vec2(avail, 90.0));
        }

        // ---- Toolbar ----
        let toolbar_y = ui.cursor().min.y;
        let pills: [(MediaFilter, String); 4] = [
            (MediaFilter::All, format!("All ({})", count_all.len())),
            (MediaFilter::Shows, format!("Shows ({})", count_shows.len())),
            (MediaFilter::Movies, format!("Movies ({})", count_movies.len())),
            (MediaFilter::Videos, format!("Videos ({})", count_videos.len())),
        ];
        let pill_f = f(if avail < 300.0 { 11.5 } else { 13.0 }, true);
        let mut px = x;
        let pill_h = 32.0;
        let ctrl_h = 36.0;
        let tab_width = pills.iter().map(|(_, label)| text_w(ui, label, &pill_f) + 20.).sum::<f32>();
        let counts = tab_width <= avail;
        let stretch = avail < tab_width + 460.;
        let extra = if stretch && counts { (avail - tab_width) / 4. } else { 0. };
        for (kind, full) in &pills {
            let label = if counts {
                full.as_str()
            } else {
                full.split_whitespace().next().unwrap_or_default()
            };
            let w = if counts {
                text_w(ui, label, &pill_f) + 20.0 + extra
            } else {
                avail / 4.0
            };
            let active = state.history_ui.media_filter == *kind;
            let pr = Rect::from_min_size(pos2(px, toolbar_y + (ctrl_h - pill_h) * 0.5), vec2(w, pill_h));
            let resp = ui.interact(
                pr,
                ui.id()
                    .with(("history_control", pr.min.x.to_bits(), pr.min.y.to_bits())),
                Sense::click(),
            );
            let p3 = ui.painter();
            if active || resp.hovered() {
                p3.rect_filled(pr.shrink2(vec2(2., 0.)), r(8.), if active { ACCENT_SURFACE } else { HOVER });
            }
            p3.text(
                pr.center(),
                Align2::CENTER_CENTER,
                label,
                pill_f.clone(),
                if active { Color32::from_rgb(255, 135, 148) } else if resp.hovered() { TEXT } else { MUTED },
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                state.history_ui.media_filter = *kind;
            }
            px += w;
        }

        let active_count = usize::from(state.history_ui.status_filter != StatusFilter::Any)
            + usize::from(state.history_ui.min_duration_secs > 0)
            + usize::from(state.history_selected_day.is_some());
        let filter_label = if active_count == 0 {
            "Filters".to_owned()
        } else {
            format!("Filters ({active_count})")
        };
        let sort_text = state.history_ui.sort.label().to_string();
        let sort_f = f(13.0, false);
        let filt_w = if active_count > 0 { 104. } else { 86. };
        let sort_w = (text_w(ui, &sort_text, &sort_f) + 60.0).clamp(118.0, 190.0);
        let gap8 = 8.0;
        let fixed_controls = filt_w + gap8 + sort_w + gap8;
        let remaining = avail - (px - x) - 12.0;
        let wrapped = remaining < fixed_controls + 160.0;
        let separate_search = avail < fixed_controls + 145.0;
        let search_w = if separate_search {
            avail
        } else if wrapped {
            avail - fixed_controls
        } else {
            (remaining - fixed_controls).min(260.0)
        };
        let toolbar_y = toolbar_y + if wrapped { 42.0 } else { 0.0 };
        let sort_w = if separate_search { (avail - filt_w - gap8).max(1.) } else { sort_w };
        let mut rx = if wrapped {
            x
        } else {
            x + avail - fixed_controls - search_w
        };
        // Filters button
        let filt_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(filt_w, ctrl_h));
        let fres = ui.interact(
            filt_rect,
            ui.id()
                .with(("history_control", filt_rect.min.x.to_bits(), filt_rect.min.y.to_bits())),
            Sense::click(),
        );
        let fp = ui.painter();
        let filt_active = state.history_ui.filters_open
            || state.history_ui.status_filter != StatusFilter::Any
            || state.history_ui.min_duration_secs > 0
            || state.history_selected_day.is_some();
        let filter_color = if filt_active || fres.hovered() { ACCENT_PRIMARY } else { TEXT };
        // funnel icon (18px)
        let fc = pos2(filt_rect.min.x + 17.0, filt_rect.center().y);
        crate::icons::paint_asset(&fp, Rect::from_center_size(fc, vec2(19., 19.)), "sliders", filter_color);
        fp.text(
            pos2(filt_rect.min.x + 32.0, filt_rect.center().y),
            Align2::LEFT_CENTER,
            filter_label,
            f(13.0, false),
            filter_color,
        );
        if fres.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if fres.clicked() {
            state.history_ui.filters_open = !state.history_ui.filters_open;
        }
        rx += filt_w + gap8;

        // Sort dropdown (context menu)
        let sort_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(sort_w, ctrl_h));
        let sores = ui.interact(
            sort_rect,
            ui.id()
                .with(("history_control", sort_rect.min.x.to_bits(), sort_rect.min.y.to_bits())),
            Sense::click(),
        );
        let sop = ui.painter();
        sop.rect_filled(sort_rect, r(8.0), if sores.hovered() { HOVER } else { CONTROL });
        sop.rect_stroke(sort_rect, r(8.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
        // sort icon: up/down arrows (reference "⇕")
        let sic = pos2(sort_rect.min.x + 16.0, sort_rect.center().y);
        crate::icons::paint_asset(&sop, Rect::from_center_size(sic, vec2(19., 19.)), "caret-up-down", TEXT);
        sop.text(
            pos2(sort_rect.min.x + 28.0, sort_rect.center().y),
            Align2::LEFT_CENTER,
            crate::ui_helpers::truncate_text_exact(&sop, &sort_text, sort_f.clone(), (sort_w - 53.).max(1.)),
            sort_f.clone(),
            TEXT,
        );
        // trailing chevron
        let chc = pos2(sort_rect.max.x - 14.0, sort_rect.center().y);
        crate::icons::paint_asset(&sop, Rect::from_center_size(chc, vec2(18.,18.)), "caret-down", MUTED);
        if sores.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let mut chosen_sort: Option<SortKind> = None;
        history_menu(&sores).show(|menu| {
            menu.set_min_width(190.0);
            for opt in [
                SortKind::Newest,
                SortKind::Oldest,
                SortKind::Title,
                SortKind::Duration,
                SortKind::Progress,
            ] {
                if menu_item(menu, "caret-up-down", opt.label(), opt == state.history_ui.sort) {
                    chosen_sort = Some(opt);
                    menu.close();
                }
            }
        });
        if let Some(s) = chosen_sort {
            state.history_ui.sort = s;
        }
        rx += sort_w + gap8;

        let toolbar_y = if separate_search {
            rx = x;
            toolbar_y + 44.0
        } else {
            toolbar_y
        };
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
        let mut edit_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(edit_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        edit_ui.add(
            egui::TextEdit::singleline(&mut state.history_search)
                .hint_text(egui::RichText::new("Search history…").font(f(13.0, false)).color(MUTED))
                .font(f(13.0, false))
                .text_color(TEXT)
                .frame(egui::Frame::NONE),
        );
        let search_q = state.history_search.trim().to_lowercase();
        ui.allocate_space(vec2(avail, toolbar_y - ui.cursor().min.y + ctrl_h + 10.0));

        crate::ui_helpers::slim_vscroll(ui, "history_entries_scroll", |ui| {
                ui.set_width(main_w);
                let avail = main_w;
                // Filters panel (expanded)
                if state.history_ui.filters_open {
                    let status_opts: [(&str, StatusFilter); 3] = [
                        ("Any status", StatusFilter::Any),
                        ("Completed", StatusFilter::Completed),
                        ("In progress", StatusFilter::InProgress),
                    ];
                    let dur_opts: [(&str, u32); 5] =
                        [("Any", 0), ("5m+", 300), ("15m+", 900), ("30m+", 1800), ("1h+", 3600)];
                    egui::Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(10)
                        .inner_margin(14)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Filters").strong().color(TEXT));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Done").clicked() {
                                        state.history_ui.filters_open = false;
                                    }
                                    if ui.add_enabled(active_count > 0, egui::Button::new("Reset")).clicked() {
                                        state.history_ui.status_filter = StatusFilter::Any;
                                        state.history_ui.min_duration_secs = 0;
                                        state.history_selected_day = None;
                                    }
                                });
                            });
                            ui.add_space(10.0);
                            if ui.available_width() >= 660.0 {
                                ui.columns(2, |cols| {
                                    filter_choices(
                                        &mut cols[0],
                                        "Playback status",
                                        &status_opts,
                                        &mut state.history_ui.status_filter,
                                    );
                                    filter_choices(
                                        &mut cols[1],
                                        "Minimum watch time",
                                        &dur_opts,
                                        &mut state.history_ui.min_duration_secs,
                                    );
                                });
                            } else {
                                filter_choices(
                                    ui,
                                    "Playback status",
                                    &status_opts,
                                    &mut state.history_ui.status_filter,
                                );
                                ui.add_space(10.0);
                                filter_choices(
                                    ui,
                                    "Minimum watch time",
                                    &dur_opts,
                                    &mut state.history_ui.min_duration_secs,
                                );
                            }
                            if let Some(day) = state.history_selected_day {
                                ui.add_space(8.0);
                                if ui.button(format!("{}   ×", day.format("%d %b %Y"))).clicked() {
                                    state.history_selected_day = None;
                                }
                            }
                        });
                    ui.add_space(10.0);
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
                                crate::view_models::HistoryFilterPill::StoppedEarly => {
                                    !item.marked_done && item.progress < 0.90
                                }
                                crate::view_models::HistoryFilterPill::Finished => {
                                    item.marked_done || item.progress >= 0.90
                                }
                                _ => true,
                            };
                            let kind_ok = kind_matches(media_filter, item);
                            let q_ok = search_q.is_empty()
                                || item.title.to_lowercase().contains(&search_q)
                                || item.parent_folder_str.to_lowercase().contains(&search_q)
                                || item
                                    .episode
                                    .as_deref()
                                    .map(|e| e.to_lowercase().contains(&search_q))
                                    .unwrap_or(false);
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
                        SortKind::Progress => matched
                            .sort_by(|a, b| b.progress.partial_cmp(&a.progress).unwrap_or(std::cmp::Ordering::Equal)),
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
                    let eh = 180.0;
                    let ey = ui.cursor().min.y.max(ui.clip_rect().center().y - eh / 2.);
                    let er = Rect::from_min_size(pos2(x, ey), vec2(avail, eh));
                    let ep = ui.painter();
                    ep.rect_filled(er, r(12.0), CARD);
                    ep.rect_stroke(er, r(12.0), Stroke::new(1.0, BORDER), StrokeKind::Inside);
                    let has_data = snapshot.day_groups.iter().any(|g| !g.items.is_empty());
                    let (ttl, sub) = if !has_data {
                        ("No watch history yet", "Played titles will appear here.")
                    } else {
                        ("No matches", "Try another search or filter.")
                    };
                    ep.text(
                        er.center() + vec2(0.0, -14.0),
                        Align2::CENTER_CENTER,
                        ttl,
                        f(16.0, true),
                        TEXT,
                    );
                    ep.text(
                        er.center() + vec2(0.0, 12.0),
                        Align2::CENTER_CENTER,
                        sub,
                        f(13.0, false),
                        MUTED,
                    );
                    if has_data {
                        let bl = "Clear filters";
                        let bw = text_w(ui, bl, &f(12.5, true)) + 28.0;
                        let br =
                            Rect::from_min_size(pos2(er.center().x - bw * 0.5, er.center().y + 30.0), vec2(bw, 32.0));
                        let bres = ui.interact(
                            br,
                            ui.id()
                                .with(("history_control", br.min.x.to_bits(), br.min.y.to_bits())),
                            Sense::click(),
                        );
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
                        Header {
                            group: &'a DayGroup,
                            count: usize,
                            total_secs: u32,
                        },
                        Row {
                            item: &'a crate::history::data::HistoryItem,
                            key: String,
                            height: f32,
                        },
                        Panel {
                            item: &'a crate::history::data::HistoryItem,
                            key: String,
                        },
                    }
                    let hdr_h = 34.0f32;
                    let row_h = measure_row_height_for_width(avail, 1.0);

                    let painter = ui.painter().clone();
                    let panel_h = |item: &crate::history::data::HistoryItem| detail_height(&painter, avail, item);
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
                        flat.push(Flat::Header {
                            group: g,
                            count: uniq.len(),
                            total_secs: tot,
                        });
                        total_h += hdr_h;
                        if !state.history_ui.collapsed_days.contains(&g.date) {
                            for it in matched.iter() {
                                let key = format!("{}|{}", it.fingerprint, it.day);
                                let is_exp = state.history_ui.expanded.contains(&key);
                                let rh = row_h;
                                flat.push(Flat::Row {
                                    item: it,
                                    key: key.clone(),
                                    height: rh,
                                });
                                // Expanded header touches its panel (unified container).
                                total_h += rh + if is_exp { PANEL_GAP } else { ROW_GAP };
                                if is_exp {
                                    flat.push(Flat::Panel { item: it, key });
                                    total_h += panel_h(it) + ROW_GAP;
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
                            Flat::Row { height, key, .. } => {
                                *height
                                    + if state.history_ui.expanded.contains(key) {
                                        PANEL_GAP
                                    } else {
                                        ROW_GAP
                                    }
                            }
                            Flat::Panel { item, .. } => panel_h(item) + ROW_GAP,
                        };
                        let rrect = Rect::from_min_size(pos2(list_rect.min.x, yy), vec2(avail, h));
                        let visible = yy + h >= vis_top - 40.0 && yy <= vis_bottom + 40.0;
                        if visible {
                            let mut item_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(rrect).id_salt(("hist_flat", idx)));
                            match entry {
                                Flat::Header {
                                    group,
                                    count,
                                    total_secs,
                                } => {
                                    if first_visible_header_top.is_none() {
                                        first_visible_header_top = Some(yy);
                                    }
                                    render_day_header(
                                        &mut item_ui,
                                        rrect,
                                        group,
                                        *count,
                                        *total_secs,
                                        state.history_ui.collapsed_days.contains(&group.date),
                                        1.0,
                                    );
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
                                        state,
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
                                    let inner_rect = Rect::from_min_size(rrect.min, vec2(avail, panel_h(item)));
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
                                        state.history_ui.trakt.pending.contains(&item.fingerprint),
                                        1.0,
                                    );
                                    let was_expand = matches!(out, RowOutcome::ToggleExpand);
                                    handle_row_outcome(out, item, state, &mut action, trakt_connected);
                                    let _ = was_expand;
                                }
                            }
                        } else if let Flat::Header {
                            group,
                            count,
                            total_secs,
                        } = entry
                        {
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
                            render_day_header(
                                ui,
                                srect,
                                sgroup,
                                scount,
                                stot,
                                state.history_ui.collapsed_days.contains(&sgroup.date),
                                1.0,
                            );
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
            pos2(available.min.x + rail_x, available.min.y + 20.0),
            vec2(rail_w + pad_x, available.height() - 20.0),
        );
        let mut rail_ui = outer_ui.new_child(egui::UiBuilder::new().max_rect(rail_rect).id_salt("hist_rail_child"));
        rail_ui.shrink_clip_rect(rail_rect);
        crate::ui_helpers::apply_slim_dark_scrollbar_style(rail_ui.style_mut());
        let total_rail_h = activity_height(days)
            + chart_height()
            + 10.0
            + most_height(most_watched.len())
            + 10.0
            + tools_height(trakt_connected)
            + 10.0;
        crate::ui_helpers::slim_vscroll(&mut rail_ui, "hist_rail_scroll", |ui| {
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
    }

    // ---- Export popover ----
    if state.history_ui.export_menu_open {
        if let Some(act) = render_export_popover(outer_ui, state, available, 1.0) {
            action = act;
        }
    }
    // ---- Clear confirm popover ----
    if state.history_ui.clear_confirm_open {
        let anchor = Rect::from_min_size(
            pos2(available.min.x + pad_x + main_w - 240.0, available.min.y + 56.0),
            vec2(240.0, 34.0),
        );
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
                *action = state.history_ui.request_watch(payload, item.trakt_watched);
            }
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
    p.line_segment(
        [
            pos2(irect.min.x, irect.min.y + 4.0),
            pos2(irect.max.x, irect.min.y + 4.0),
        ],
        ist,
    );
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
    if rect.right() - x > text_w(ui, &right, &f(12.0, false)) + 22.0 {
        p.text(
            pos2(rect.max.x - 22.0, cy),
            Align2::RIGHT_CENTER,
            &right,
            f(12.0, false),
            MUTED,
        );
    }
    // chevron
    let cc = pos2(rect.max.x - 10., cy);
    crate::icons::paint_asset(p, Rect::from_center_size(cc, vec2(20.,20.)),
        if collapsed { "caret-down" } else { "caret-up" }, MUTED);
    let _ = x;
    let _ = HOVER;
}

fn render_export_popover(ui: &mut Ui, state: &mut ShellState, bounds: Rect, scale: f32) -> Option<ShellAction> {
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
            p.text(
                pos2(rect.min.x + 14.0, rect.min.y + 18.0),
                Align2::LEFT_CENTER,
                "Export as…",
                f(13.0, true),
                TEXT,
            );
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
                p.text(
                    pos2(br.min.x + 10.0, br.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    f(12.5, false),
                    TEXT,
                );
                if resp.clicked() {
                    out = Some(ShellAction::ExportHistory(kind));
                    state.history_ui.export_menu_open = false;
                }
                yy += 36.0;
            }
        });
    if ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(pop_rect) {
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
        anchor
            .min
            .x
            .clamp(bounds.min.x + 8.0, (bounds.max.x - w - 8.0).max(bounds.min.x + 8.0)),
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
            dp.text(
                confirm.center(),
                Align2::CENTER_CENTER,
                "Clear all",
                f(12.5, true),
                Color32::WHITE,
            );
            if dres.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if dres.clicked() {
                state.history_ui.clear_confirm_open = false;
                state.history_ui.removed_session_ids.clear();
                out = Some(ShellAction::ClearHistory { reset_positions: false });
            }
        });
    if ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(pop_rect) && !ui.rect_contains_pointer(anchor)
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
    fn compact_history_keeps_filters_inside_content_without_analytics() {
        for width in [320.0, 420.0, 580.0, 760.0, 1010.0, 1240.0] {
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.history_ui.filters_open = true;
            let mut textures = LruTextureCache::new();
            let bounds = Rect::from_min_size(pos2(240.0, 0.0), vec2(width, 900.0));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_max(egui::Pos2::ZERO, bounds.max)),
                    ..Default::default()
                },
                |ui| {
                    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                    render_history_page(&mut content, &mut textures, &mut state, &[], &[]);
                },
            );
            output.textures_delta.clear();
            let mut labels = Vec::new();
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    let label = text.galley.job.text.as_str();
                    assert!(!matches!(label, "Activity" | "Analytics" | "Items watched"));
                    assert!(
                        text.pos.x >= bounds.left() && text.pos.x + text.galley.size().x <= bounds.right() + 1.0,
                        "{label} outside {width}"
                    );
                    labels.push(label.to_owned());
                }
            }
            for required in ["Watch History", "In progress", "1h+", "Done"] {
                assert!(labels.iter().any(|l| l == required), "{required} missing at {width}");
            }
        }
    }

    #[test]
    fn compact_scrollbar_uses_the_window_edge_outside_the_cards() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let mut textures = LruTextureCache::new();
        let now = chrono::Utc::now();
        let sessions: Vec<_> = (0..12).map(|n| WatchSession {
            id: format!("session{n}"), fingerprint: format!("movie{n}"), collection_id: None,
            item_title: format!("Movie {n}"), start_time: now - chrono::Duration::minutes(5),
            end_time: now, start_pos_secs: 0., end_pos_secs: 300., completed: false, stopped_early: true,
        }).collect();
        for width in [320., 600., 900.] {
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 560.));
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                render_history_page(ui, &mut textures, &mut state, &sessions, &[]);
            });
            output.textures_delta.clear();
            let mut thumb = false;
            for shape in &output.shapes {
                if let egui::Shape::Rect(r) = &shape.shape {
                    if r.rect.width() <= 6. && r.rect.height() >= 24. && (r.rect.right() - width + 2.).abs() < 0.6 {
                        thumb = true;
                    }
                    if r.rect.width() > width * 0.8 && r.rect.height() > 90. && r.rect.height() < 170. {
                        assert!(r.rect.right() <= width - 12.);
                    }
                }
            }
            assert!(thumb, "no edge scrollbar at width {width}");
        }
    }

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
                input.events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: frame == 2,
                        modifiers: egui::Modifiers::default(),
                    },
                ];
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
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1680.0, 960.0))),
                    ..Default::default()
                },
                |ui| {
                    let bounds = Rect::from_min_max(pos2(280.0, 40.0), pos2(1680.0, 960.0));
                    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                    render_history_page(&mut content, &mut textures, &mut state, &[], &[]);
                },
            );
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

pub(crate) fn paint_background(outer_ui: &Ui, available: Rect) {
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
        for (y, c) in [
            (available.min.y, top),
            (y1, Color32::from_rgba_unmultiplied(0x2A, 0x0E, 0x14, 40)),
            (y2, zero),
        ] {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pos2(available.min.x, y),
                uv: egui::epaint::WHITE_UV,
                color: c,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pos2(available.max.x, y),
                uv: egui::epaint::WHITE_UV,
                color: c,
            });
            if base >= 2 {
                mesh.indices
                    .extend_from_slice(&[base - 2, base - 1, base + 1, base - 2, base + 1, base]);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

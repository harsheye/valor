use crate::history::data::{format_duration_short, most_watched_in_range, DayGroup};
use crate::history::heatmap::{
    activity_days, activity_height, chart_height, most_height, render_analytics_panel, tools_height, RailOutcome,
};
use crate::history::row::{
    measure_row_height_for_width, render_history_row,
    RowOutcome, ACCENT, ACCENT_PRIMARY, ACCENT_SURFACE, BG, BORDER, CARD, CONTROL, HOVER, MUTED, ROW_GAP,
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

pub use super::{compute_layout, HistoryLayout};
use super::open_folder_in_os;

fn r(v: f32) -> CornerRadius {
    CornerRadius::same(v.round() as u8)
}

pub(super) fn f(size: f32, _semi: bool) -> egui::FontId {
    egui::FontId::proportional(size)
}

fn text_w(ui: &Ui, t: &str, font: &egui::FontId) -> f32 {
    ui.ctx()
        .fonts_mut(|fu| fu.layout_no_wrap(t.to_string(), font.clone(), TEXT).size().x)
}

pub(super) fn history_menu<'a>(button: &'a egui::Response) -> egui::Popup<'a> {
    egui::Popup::menu(button).gap(7.).frame(crate::more::frame())
}

pub(super) fn menu_item(ui: &mut Ui, icon: &'static str, label: &str, selected: bool) -> bool {
    let color = if icon == "trash" { Color32::from_rgb(255, 131, 145) } else { TEXT };
    crate::ui_kit::menu_action(ui, if selected { "check" } else { icon }, label, color,
        crate::more::HOVER, selected.then_some(Color32::from_gray(46)))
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
        } else if state.history_ui.analytics_open {
            state.history_ui.analytics_open = false;
        } else if !state.history_search.is_empty() {
            state.history_search.clear();
        }
    }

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
        session.completed.hash(&mut revision);
    }
    let revision = revision.finish();
    if state.history_ui.cached_snapshot.is_none()
        || state.history_ui.cached_key != cache_key
        || state.history_ui.cached_revision != revision
    {
        let snap = super::data::snapshot_with_durations(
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
        state.history_ui.cached_revision = revision;
    }
    let snapshot = state.history_ui.cached_snapshot.clone().unwrap();

    let days = activity_days(state.history_ui.range, &snapshot.day_stats, Local::now().date_naive());
    let most_watched = most_watched_in_range(&snapshot.day_groups, days);

    // Counts across ALL items (unique media) for tabs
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

    let total_w = available.width();
    let pad_x = if total_w < 760.0 { 12.0 } else { 32.0 };
    // Width already excludes the navigation sidebar.
    let show_rail = total_w >= 1080.0 && available.height() >= 580.0;
    let rail_w = if show_rail {
        336.
    } else {
        0.0
    };
    let rail_gap = if show_rail { 48.0 } else { 0.0 };
    let main_w = (total_w - pad_x * 2.0 - rail_w - rail_gap).max(1.0);
    // Give the scrollbar its own gutter. Keep the header and cards aligned.
    let gutter = if show_rail { rail_gap * 0.5 } else { pad_x };
    let header = Rect::from_min_size(available.min + vec2(pad_x, 0.), vec2(main_w, available.height()));
    let x = header.left();
    let top_y = header.top() + 18.;
    let compact = header.width() < 510.;
    {
        let ui = &mut *outer_ui;
        let p = ui.painter().clone();
        let avail = header.width();
        p.text(
            pos2(x, top_y + 20.0),
            Align2::LEFT_CENTER,
            if state.history_ui.analytics_open && !show_rail { "Activity" } else { "Watch history" },
            f(if compact { 21.0 } else { 28.0 }, true),
            TEXT,
        );
        let sync_label = if state.history_ui.trakt.syncing {
            "Syncing…"
        } else {
            "Sync"
        };
        let sf = f(13.0, false);
        let sw = if compact { 34.0 } else { 100.0 };
        let sh = 36.0f32;
        let menu_w = 40.0f32;
        let menu_gap = 10.0f32;
        let sync_rect = Rect::from_min_size(pos2(x + avail - sw - menu_w - menu_gap, top_y + 2.0), vec2(sw, sh));
        let sresp = ui.interact(
            sync_rect,
            ui.scope_id()
                .with(("history_control", sync_rect.min.x.to_bits(), sync_rect.min.y.to_bits())),
            Sense::click(),
        );
        sresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Sync watch history with Trakt"));
        let sp = ui.painter();
        sp.rect_filled(sync_rect, crate::more::CONTROL_RADIUS, if sresp.hovered() { HOVER } else { CONTROL });
        sp.rect_stroke(sync_rect, crate::more::CONTROL_RADIUS, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        // refresh icon (16px, 8px icon-to-text gap)
        let ic = pos2(sync_rect.min.x + if compact { 17. } else { 20. }, sync_rect.center().y);
        crate::icons::paint_asset(sp, Rect::from_center_size(ic, vec2(19., 19.)), "arrows-clockwise", TEXT);
        if !compact {
            sp.text(
                pos2(sync_rect.min.x + 36.0, sync_rect.center().y),
                Align2::LEFT_CENTER,
                sync_label,
                sf.clone(),
                TEXT,
            );
        }
        if sresp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if sresp.clicked() {
            action = sync_history(state);
        }
        sresp.on_hover_text("Sync watch history with Trakt");

        let menu_rect = Rect::from_min_size(pos2(x + avail - menu_w, top_y + 2.0), vec2(menu_w, sh));
        let mresp = ui.interact(
            menu_rect,
            ui.scope_id()
                .with(("history_control", menu_rect.min.x.to_bits(), menu_rect.min.y.to_bits())),
            Sense::click(),
        );
        mresp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More history actions"));
        let mp = ui.painter();
        mp.rect_filled(menu_rect, crate::more::CONTROL_RADIUS, if mresp.hovered() { HOVER } else { CONTROL });
        mp.rect_stroke(menu_rect, crate::more::CONTROL_RADIUS, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        crate::icons::paint_asset(mp, Rect::from_center_size(menu_rect.center(), vec2(20., 20.)), "dots-three-vertical", TEXT);
        if mresp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let _ = mresp.clone().on_hover_text("More actions");
        let mut menu_action = ShellAction::None;
        history_menu(&mresp).show(|menu| {
            crate::more::begin(menu,224.,114.);
            if menu_item(menu, "folder-open", "Export history…", false) {
                state.history_ui.export_menu_open = true;
                menu.close();
            }
            if menu_item(menu, "trash", "Clear history…", false) {
                state.history_ui.clear_confirm_open = true;
                menu.close();
            }
            if trakt_connected && menu_item(menu, "arrows-clockwise", "Sync with Trakt", false) {
                menu_action = sync_history(state);
                menu.close();
            }
        });
        if !matches!(menu_action, ShellAction::None) {
            action = menu_action;
        }

        if !show_rail {
            let open = state.history_ui.analytics_open;
            let w = if compact { 34. } else { 102. };
            let rect = Rect::from_min_size(sync_rect.min - vec2(w + 8., 0.), vec2(w, sh));
            let label = if open { "Show history list" } else { "Activity and history tools" };
            let resp = ui.interact(rect, ui.scope_id().with("history_activity"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, label));
            p.rect_filled(rect, crate::more::CONTROL_RADIUS, if open { ACCENT_SURFACE } else if resp.hovered() { HOVER } else { CONTROL });
            p.rect_stroke(rect, 8, Stroke::new(1., if open { ACCENT } else { BORDER }), StrokeKind::Inside);
            let c = rect.left_center() + vec2(17., 0.);
            for (i, h) in [8., 16., 12.].into_iter().enumerate() {
                p.rect_filled(Rect::from_min_size(c + vec2(i as f32 * 6. - 8., 8. - h), vec2(4., h)), 1, TEXT);
            }
            if !compact {
                p.text(c + vec2(16., 0.), Align2::LEFT_CENTER, if open { "History" } else { "Activity" }, sf, TEXT);
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label).clicked() {
                state.history_ui.analytics_open = !open;
            }
        }
    }
    let panel_top = top_y + 53.;
    let inline = !show_rail && state.history_ui.analytics_open;
    let main_rect = Rect::from_min_max(pos2(x, panel_top), pos2(x + main_w + gutter, available.bottom()));
    let mut scroll_ui = outer_ui.new_child(egui::UiBuilder::new().max_rect(main_rect).id_salt("hist_main_child"));
    scroll_ui.shrink_clip_rect(main_rect);
    crate::ui_helpers::apply_slim_dark_scrollbar_style(scroll_ui.style_mut());

    let draw_activity = |ui: &mut Ui, rail_w: f32, state: &mut ShellState, textures: &mut LruTextureCache, action: &mut ShellAction| {
        let total_rail_h = activity_height(days)
            + chart_height()
            + 10.0
            + most_height(most_watched.len())
            + 10.0
            + tools_height(trakt_connected)
            + 10.0;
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
                        state.history_ui.analytics_open = false;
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
                        *action = sync_history(state);
                    }
                    RailOutcome::OpenMostWatched(fp) => {
                        state.selected_media_info = Some(fp);
                    }
                    RailOutcome::None => {}
                }
    };

    if !inline {
        let ui = &mut scroll_ui;
        let p = ui.painter().clone();
        let avail = main_w;
        if avail >= 600. && available.height() >= 530. {
            let stats = &snapshot.stats;
            let summary = [
                ("Items watched", stats.unique_items.to_string()),
                ("Watch time", format_duration_short(stats.total_watch_secs)),
                ("Active days this year", stats.active_days_year.to_string()),
                ("Day streak", stats.streak_days.to_string()),
            ];
            let strip = Rect::from_min_size(ui.cursor().min, vec2(avail, 76.0));
            for (i, (label, value)) in summary.iter().enumerate() {
                let left = x + (avail + 8.) * i as f32 / 4.;
                let color = TEXT;
                p.text(
                    pos2(left, strip.top() + 22.0),
                    Align2::LEFT_CENTER,
                    label,
                    f(12.0, false),
                    Color32::from_gray(195),
                );
                p.text(
                    pos2(left, strip.top() + 49.0),
                    Align2::LEFT_CENTER,
                    value,
                    f(26.0, true),
                    color,
                );
            }
            ui.allocate_space(vec2(avail, 90.0));
        }

        // ---- Toolbar ----
        let toolbar_y = ui.cursor().min.y;
        let tabs: [(MediaFilter, String); 4] = [
            (MediaFilter::All, format!("All ({})", count_all.len())),
            (MediaFilter::Shows, format!("Shows ({})", count_shows.len())),
            (MediaFilter::Movies, format!("Movies ({})", count_movies.len())),
            (MediaFilter::Videos, format!("Videos ({})", count_videos.len())),
        ];
        let tab_font = f(if avail < 300.0 { 11.5 } else { 13.0 }, true);
        let mut px = x;
        let tab_height = 36.0;
        let ctrl_h = 36.0;
        let tab_width = tabs.iter().map(|(_, label)| text_w(ui, label, &tab_font) + 20.).sum::<f32>();
        let counts = tab_width <= avail;
        let stretch = avail < tab_width + 460.;
        let extra = if stretch && counts { (avail - tab_width) / 4. } else { 0. };
        for (kind, full) in &tabs {
            let label = if counts {
                full.as_str()
            } else {
                full.split_whitespace().next().unwrap_or_default()
            };
            let w = if counts {
                text_w(ui, label, &tab_font) + 20.0 + extra
            } else {
                avail / 4.0
            };
            let active = state.history_ui.media_filter == *kind;
            let pr = Rect::from_min_size(pos2(px, toolbar_y + (ctrl_h - tab_height) * 0.5), vec2(w, tab_height));
            let resp = ui.interact(
                pr,
                ui.scope_id()
                    .with(("history_control", pr.min.x.to_bits(), pr.min.y.to_bits())),
                Sense::click(),
            );
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, label));
            let p3 = ui.painter();
            if active || resp.hovered() {
                p3.rect_filled(pr.shrink2(vec2(2., 0.)), crate::more::CONTROL_RADIUS, if active { TEXT } else { HOVER });
            }
            p3.text(
                pr.center(),
                Align2::CENTER_CENTER,
                label,
                tab_font.clone(),
                if active { BG } else if resp.hovered() { TEXT } else { MUTED },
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
        let sort_w = (text_w(ui, &sort_text, &sort_f) + 44.0).clamp(104.0, 170.0);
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
        let sort_w = if separate_search { sort_w.min((avail - filt_w - gap8).max(1.)) } else { sort_w };
        let mut rx = if wrapped {
            x
        } else {
            x + avail - fixed_controls - search_w
        };
        // Filters button
        let filt_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(filt_w, ctrl_h));
        let fres = ui.interact(
            filt_rect,
            ui.scope_id()
                .with(("history_control", filt_rect.min.x.to_bits(), filt_rect.min.y.to_bits())),
            Sense::click(),
        );
        fres.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &filter_label));
        let fp = ui.painter();
        let filt_active = state.history_ui.filters_open
            || state.history_ui.status_filter != StatusFilter::Any
            || state.history_ui.min_duration_secs > 0
            || state.history_selected_day.is_some();
        fp.rect(filt_rect, crate::more::CONTROL_RADIUS, if fres.hovered() { HOVER } else { CONTROL },
            Stroke::new(1., BORDER), StrokeKind::Inside);
        let filter_color = if filt_active || fres.hovered() { ACCENT_PRIMARY } else { TEXT };
        // funnel icon (18px)
        let fc = pos2(filt_rect.min.x + 17.0, filt_rect.center().y);
        crate::icons::paint_asset(fp, Rect::from_center_size(fc, vec2(19., 19.)), "sliders", filter_color);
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
        let mut open = state.history_ui.filters_open;
        egui::Popup::from_response(&fres)
            .open_bool(&mut open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(crate::dialog_style::panel().corner_radius(10).inner_margin(8))
            .gap(5.)
            .show(|ui| {
                ui.set_width(avail.min(274.).min(ui.ctx().content_rect().width()-36.));
                ui.spacing_mut().item_spacing.y = 2.;
                ui.horizontal(|ui| {
                    ui.strong("Filters");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Close filters").clicked() { ui.close(); }
                        if ui.add_enabled(active_count > 0, egui::Button::new("Reset").frame(false)).clicked() {
                            state.history_ui.status_filter = StatusFilter::Any;
                            state.history_ui.min_duration_secs = 0;
                            state.history_selected_day = None;
                        }
                    });
                });
                egui::ScrollArea::vertical().id_salt("filter_choices")
                    .max_height((ui.ctx().content_rect().height()-105.).max(90.)).show(ui, |ui| {
                    if let Some(day) = state.history_selected_day {
                        if ui.button(format!("{}   ×",day.format("%d %b %Y"))).clicked() {
                            state.history_selected_day = None;
                        }
                    }
                    ui.separator();
                    ui.colored_label(MUTED,"Playback status");
                    for (label, status) in [("Any status",StatusFilter::Any), ("Completed",StatusFilter::Completed), ("In progress", StatusFilter::InProgress)] {
                        if crate::dialog_style::choice(ui,label,None,state.history_ui.status_filter==status) {
                            state.history_ui.status_filter=status;
                        }
                    }
                    ui.separator();
                    ui.colored_label(MUTED,"Minimum watch time");
                    for (label, seconds) in [("Any",0),("5 minutes",300),("15 minutes",900),("30 minutes",1800),("1 hour",3600)] {
                        if crate::dialog_style::choice(ui,label,None,state.history_ui.min_duration_secs==seconds) {
                            state.history_ui.min_duration_secs=seconds;
                        }
                    }
                });
            });
        state.history_ui.filters_open=open;
        rx += filt_w + gap8;

        // Sort dropdown (context menu)
        let sort_rect = Rect::from_min_size(pos2(rx, toolbar_y), vec2(sort_w, ctrl_h));
        let sores = ui.interact(
            sort_rect,
            ui.scope_id()
                .with(("history_control", sort_rect.min.x.to_bits(), sort_rect.min.y.to_bits())),
            Sense::click(),
        );
        let sorts = [SortKind::Newest, SortKind::Oldest, SortKind::Title, SortKind::Duration, SortKind::Progress]
            .map(|opt| (opt.label(), opt));
        let chosen_sort = crate::more::select(ui, &sores, state.history_ui.sort, &sorts);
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
        sp_search.rect_filled(search_rect, crate::more::CONTROL_RADIUS, CONTROL);
        sp_search.rect_stroke(search_rect, crate::more::CONTROL_RADIUS, Stroke::new(1.0, BORDER), StrokeKind::Inside);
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
                        SortKind::Newest => matched.sort_by_key(|item| std::cmp::Reverse(item.last_watched)),
                        SortKind::Oldest => matched.sort_by_key(|a| a.last_watched),
                        SortKind::Title => matched.sort_by_key(|a| a.title.to_lowercase()),
                        SortKind::Duration => matched.sort_by_key(|item| std::cmp::Reverse(item.watched_secs)),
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
                            ui.scope_id()
                                .with(("history_control", br.min.x.to_bits(), br.min.y.to_bits())),
                            Sense::click(),
                        );
                        let bp = ui.painter();
                        bp.rect_filled(br, crate::more::CONTROL_RADIUS, ACCENT);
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
                        Row(&'a crate::history::data::HistoryItem),
                    }
                    let hdr_h = 34.0f32;
                    let row_h = measure_row_height_for_width(avail, 1.0);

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
                        for it in matched.iter() {
                            flat.push(Flat::Row(it));
                            total_h += row_h + ROW_GAP;
                        }
                    }
                    total_h += tail;

                    let (_, list_rect) = ui.allocate_space(vec2(avail, total_h));
                    let clip = ui.clip_rect();
                    let vis_top = clip.min.y;
                    let vis_bottom = clip.max.y;
                    let mut yy = list_rect.min.y;

                    for (idx, entry) in flat.iter().enumerate() {
                        let h = match entry {
                            Flat::Header { .. } => hdr_h,
                            Flat::Row(_) => row_h + ROW_GAP,
                        };
                        let rrect = Rect::from_min_size(pos2(list_rect.min.x, yy), vec2(avail, h));
                        let visible = yy + h >= vis_top && yy <= vis_bottom;
                        if visible {
                            let mut item_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(rrect).id_salt(("hist_flat", idx)));
                            match entry {
                                Flat::Header {
                                    group,
                                    count,
                                    total_secs,
                                } => {
                                    render_day_header(
                                        &mut item_ui,
                                        rrect,
                                        group,
                                        *count,
                                        *total_secs,
                                    );
                                }
                                Flat::Row(item) => {
                                    let inner_rect = Rect::from_min_size(rrect.min, vec2(avail, row_h));
                                    let out = render_history_row(state, &mut item_ui, textures, inner_rect, item, trakt_connected, 1.);
                                    handle_row_outcome(out, item, state, &mut action, trakt_connected);
                                }
                            }
                        }
                        yy += h;
                    }
                }
                if !show_rail {
                    draw_activity(ui, main_w, state, textures, &mut action);
                }
            });
    }

    if show_rail || inline {
        let rail_w = if inline { main_w } else { rail_w };
        let origin = if inline { pos2(x, panel_top) } else { pos2(header.right() + rail_gap, available.top() + 20.) };
        let rail_rect = Rect::from_min_max(origin, available.max);
        let mut rail_ui = outer_ui.new_child(egui::UiBuilder::new().max_rect(rail_rect).id_salt("hist_rail_child"));
        rail_ui.shrink_clip_rect(rail_rect);
        crate::ui_helpers::apply_slim_dark_scrollbar_style(rail_ui.style_mut());
        crate::ui_helpers::slim_vscroll(&mut rail_ui, "hist_rail_scroll", |ui| {
            draw_activity(ui, rail_w, state, textures, &mut action);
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

fn connect_trakt_hint(state: &mut ShellState) {
    state.history_ui.toast = Some(ToastState {
        message: "Connect Trakt in Settings to sync history".to_owned(),
        action_label: None,
        undo_session_id: None,
        expires_at: std::time::Instant::now() + std::time::Duration::from_secs(4),
    });
}

fn sync_history(state: &mut ShellState) -> ShellAction {
    if state.settings.trakt_access_token.is_empty() {
        connect_trakt_hint(state);
    } else if !state.history_ui.trakt.syncing {
        state.history_ui.trakt.syncing = true;
        return ShellAction::SyncTraktHistory;
    }
    ShellAction::None
}

fn handle_row_outcome(
    out: RowOutcome,
    item: &crate::history::data::HistoryItem,
    state: &mut ShellState,
    action: &mut ShellAction,
    trakt_connected: bool,
) {
    match out {
        RowOutcome::None => {}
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
        RowOutcome::OpenSource(url) => *action = ShellAction::OpenHistorySource(url),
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
            } else {
                connect_trakt_hint(state);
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
) {
    let today = Local::now().date_naive();
    let yesterday = today - chrono::Duration::days(1);
    let (prefix, pcol) = if group.date == today {
        ("Today, ", TEXT)
    } else if group.date == yesterday {
        ("Yesterday, ", TEXT)
    } else {
        ("", TEXT)
    };
    let p = ui.painter();
    let cy = rect.center().y;
    let mut x = rect.min.x + 2.0;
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
    if rect.right() - x > text_w(ui, &right, &f(12.0, false)) + 2.0 {
        p.text(
            pos2(rect.max.x - 2.0, cy),
            Align2::RIGHT_CENTER,
            &right,
            f(12.0, false),
            MUTED,
        );
    }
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
                    p.rect_filled(br, crate::more::CONTROL_RADIUS, HOVER);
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
    if ui.input(|i| i.pointer.any_pressed()) && !ui.input(|i| i.pointer.interact_pos().is_some_and(|pos| pop_rect.contains(pos))) {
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
            cp.rect_filled(cancel, crate::more::CONTROL_RADIUS, CARD);
            cp.rect_stroke(cancel, crate::more::CONTROL_RADIUS, Stroke::new(1.0, BORDER), StrokeKind::Inside);
            cp.text(cancel.center(), Align2::CENTER_CENTER, "Cancel", f(12.5, false), TEXT);
            if cres.clicked() {
                state.history_ui.clear_confirm_open = false;
            }
            let dres = ui.allocate_rect(confirm, Sense::click());
            let dp = ui.painter();
            dp.rect_filled(confirm, crate::more::CONTROL_RADIUS, ACCENT);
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
    if ui.input(|i| i.pointer.any_pressed()) && !ui.input(|i| i.pointer.interact_pos().is_some_and(|pos| pop_rect.contains(pos))) && !ui.rect_contains_pointer(anchor)
    {
        state.history_ui.clear_confirm_open = false;
    }
    out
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
    fn history_keeps_filters_inside_content_and_summary_on_desktop() {
        for width in [320.0, 420.0, 580.0, 760.0, 1010.0, 1240.0, 1280.0] {
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.history_ui.filters_open = true;
            let mut textures = LruTextureCache::new();
            let bounds = Rect::from_min_size(pos2(240.0, 0.0), vec2(width, 900.0));
            let mut render = || ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_max(egui::Pos2::ZERO, bounds.max)),
                    ..Default::default()
                },
                |ui| {
                    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                    render_history_page(&mut content, &mut textures, &mut state, &[], &[]);
                },
            );
            // Popups measure their bounds on the first pass.
            render().textures_delta.clear();
            let mut output = render();
            output.textures_delta.clear();
            let mut labels = Vec::new();
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    let label = text.galley.job.text.as_str();

                    assert!(
                        text.pos.x >= bounds.left() && text.pos.x + text.galley.size().x <= bounds.right() + 1.0,
                        "{label} outside {width}"
                    );
                    labels.push(label.to_owned());
                }
            }
            assert_eq!(labels.iter().any(|l| l == "Items watched"), width >= 624.);
            assert!(!labels.iter().any(|l| l=="Done"));
            for required in ["Watch history", "Playback status", "Minimum watch time", "Any status", "Any", "Completed", "15 minutes"] {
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

    fn history_clicks(width: f32, sessions: &[WatchSession]) -> impl FnMut(&mut ShellState, &str) -> ShellAction + '_ {
        let ctx = egui::Context::default();
        let mut textures = LruTextureCache::new();
        move |state: &mut ShellState, label: &str| {
            let mut point = None;
            let mut action = ShellAction::None;
            for frame in 0..4 {
                let mut input = egui::RawInput {
                    // Let the 190 ms menu reveal finish across the two layout frames before pressing.
                    predicted_dt: 0.1,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 960.))),
                    ..Default::default()
                };
                if frame >= 2 {
                    let pos = point.unwrap_or_else(|| panic!("missing {label} at {width}"));
                    input.events = vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos, button: if label == "Row menu" { egui::PointerButton::Secondary } else { egui::PointerButton::Primary },
                            pressed: frame == 2, modifiers: Default::default(),
                        },
                    ];
                }
                let mut output = ctx.run_ui(input, |ui| {
                    action = render_history_page(ui, &mut textures, state, sessions, &[]);
                });
                output.textures_delta.clear();
                for shape in output.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.text() == label && (label != "Activity" || t.pos.y < 70.) {
                            point = Some(t.pos + t.galley.size() * 0.5);
                        } else if label == "Row menu" && t.galley.text().contains("Winter") {
                            // The analytics rail repeats the title in the top titles list.
                            if point.is_none_or(|pos: egui::Pos2| t.pos.y < pos.y - 4. && t.pos.x < width * 0.55) {
                                point = Some(t.pos + vec2(4., 4.));
                            }
                        }
                    }
                }
            }
            action
        }
    }

    #[test]
    fn filter_list_applies_both_choices_and_resets_without_done() {
        let mut state=ShellState::new();
        let mut click=history_clicks(1280., &[]);
        click(&mut state,"Filters");
        assert!(state.history_ui.filters_open);
        click(&mut state,"In progress");
        assert_eq!(state.history_ui.status_filter,StatusFilter::InProgress);
        click(&mut state,"15 minutes");
        assert_eq!(state.history_ui.min_duration_secs,900);
        click(&mut state,"Reset");
        assert_eq!(state.history_ui.status_filter,StatusFilter::Any);
        assert_eq!(state.history_ui.min_duration_secs,0);
        click(&mut state,"×");
        assert!(!state.history_ui.filters_open);
    }

    #[test]
    fn history_playback_search_and_overflow() {
        let now = chrono::Utc::now();
        for width in [320., 1040., 1920.] {
            for (label, position, completed, expected) in [
                ("Play", 0., false, 0.),
                ("Resume", 45., false, 45.),
                ("Replay", 45., true, 0.),
            ] {
                let mut state = ShellState::new();
                let fp = "zip-episode";
                let url = "http://127.0.0.1:0/valor-zip/zip-episode";
                state.live_temp_links.insert(fp.into(), (url.into(), None));
                let sessions = [WatchSession {
                    id: "one".into(), fingerprint: fp.into(), collection_id: None,
                    item_title: "Winter S01E02".into(), start_time: now - chrono::Duration::seconds(45),
                    end_time: now, start_pos_secs: 0., end_pos_secs: position, completed, stopped_early: !completed,
                }];
                let mut click = history_clicks(width, &sessions);
                state.history_search = "absent".into();
                click(&mut state, "Clear filters");
                assert!(state.history_search.is_empty());
                state.history_search = "winter".into();
                assert_eq!(click(&mut state, label), ShellAction::PlayMediaFromMiniBar {
                    path: url.into(), start_secs: expected, audio_only: false,
                });
                if label == "Resume" {
                    click(&mut state, "Row menu");
                    assert_eq!(click(&mut state, "Add to favourites"), ShellAction::ToggleFavourite(fp.into()));
                    click(&mut state, "Row menu");
                    assert_eq!(click(&mut state, "Remove from history"), ShellAction::DeleteHistorySession("one".into()));
                    assert_eq!(click(&mut state, "Undo"), ShellAction::UndoDeleteHistorySession("one".into()));
                }
            }
        }
    }

    #[test]
    fn compact_activity_and_desktop_tools_dispatch_actions() {
        for width in [600., 1600.] {
            let mut state = ShellState::new();
            state.settings.trakt_access_token = "test".into();
            let mut click = history_clicks(width, &[]);
            if width < 1080. {
                click(&mut state, "Activity");
                assert!(state.history_ui.analytics_open);
            }
            assert_eq!(click(&mut state, "Export history"), ShellAction::None);
            assert_eq!(click(&mut state, "CSV"), ShellAction::ExportHistory(BookmarkRequest::EXPORT_CSV));
            assert_eq!(click(&mut state, "Clear history"), ShellAction::None);
            assert_eq!(click(&mut state, "Cancel"), ShellAction::None);
            assert!(!state.history_ui.clear_confirm_open);
            assert_eq!(click(&mut state, "Merge/sync with Trakt"), ShellAction::SyncTraktHistory);
            assert_eq!(click(&mut state, "Syncing…"), ShellAction::None);
            use crate::history::trakt::TraktSyncEvent;
            state.history_ui.trakt.apply_event(TraktSyncEvent::WatchedCacheUpdated(Default::default()));
            assert_eq!(click(&mut state, "Sync"), ShellAction::SyncTraktHistory);
            state.history_ui.trakt.apply_event(TraktSyncEvent::MarkFailed { fingerprint: String::new() });
            assert!(!state.history_ui.trakt.syncing);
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
            if frame == 1 {
                let point = click_at.expect("sort control was rendered");
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(panel) if panel.rect.contains(point)
                        && panel.rect.height() <= 40. && panel.rect.width() > 100.
                        && panel.corner_radius == CornerRadius::same((panel.rect.height() / 2.).ceil() as u8)
                )), "sort trigger must be a pill");
            }
            for shape in output.shapes {
                if let egui::Shape::Rect(panel) = &shape.shape {
                    if panel.fill == Color32::from_rgb(26,25,29) && panel.rect.height() > 140. {
                        assert!(panel.corner_radius.nw <= 6);
                        assert!(panel.rect.width() < 220., "oversized sort popup {:?}", panel.rect);
                        assert!((panel.rect.left() - click_at.unwrap().x).abs() < 40.);
                    }
                }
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
                        "Watch history" => {
                            assert!(text.pos.x >= 302.0, "history header overlapped the sidebar");
                            found_header = true;
                        }
                        "Activity" => {
                            assert!((text.pos.x - (1680. - 32. - 336. + 14.)).abs() < 1., "analytics did not use the content origin");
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

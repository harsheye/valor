use super::*;
use crate::{
    shell_state::LibrarySubView,
    texture_cache::LruTextureCache,
    view_models::{LibraryTab, MovieCardViewModel, SeriesCardViewModel},
};
use egui::{pos2, Id, RichText, UiBuilder};
use std::{collections::HashMap, path::Path};
use valor_core::models::PlaybackPosition;

use crate::skins::vlc::{
    fonts, icons::draw_svg_icon,
};
fn metrics() -> crate::skin_layout::Layout {
    crate::skin_layout::for_skin("vlc")
}
const ACCENT: Color32 = crate::skins::vlc::tokens::raw::DARK_ACCENT_MAIN;
type Positions = HashMap<String, PlaybackPosition>;

fn inset(width: f32) -> f32 {
    metrics().media.page_inset(width)
}
fn bold(_: &Ui, size: f32) -> FontId {
    fonts::inter_semibold(size)
}
fn text(ui: &Ui, p: Pos2, width: f32, s: &str, size: f32, strong: bool, color: Color32) {
    let font = if strong {
        bold(ui, size)
    } else {
        fonts::inter_regular(size)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    let g = ui.painter().layout_job(job);
    ui.painter().galley(p - vec2(0., g.size().y / 2.), g, color);
}
fn shell_accent(state: &ShellState) -> Color32 {
    state
        .settings
        .vlc_player_accent
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(ACCENT)
}

pub(crate) fn shell_palette(ui: &Ui, state: &ShellState) -> crate::skins::vlc::tokens::VlcPalette {
    crate::skins::vlc::tokens::VlcPalette::custom(
        ui.ctx(),
        &state.settings.vlc_appearance,
        shell_accent(state),
        &state.settings.vlc_skin,
    )
}

pub(crate) fn action_button(ui: &mut Ui, r: Rect, label: &str, primary: bool) -> bool {
    let resp = ui
        .interact(r, ui.next_auto_id().with(label), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.skip_ahead_auto_ids(1);
    let hot = resp.hovered() || resp.has_focus();
    let tk = crate::skins::vlc::palette(ui).tokens;
    let fill = match (primary, hot) {
        (true, true) => tk.accent_bright,
        (true, false) => tk.accent_main,
        (false, true) => tk.bg_a1,
        _ => tk.bg_a4,
    };
    ui.painter().rect_filled(r, 5, fill);
    let icon = if label.starts_with('▶') {
        Some("play")
    } else if label.starts_with('+') {
        Some("add")
    } else {
        None
    };
    let fg = if primary { tk.bg_b2 } else { tk.fg_2 };
    let label = label.trim_start_matches(['▶', '+', ' ']);
    let font = fonts::inter_medium(14.);
    let shift = if let Some(icon) = icon {
        let width = ui
            .painter()
            .layout_no_wrap(label.into(), font.clone(), fg)
            .size()
            .x;
        draw_svg_icon(
            ui.painter(),
            r.center() - vec2(width / 2. + 3., 0.),
            20.,
            fg,
            icon,
        );
        12.
    } else {
        0.
    };
    ui.painter().text(
        r.center() + vec2(shift, 0.),
        Align2::CENTER_CENTER,
        label,
        font,
        fg,
    );
    resp.clicked()
}
pub(super) fn header(ui: &mut Ui, screen: Rect, state: &mut ShellState, action: &mut ShellAction) {
    let bar = Rect::from_min_size(screen.min, vec2(screen.width(), metrics().bar_height));
    let drag = ui.interact(
        bar.shrink(7.),
        Id::unique("vlc_drag"),
        Sense::click_and_drag(),
    );
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        *action = ShellAction::ToggleMaximizeWindow;
    }
    navigation(ui, bar, state, action, cfg!(target_os = "macos"));
}

fn navigation(ui: &mut Ui, bar: Rect, state: &mut ShellState, action: &mut ShellAction, mac: bool) {
    let pal = shell_palette(ui, state);
    let tk = pal.tokens;
    ui.painter().rect_filled(bar, 0, metrics().bar_bg.unwrap_or(tk.bg_a3_transparent));
    let x = bar.left() + if mac { 99. } else { 25. };
    let y = bar.center().y;
    let home = ui.interact(Rect::from_center_size(pos2(x,y), vec2(32.,32.)),
        Id::unique("vlc_header_home"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::tr("Home"));
    if home.hovered() || home.has_focus() {
        ui.painter().rect_filled(home.rect, 4, tk.bg_a1);
    }
    app_icon(ui, pos2(x,y));
    if home.clicked() {
        select_page(ui.ctx(), state, NavItem::Home, None);
        *action = ShellAction::SelectNav(NavItem::Home);
    }
    if !state.in_settings() {
        let collapsed = rail_collapsed(ui, state, bar.width());
        let rect = Rect::from_center_size(pos2(x+40.,y),vec2(32.,32.));
        let resp = ui.interact(rect, Id::unique("vlc_sidebar_toggle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if collapsed { "Expand sidebar" } else { "Collapse sidebar" });
        if resp.hovered() { ui.painter().rect_filled(rect, 4, tk.bg_a1); }
        draw_svg_icon(ui.painter(), rect.center(), 20., tk.fg_a1, if collapsed { "expand-sidebar" } else { "collapse-sidebar" });
        if resp.clicked() {
            if state.in_settings() {
                ui.data_mut(|d| d.insert_temp(Id::unique("vlc_settings_rail_collapsed"), !collapsed));
            } else {
                state.settings.vlc_sidebar_collapsed = !collapsed;
                state.persist_settings();
            }
        }
    }
    let left = x + 104.;
    let right = bar.right() - if mac { 96. } else { 254. };
    if bar.center().x > left + 24. && bar.center().x < right - 24. {
        ui.painter().text(
            bar.center(),
            Align2::CENTER_CENTER,
            "Valor",
            fonts::inter_regular(14.),
            tk.fg_a2,
        );
    }
    for (name, cx) in [
        ("more", x + 80.),
        ("search", bar.right() - if mac { 76. } else { 234. }),
        ("settings", bar.right() - if mac { 34. } else { 192. }),
    ] {
        let r = Rect::from_center_size(pos2(cx, y), vec2(32., 32.));
        let hit = ui
            .interact(r, Id::unique(("vlc_header", name)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let active = match name {
            "settings" => state.in_settings(),
            "more" => state.active_popup == Some(ActivePopupMenu::File),
            _ => state.active_popup == Some(ActivePopupMenu::SmallSearch),
        };
        draw_svg_icon(
            ui.painter(),
            r.center(),
            if name == "more" { 28. } else { 24. },
            if active || hit.hovered() {
                pal.accent
            } else {
                tk.fg_a2
            },
            if active && name == "settings" {
                "settings-active"
            } else {
                name
            },
        );
        if hit.clicked() {
            match name {
                "more" => {
                    state.file_menu_pos = r.left_bottom();
                    state.recent_submenu_open = false;
                    state.toggle_popup(ActivePopupMenu::File);
                }
                "search" => {
                    state.request_search_focus = true;
                    state.search_dropdown_dismissed = false;
                    state.toggle_popup(ActivePopupMenu::SmallSearch);
                }
                _ => {
                    state.open_settings();
                    state.settings_section = 7;
                }
            }
        }
    }
    let _ = action;
}

pub(super) fn select_page(ctx: &egui::Context, state: &mut ShellState, nav: NavItem, tab: Option<LibraryTab>) {
    state.leave_settings();
    state.close_popup();
    state.selected_folder = None;
    state.selected_series = None;
    state.selected_series_season = None;
    state.selected_playlist_id = None;
    state.library_subview = LibrarySubView::Category;
    state.selected_nav = nav;
    if let Some(t) = tab {
        state.library_tab = t;
        state.library_tab_user_picked = true;
    }
    ctx.data_mut(|d| {
        d.remove::<String>(Id::unique("library_movie"));
        d.insert_temp(Id::unique("valor_this_pc_main_view"), false);
    });
}

fn rail_collapsed(ui: &Ui, state: &ShellState, width: f32) -> bool {
    if state.in_settings() {
        width < 836. || ui.data(|d| d.get_temp::<bool>(Id::unique("vlc_settings_rail_collapsed"))).unwrap_or(false)
    } else {
        state.settings.vlc_sidebar_collapsed
    }
}

pub(super) fn rail(
    ui: &mut Ui,
    body: Rect,
    state: &mut ShellState,
    action: &mut ShellAction,
) -> Rect {
    let pal = shell_palette(ui, state);
    let tk = pal.tokens;
    let collapsed = rail_collapsed(ui, state, body.width());
    let w = if collapsed { metrics().rail_width } else { 216. };
    let panel = Rect::from_min_size(body.min, vec2(w, body.height()));
    ui.painter().rect_filled(panel, 0, metrics().sidebar_bg.unwrap_or(tk.bg_a5));
    ui.painter().vline(panel.right() - 0.5, panel.y_range(), Stroke::new(1., tk.divider_bright));
    let mut child = ui.new_child(
        UiBuilder::new().max_rect(panel.shrink2(vec2(if collapsed { 4. } else { 10. }, 12.))),
    );
    egui::ScrollArea::vertical()
        .id_salt("vlc_library_rail")
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for (label, icon, selected, nav, tab) in [
                ("Home", "home", "home-active", NavItem::Home, None),
                (
                    "Videos",
                    "videos",
                    "videos-active",
                    NavItem::Library,
                    Some(LibraryTab::Videos),
                ),
                ("Music", "songs", "songs-active", NavItem::Music, None),
                (
                    "Network",
                    "streaming",
                    "streaming-active",
                    NavItem::Servers,
                    None,
                ),
                (
                    "Playlists",
                    "playlist",
                    "playlist-active",
                    NavItem::Library,
                    Some(LibraryTab::Playlists),
                ),
                (
                    "Recent",
                    "recent",
                    "recent-two-tone",
                    NavItem::History,
                    None,
                ),
                ("Add item", "add", "add", NavItem::Scans, None),
            ] {
                let label = crate::tr(label);
                let on = state.selected_nav == nav
                    && tab.is_none_or(|t| {
                        if t == LibraryTab::Videos {
                            state.library_tab != LibraryTab::Playlists
                        } else {
                            t == state.library_tab
                        }
                    });
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 4, tk.bg_a1);
                }
                draw_svg_icon(
                    ui.painter(),
                    if collapsed { r.center() } else { r.left_center() + vec2(15., 0.) },
                    20.,
                    if on { pal.accent } else { tk.fg_a2 },
                    if on { selected } else { icon },
                );
                let resp = if collapsed { resp.on_hover_text(label) } else { resp };
                if !collapsed {
                    ui.painter().text(
                        r.left_center() + vec2(38., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        fonts::inter_regular(14.),
                        if on { tk.fg_2 } else { tk.fg_a2 },
                    );
                }
                let music_exp_id = Id::unique("vlc_music_nav_expanded");
                let music_expanded = ui
                    .data(|d| d.get_temp::<bool>(music_exp_id))
                    .unwrap_or(state.selected_nav == NavItem::Music);
                if nav == NavItem::Music && !collapsed {
                    let chev_r = Rect::from_center_size(r.right_center() - vec2(14., 0.), vec2(20., 20.));
                    draw_svg_icon(
                        ui.painter(),
                        chev_r.center(),
                        14.,
                        if on { pal.accent } else { tk.fg_a3 },
                        if music_expanded { "chevron-down" } else { "chevron-right" },
                    );
                }
                if resp.clicked() {
                    if label == "Add item" {
                        *action = ShellAction::OpenFilePicker;
                        continue;
                    }
                    if nav == NavItem::Music && !collapsed {
                        let next_exp = if state.selected_nav == NavItem::Music {
                            !music_expanded
                        } else {
                            true
                        };
                        ui.data_mut(|d| d.insert_temp(music_exp_id, next_exp));
                    }
                    select_page(ui.ctx(), state, nav, tab);
                    *action = ShellAction::SelectNav(nav);
                }
                if nav == NavItem::Music && !collapsed && music_expanded {
                    for (sub_idx, (sub_label, sub_icon)) in [
                        ("Tracks", "music"),
                        ("Favourites", "favorite"),
                        ("Queue", "lists"),
                        ("Playlists", "playlist"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let sub_on = state.selected_nav == NavItem::Music
                            && state.selected_folder.is_none()
                            && state.music_tab == sub_idx;
                        let (sr, sresp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 32.),
                            Sense::click(),
                        );
                        let sresp = sresp.on_hover_cursor(CursorIcon::PointingHand);
                        let pill = Rect::from_min_max(sr.min + vec2(16., 1.), sr.max - vec2(2., 1.));
                        if sub_on || sresp.hovered() {
                            ui.painter().rect_filled(pill, 4, tk.bg_a1);
                        }
                        draw_svg_icon(
                            ui.painter(),
                            pill.left_center() + vec2(14., 0.),
                            16.,
                            if sub_on { pal.accent } else { tk.fg_a3 },
                            sub_icon,
                        );
                        ui.painter().text(
                            pill.left_center() + vec2(32., 0.),
                            Align2::LEFT_CENTER,
                            crate::tr(sub_label),
                            fonts::inter_regular(13.),
                            if sub_on { tk.fg_1 } else { tk.fg_a2 },
                        );
                        if sresp.clicked() {
                            state.selected_nav = NavItem::Music;
                            state.selected_folder = None;
                            state.music_tab = sub_idx;
                            *action = ShellAction::SelectNav(NavItem::Music);
                        }
                    }
                }
            }
        });
    Rect::from_min_max(body.min + vec2(w, 0.), body.max)
}

pub(super) fn owns_page(ui: &Ui, s: &ShellState) -> bool {
    s.selected_folder.is_none()
        && match s.selected_nav {
            NavItem::Home | NavItem::Servers | NavItem::Scans => true,
            NavItem::Library => {
                s.library_subview == LibrarySubView::Category
                    && s.selected_series.is_none()
                    && ui
                        .ctx()
                        .data(|d| d.get_temp::<String>(Id::unique("library_movie")).is_none())
            }
            _ => false,
        }
}
pub(super) fn page(
    ui: &mut Ui,
    s: &mut ShellState,
    t: &ShellTokens,
    items: &[MediaItem],
    positions: &Positions,
    cache: &mut LruTextureCache,
) -> ShellAction {
    let mut action = ShellAction::None;
    let home = s.selected_nav == NavItem::Home;
    let tab = s.library_tab;
    if matches!(s.selected_nav, NavItem::Servers | NavItem::Scans) {
        return network_or_folders(ui, s, t, items, cache);
    }
    if !home && tab == LibraryTab::Playlists {
        let r = ui
            .max_rect()
            .shrink2(vec2(inset(ui.max_rect().width()), 20.));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(r));
        let active = s.library_cache.active_items.clone();
        crate::playlists_tab::render_playlists_view(&mut inner, s, &active, t, cache, &mut action);
        return action;
    }
    let movies = s.library_cache.movies.clone();
    let shows = s.library_cache.series.clone();
    let videos = s.library_cache.other_videos.clone();
    let mut cards = Vec::new();
    if home || tab == LibraryTab::Movies {
        cards.extend(movies.iter().map(Card::Movie));
    }
    if home || tab == LibraryTab::Series {
        cards.extend(shows.iter().map(Card::Show));
    }
    if home || tab == LibraryTab::Videos {
        cards.extend(videos.iter().map(Card::Movie));
    }
    if cards.is_empty() && home && s.music_search.is_empty() && s.root_folders.is_empty() {
        let c = ui.max_rect().center();
        let msg = if home {
            "Your library is empty"
        } else {
            match tab {
                LibraryTab::Movies => "No movies yet",
                LibraryTab::Series => "No series yet",
                _ => "No videos yet",
            }
        };
        ui.painter().text(
            c - vec2(0., 34.),
            Align2::CENTER_CENTER,
            msg,
            bold(ui, 25.),
            crate::skins::vlc::palette(ui).text_primary,
        );
        if action_button(
            ui,
            Rect::from_center_size(c + vec2(0., 26.), vec2(148., 48.)),
            "Add folder",
            true,
        ) {
            action = ShellAction::AddFolderPicker;
        }
        return action;
    }
    if home {
        cards.sort_by_cached_key(|card| {
            std::cmp::Reverse(match card {
                Card::Movie(m) => m.last_watched_at.filter(|_| !m.is_watched),
                Card::Show(v) => v.last_watched_at.filter(|_| !v.is_completed),
            })
        });
    }
    let w = ui.available_width();
    let pad = inset(w);
    let tk = shell_palette(ui, s).tokens;
    crate::ui_helpers::slim_vscroll(ui, ("vlc_library", home, tab as u8), |ui| {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.add_space(12.);
        if !home {
            videos_page(ui, s, cache, &cards, w, pad, positions, &mut action);
            return;
        }
        let count = column_count(w, pad, 4, metrics().tile_gap);
        if !cards.is_empty() {
            shelf_heading(ui, w, pad, "Continue Watching");
            cards.sort_by_key(|card| !card.in_progress());
            grid(
                ui,
                s,
                cache,
                &cards[..cards.len().min(count)],
                4,
                w,
                pad,
                positions,
                &mut action,
            );
        }
        let gap = metrics().square_gap;
        let n = column_count(w, pad, 6, gap);
        let side = crate::ui_kit::tile_width(w - 2. * pad, n, gap);
        for audio in [true, false] {
            let len = if audio {
                s.music_search.len()
            } else {
                s.root_folders.len()
            };
            if len == 0 {
                continue;
            }
            shelf_heading(
                ui,
                w,
                pad,
                if audio {
                    "Listen Again"
                } else {
                    "Frequently Visited Folders"
                },
            );
            crate::ui_kit::shelf_row(ui, w, pad, side + 60., len, n, gap, |ui, i, min, side| {
                let r = Rect::from_min_size(min, egui::Vec2::splat(side));
                let h = ui
                    .interact(r, ui.scope_id().with((audio, i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter()
                    .rect_filled(r, metrics().square_radius, if h.hovered() { tk.bg_a1 } else { tk.bg_a4 });
                draw_svg_icon(
                    ui.painter(),
                    r.center(),
                    56.,
                    tk.accent_main,
                    if audio { "album" } else { "folder-two-tone" },
                );
                if audio {
                    let (label, path) = &s.music_search[i];
                    let (name, artist) = label.split_once('·').unwrap_or((label, ""));
                    text(
                        ui,
                        r.left_bottom() + vec2(0., 16.),
                        side,
                        name.trim(),
                        14.,
                        false,
                        tk.fg_2,
                    );
                    text(
                        ui,
                        r.left_bottom() + vec2(0., 36.),
                        side,
                        artist.trim(),
                        12.,
                        false,
                        tk.fg_a2,
                    );
                    if h.clicked() {
                        action = ShellAction::PlayMediaFromMiniBar {
                            path: path.into(),
                            start_secs: 0.,
                            audio_only: true,
                        };
                    }
                } else {
                    let root = &s.root_folders[i];
                    text(
                        ui,
                        r.left_bottom() + vec2(0., 16.),
                        side,
                        Path::new(&root.path)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .as_ref(),
                        14.,
                        false,
                        tk.fg_2,
                    );
                    if h.clicked() {
                        action = ShellAction::SelectFolder(root.path.clone());
                    }
                }
            });
        }
    });
    action
}

#[derive(Clone, Copy)]
enum Card<'a> {
    Movie(&'a MovieCardViewModel),
    Show(&'a SeriesCardViewModel),
}
impl<'a> Card<'a> {
    fn created_at(self) -> chrono::DateTime<chrono::Utc> {
        match self {
            Self::Movie(movie) => movie.created_at,
            Self::Show(show) => show.created_at,
        }
    }
    fn title(self) -> &'a str {
        match self {
            Self::Movie(m) => &m.display_title,
            Self::Show(s) => &s.title,
        }
    }
    fn art(
        self,
        ui: &Ui,
        s: &ShellState,
        cache: &mut LruTextureCache,
    ) -> Option<egui::TextureHandle> {
        let (fp, key) = match self {
            Self::Movie(m) => (m.primary_fingerprint.as_str(), None),
            Self::Show(v) => (v.primary_fingerprint.as_str(), Some(v.series_key.as_str())),
        };
        crate::showcase::art(ui, s, cache, fp, key, false)
    }
    fn progress(self) -> f32 {
        match self {
            Self::Movie(m) => m.progress.unwrap_or_default(),
            Self::Show(v) => v.progress,
        }
    }
    fn in_progress(self) -> bool {
        match self {
            Self::Movie(m) => m.resume_pos_secs.is_some(),
            Self::Show(s) => !s.is_completed && s.progress > 0.,
        }
    }
    fn target(self, positions: &Positions) -> Option<(&'a str, f64)> {
        match self {
            Self::Movie(m) => Some((&m.primary_file_path, m.resume_pos_secs.unwrap_or_default())),
            Self::Show(v) => v.next_episode_item.as_ref().map(|e| {
                (
                    e.file_path.as_str(),
                    positions
                        .get(&e.fingerprint)
                        .filter(|p| !p.completed)
                        .map_or(0., |p| p.position_secs),
                )
            }),
        }
    }
    fn play(self, positions: &Positions) -> ShellAction {
        if let Some((path, start_secs)) = self.target(positions) {
            ShellAction::PlayMediaFromMiniBar {
                path: path.into(),
                start_secs,
                audio_only: false,
            }
        } else {
            ShellAction::None
        }
    }
    fn info(self, s: &ShellState) -> String {
        let mut parts = Vec::new();
        let height = match self {
            Self::Movie(m) => m.height,
            Self::Show(v) => {
                let n = v.episodes.iter().filter(|e| !e.is_missing).count();
                parts.push(format!("{n} episode{}", if n == 1 { "" } else { "s" }));
                let total = s
                    .tmdb_info_for(&v.series_key)
                    .map_or(0, |i| i.total_episodes as usize);
                let missing = total.max(v.episode_count).saturating_sub(n);
                if missing > 0 {
                    parts.push(format!("{missing} missing"));
                } else if total > 0 {
                    parts.push("complete".into());
                }
                v.next_episode_item.as_ref().and_then(|ep| ep.height)
            }
        };
        if let Some(h) = height {
            parts.push(if h >= 2160 {
                "4K".into()
            } else {
                format!("{h}p")
            });
        }
        if let Self::Movie(m) = self {
            if let Some(pos) = m.resume_pos_secs {
                let mins = ((m.duration_secs - pos) / 60.).ceil() as u64;
                parts.push(format!(
                    "{mins} minute{} left",
                    if mins == 1 { "" } else { "s" }
                ));
            } else if m.duration_secs > 0. {
                parts.push(crate::view_models::format_duration_compact(m.duration_secs));
            }
        }
        parts.join(", ")
    }
    fn details(self, ui: &Ui, s: &mut ShellState) {
        s.selected_nav = NavItem::Library;
        s.library_subview = LibrarySubView::Category;
        s.library_tab_user_picked = true;
        match self {
            Self::Show(v) => {
                s.library_tab = LibraryTab::Series;
                s.selected_series = Some(v.series_key.clone());
                s.selected_series_season = None;
            }
            Self::Movie(m) => {
                s.library_tab = LibraryTab::Movies;
                ui.ctx().data_mut(|d| {
                    d.insert_temp(Id::unique("library_movie"), m.primary_fingerprint.clone())
                });
            }
        }
    }
}
fn column_count(w: f32, pad: f32, max_cols: usize, gap: f32) -> usize {
    let available = (w - 2. * pad + gap).max(1.);
    let target = (available / 216.).floor() as usize;
    let max_width = if max_cols >= 6 { 216. } else { 320. };
    target.clamp(1, max_cols).max((available / (max_width + gap)).ceil() as usize)
}
fn shelf_heading(ui: &mut Ui, width: f32, pad: f32, title: &str) {
    crate::ui_kit::shelf_heading(
        ui,
        width,
        pad,
        47.,
        crate::tr(title),
        20.,
        crate::skins::vlc::palette(ui).text_primary,
    );
}
fn grid(
    ui: &mut Ui,
    s: &mut ShellState,
    cache: &mut LruTextureCache,
    cards: &[Card<'_>],
    max_cols: usize,
    w: f32,
    pad: f32,
    positions: &Positions,
    action: &mut ShellAction,
) {
    let videos = s.selected_nav == NavItem::Library && s.library_tab == LibraryTab::Videos;
    let style = metrics();
    let gap = style.tile_gap;
    let cols = column_count(w, pad, max_cols, gap);
    let width = crate::ui_kit::tile_width(w - 2. * pad, cols, gap);
    let height = width * 9. / 16.;
    for chunk in cards.chunks(cols) {
        crate::ui_kit::shelf_row(
            ui,
            w,
            pad,
            height + if videos { 72. } else { 57. },
            chunk.len(),
            cols,
            gap,
            |ui, index, min, width| {
            let card = chunk[index];
            let r = Rect::from_min_size(min, vec2(width, height));
            let resp = ui
                .interact(
                    r.expand2(vec2(0., 24.)).translate(vec2(0., 24.)),
                    ui.next_auto_id(),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let resp = if videos {
                resp
            } else {
                resp.on_hover_text(card.title())
            };
            ui.skip_ahead_auto_ids(1);
            if !ui.is_rect_visible(resp.rect) {
                return;
            }
            let art = if let (true, Card::Movie(movie)) = (videos, card) {
                crate::media_pages::thumbnail_path(&movie.primary_fingerprint).and_then(|path| {
                    cache
                        .get_or_request(ui.ctx(), &path.to_string_lossy(), Some(&path))
                        .cloned()
                })
            } else {
                card.art(ui, s, cache)
            };
            let tk = shell_palette(ui, s).tokens;
            crate::ui_kit::tile_artwork(
                ui,
                r,
                art.as_ref(),
                tk.bg_a4,
                style.tile_radius,
                style.artwork_radius,
                |ui, rect| draw_svg_icon(ui.painter(), rect.center(), 32., tk.fg_a3, "play"),
            );
            if !videos && (resp.hovered() || resp.has_focus()) {
                let accent = style.focus_color.unwrap_or_else(|| shell_palette(ui, s).accent);
                crate::ui_kit::tile_stroke(
                    ui.painter(),
                    r,
                    style.tile_radius,
                    style.border_width,
                    accent,
                    StrokeKind::Outside,
                );
            }
            if resp.clicked() {
                crate::motion::origin(ui.ctx(), r, art.as_ref());
                if videos || s.selected_nav == NavItem::Home {
                    *action = card.play(positions);
                } else {
                    card.details(ui, s);
                }
            }
            match card {
                Card::Movie(m) => {
                    crate::media_pages::attach_media_context_menu(
                        &resp,
                        &m.primary_file_path,
                        &m.primary_fingerprint,
                        &mut s.selected_media_info,
                        action,
                    );
                }
                Card::Show(v) => {
                    if !v.primary_file_path.is_empty() {
                        crate::media_pages::attach_media_context_menu(
                            &resp,
                            &v.primary_file_path,
                            &v.primary_fingerprint,
                            &mut s.selected_media_info,
                            action,
                        );
                    }
                }
            }
            if let (true, Card::Movie(movie)) = (videos, card) {
                let duration = crate::view_models::format_duration_compact(movie.duration_secs);
                let position = r.right_bottom() - vec2(10., 10.);
                let galley =
                    ui.painter()
                        .layout_no_wrap(duration, FontId::proportional(12.), Color32::WHITE);
                let badge = Rect::from_min_max(position - galley.size() - vec2(12., 6.), position);
                ui.painter()
                    .rect_filled(badge, 5, Color32::from_black_alpha(190));
                ui.painter().galley(badge.min + vec2(6., 3.), galley, Color32::WHITE);
            }
            let progress = card.progress();
            if progress > 0. || matches!(card, Card::Show(_)) {
                let pal = shell_palette(ui, s);
                ui.painter().hline(
                    r.x_range(),
                    r.bottom() + 9.,
                    Stroke::new(3., pal.tokens.fg_a4),
                );
                ui.painter().hline(
                    r.left()..=r.left() + width * progress,
                    r.bottom() + 9.,
                    Stroke::new(3., pal.accent),
                );
            }
            text(
                ui,
                r.left_bottom() + vec2(0., 28.),
                width,
                card.title(),
                style.title_size,
                true,
                style.title_color.unwrap_or_else(|| crate::skins::vlc::palette(ui).text_primary),
            );
            text(
                ui,
                r.left_bottom() + vec2(0., 45.),
                width,
                &card.info(s),
                13.,
                false,
                crate::skins::vlc::palette(ui).text_secondary,
            );
        },
        );
    }
}
fn view_toggle_icons(ui: &mut Ui, right_x: f32, cy: f32, is_grid: bool) -> Option<bool> {
    let r = Rect::from_center_size(pos2(right_x - 16., cy), vec2(32., 32.));
    let resp = ui
        .interact(r, ui.next_auto_id().with("vlc_view_toggle"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if is_grid {
            "Switch to list view"
        } else {
            "Switch to tile view"
        });
    ui.skip_ahead_auto_ids(1);
    let pal = crate::skins::vlc::palette(ui);
    ui.painter().rect_filled(
        r,
        6,
        if resp.hovered() {
            pal.tokens.bg_a1
        } else {
            pal.tokens.bg_accent_bright
        },
    );
    draw_svg_icon(
        ui.painter(),
        r.center(),
        18.,
        if resp.hovered() || is_grid {
            pal.accent
        } else {
            pal.text_primary
        },
        if is_grid { "grid" } else { "list" },
    );
    resp.clicked().then_some(!is_grid)
}

fn videos_page(
    ui: &mut Ui,
    s: &mut ShellState,
    cache: &mut LruTextureCache,
    cards: &[Card<'_>],
    w: f32,
    pad: f32,
    positions: &Positions,
    action: &mut ShellAction,
) {
    let sort_id = Id::unique(("vlc_library_sort", s.library_tab as u8));
    let mut sort_mode: u8 = ui.data(|d| d.get_temp(sort_id)).unwrap_or(0);
    let page_title = match s.library_tab {
        LibraryTab::Movies => crate::tr("Movies"),
        LibraryTab::Series => crate::tr("Series"),
        _ => crate::tr("Videos"),
    };
    let count_sub = match s.library_tab {
        LibraryTab::Series => format!("{} show{}", cards.len(), if cards.len() == 1 { "" } else { "s" }),
        LibraryTab::Movies => format!("{} movie{}", cards.len(), if cards.len() == 1 { "" } else { "s" }),
        _ => format!("{} file{}", cards.len(), if cards.len() == 1 { "" } else { "s" }),
    };
    let tk_tabs = crate::skins::vlc::palette(ui).tokens;
    let is_grid = s.library_view != crate::view_models::ViewMode::List;
    let available = (w - pad * 2.).max(1.);
    let content_w = if is_grid { available } else { available.min(1080.) };
    let content_pad = ((w - content_w) * 0.5).max(pad);

    let (hdr, _) = ui.allocate_exact_size(vec2(w, 102.), Sense::hover());
    let x0 = hdr.left() + content_pad;
    let title_y = hdr.top() + 26.;
    text(ui, pos2(x0, title_y), content_w * 0.5, page_title, 24., true, tk_tabs.fg_1);
    text(ui, pos2(x0, title_y + 24.), content_w * 0.5, &count_sub, 12.5, false, tk_tabs.fg_a2);

    let right_x = x0 + content_w;
    let play_all_r = Rect::from_min_size(pos2(right_x - 104., title_y - 10.), vec2(104., 34.));
    if action_button(ui, play_all_r, "▶  Play all", true) {
        let paths: Vec<PathBuf> = cards
            .iter()
            .filter_map(|c| match c {
                Card::Movie(m) if !m.primary_file_path.is_empty() => {
                    Some(PathBuf::from(&m.primary_file_path))
                }
                Card::Show(v) if !v.primary_file_path.is_empty() => {
                    Some(PathBuf::from(&v.primary_file_path))
                }
                _ => None,
            })
            .collect();
        if !paths.is_empty() {
            *action = ShellAction::PlayFolder(paths);
        }
    }

    let sort_r = Rect::from_min_size(pos2(play_all_r.left() - 78., title_y - 10.), vec2(68., 34.));
    let sort_resp = ui
        .interact(sort_r, Id::unique("vlc_videos_sort_btn"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(sort_r, 6, if sort_resp.hovered() { tk_tabs.bg_a4 } else { tk_tabs.bg_a2 });
    ui.painter().rect_stroke(sort_r, 6, Stroke::new(1., tk_tabs.divider_dim), StrokeKind::Inside);
    ui.painter().text(sort_r.center(), Align2::CENTER_CENTER, "Sort", fonts::inter_medium(12.5), tk_tabs.fg_1);
    egui::Popup::menu(&sort_resp)
        .frame(crate::skins::vlc::components::popup_frame(ui))
        .show(|ui| {
            for (mode, label) in [(0, "Date added"), (1, "Name"), (2, "Duration")] {
                if crate::skins::vlc::components::choice(ui, sort_mode == mode, label).clicked() {
                    sort_mode = mode;
                    ui.data_mut(|d| d.insert_temp(sort_id, mode));
                    ui.close();
                }
            }
        });

    if let Some(next_grid) = view_toggle_icons(ui, right_x, hdr.bottom() - 18., is_grid) {
        s.library_view = if next_grid {
            crate::view_models::ViewMode::Grid
        } else {
            crate::view_models::ViewMode::List
        };
    }

    let tab_y = hdr.bottom() - 32.;
    let mut tab_x = x0;
    let strip = Rect::from_min_size(pos2(x0, tab_y), vec2(276., 30.));
    ui.painter().rect_filled(strip, 3, tk_tabs.bg_b2);
    for (tab, label, tw) in [
        (LibraryTab::Videos, "Videos", 92.),
        (LibraryTab::Movies, "Movies", 92.),
        (LibraryTab::Series, "Series", 92.),
    ] {
        let tr = Rect::from_min_size(pos2(tab_x, tab_y), vec2(tw, 28.));
        let active_tab = s.library_tab == tab;
        let hit = ui
            .interact(tr, Id::unique(("vlc_right_tab", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.hovered() {
            ui.painter().rect_filled(tr, 3, tk_tabs.bg_a2);
        }
        if active_tab {
            ui.painter().rect_filled(Rect::from_min_size(tr.left_bottom() + vec2(8., 0.),
                vec2(tw - 16., 2.)), 0, tk_tabs.accent_main);
        }
        ui.painter().text(
            tr.center(),
            Align2::CENTER_CENTER,
            label,
            fonts::inter_medium(12.5),
            if active_tab { tk_tabs.accent_main } else { tk_tabs.fg_a2 },
        );
        if hit.clicked() {
            s.library_tab = tab;
            s.library_tab_user_picked = true;
        }
        tab_x += tw;
    }

    let mut filtered: Vec<Card<'_>> = cards.to_vec();
    match sort_mode {
        1 => filtered.sort_by(|a, b| a.title().to_lowercase().cmp(&b.title().to_lowercase())),
        2 => filtered.sort_by(|a, b| {
            let da = match a {
                Card::Movie(m) => m.duration_secs,
                Card::Show(_) => 0.,
            };
            let db = match b {
                Card::Movie(m) => m.duration_secs,
                Card::Show(_) => 0.,
            };
            db.total_cmp(&da)
        }),
        _ => filtered.sort_by_key(|c| std::cmp::Reverse(c.created_at())),
    }

    if filtered.is_empty() {
        ui.add_space(48.);
        let empty_msg = match s.library_tab {
            LibraryTab::Movies => "No movies yet",
            LibraryTab::Series => "No series yet",
            _ => "No videos yet",
        };
        let (er, _) = ui.allocate_exact_size(vec2(w, 80.), Sense::hover());
        ui.painter().text(
            er.center(),
            Align2::CENTER_CENTER,
            empty_msg,
            bold(ui, 20.),
            tk_tabs.fg_a2,
        );
        return;
    }

    ui.add_space(6.);
    if is_grid {
        grid(ui, s, cache, &filtered, 4, w, content_pad, positions, action);
    } else {
        for card in &filtered {
            let (r, _) = ui.allocate_exact_size(vec2(w, 60.), Sense::hover());
            let inner = Rect::from_min_size(pos2(x0, r.top() + 2.), vec2(content_w, 56.));
            let resp = ui
                .interact(inner, ui.next_auto_id(), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.skip_ahead_auto_ids(1);
            if !ui.is_rect_visible(inner) {
                continue;
            }
            let hovered = resp.hovered();
            if hovered {
                ui.painter().rect_filled(inner, 8, tk_tabs.bg_a2);
                ui.painter().rect_stroke(inner, 8, Stroke::new(1., tk_tabs.divider_dim), StrokeKind::Inside);
            }
            let thumb = Rect::from_min_size(pos2(inner.left() + 8., inner.center().y - 19.), vec2(66., 38.));
            if let Some(tex) = card.art(ui, s, cache) {
                crate::design_tokens::paint_cover_image(ui, &tex, thumb, CornerRadius::same(5));
            } else {
                ui.painter().rect_filled(thumb, 5, tk_tabs.bg_a4);
            }
            if card.in_progress() {
                let p = card.progress().clamp(0., 1.);
                ui.painter().hline(thumb.x_range(), thumb.bottom(), Stroke::new(3., tk_tabs.fg_a4));
                ui.painter().hline(thumb.left()..=thumb.left() + p * thumb.width(), thumb.bottom(), Stroke::new(3., tk_tabs.accent_main));
            }
            let missing_label = match card {
                Card::Show(v) => {
                    let n = v.episodes.iter().filter(|e| !e.is_missing).count();
                    let total = s.tmdb_info_for(&v.series_key).map_or(0, |i| i.total_episodes as usize);
                    let missing = total.max(v.episode_count).saturating_sub(n);
                    (missing > 0).then(|| format!("{missing} missing"))
                }
                _ => None,
            };
            let right_reserve = if hovered { 98. } else { 12. } + if missing_label.is_some() { 92. } else { 0. };
            let tx = thumb.right() + 14.;
            let tw = (inner.right() - right_reserve - tx).max(40.);
            let info_clean = card.info(s).replace(", ", " · ");
            text(ui, pos2(tx, inner.center().y - 9.), tw, card.title(), 14., true, tk_tabs.fg_1);
            text(ui, pos2(tx, inner.center().y + 10.), tw, &info_clean, 12., false, tk_tabs.fg_a2);
            if let Some(miss) = missing_label {
                let mx = if hovered { inner.right() - 102. } else { inner.right() - 14. };
                ui.painter().text(pos2(mx, inner.center().y), Align2::RIGHT_CENTER, miss, fonts::inter_medium(12.), tk_tabs.accent_main);
            }
            let mut play_clicked = false;
            if hovered {
                let btn_r = Rect::from_center_size(pos2(inner.right() - 48., inner.center().y), vec2(78., 30.));
                play_clicked = action_button(ui, btn_r, "▶ Play", false);
            }
            if play_clicked || resp.clicked() {
                *action = card.play(positions);
            }
            match card {
                Card::Movie(m) => {
                    crate::media_pages::attach_media_context_menu(
                        &resp,
                        &m.primary_file_path,
                        &m.primary_fingerprint,
                        &mut s.selected_media_info,
                        action,
                    );
                }
                Card::Show(v) => {
                    if !v.primary_file_path.is_empty() {
                        crate::media_pages::attach_media_context_menu(
                            &resp,
                            &v.primary_file_path,
                            &v.primary_fingerprint,
                            &mut s.selected_media_info,
                            action,
                        );
                    }
                }
            }
        }
    }
}

pub(crate) fn folder_header(
    ui: &mut Ui,
    state: &mut ShellState,
    segs: &[(String, Option<PathBuf>)],
    folder_count: usize,
    video_count: usize,
    total_bytes: u64,
    all_scope_paths: &[PathBuf],
) -> ShellAction {
    use crate::shell_state::{ThisPcSortField, ThisPcViewMode};
    let mut action = ShellAction::None;
    let w = ui.available_width();
    let pad = 4.;
    ui.horizontal(|ui| {
        ui.add_space(pad);
        let tk = crate::skins::vlc::palette(ui).tokens;
        if segs.len() <= 2 {
            if back_button(ui, crate::tr("Library")) {
                state.selected_folder = None;
                state.open_settings();
                state.settings_section = 5;
            }
            ui.label(RichText::new("›").size(13.).color(tk.fg_a3));
            let folders_btn = ui
                .add(egui::Button::new(RichText::new(crate::tr("Folders")).size(13.).color(crate::skins::vlc::palette(ui).text_secondary)).frame(false))
                .on_hover_cursor(CursorIcon::PointingHand);
            if folders_btn.clicked() {
                state.selected_folder = None;
                state.selected_nav = NavItem::Scans;
            }
            if let Some((label, _)) = segs.get(1) {
                ui.label(RichText::new("›").size(13.).color(tk.fg_a3));
                ui.label(RichText::new(label).size(13.).color(crate::skins::vlc::palette(ui).text_primary));
            }
        } else {
            let (ell_r, ell_resp) = ui.allocate_exact_size(vec2(28., 26.), Sense::click());
            if ell_resp.hovered() {
                ui.painter().rect_filled(ell_r, 4, tk.bg_a1);
            }
            ui.painter().text(
                ell_r.center(),
                Align2::CENTER_CENTER,
                "…",
                fonts::inter_medium(15.),
                if ell_resp.hovered() { tk.fg_1 } else { tk.fg_a2 },
            );
            let ell_resp = ell_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Show parent folders");
            egui::Popup::menu(&ell_resp)
                .frame(
                    egui::Frame::new()
                        .fill(tk.bg_a3)
                        .stroke(Stroke::new(1., tk.divider_bright))
                        .corner_radius(6)
                        .inner_margin(4),
                )
                .show(|ui| {
                    let row = |ui: &mut Ui, icon: &str, label: &str| {
                        let (rr, hit) = ui.allocate_exact_size(vec2(200., 30.), Sense::click());
                        if hit.hovered() {
                            ui.painter().rect_filled(rr, 4, tk.bg_a1);
                        }
                        draw_svg_icon(ui.painter(), rr.left_center() + vec2(14., 0.), 16., tk.fg_a1, icon);
                        ui.painter().text(
                            rr.left_center() + vec2(30., 0.),
                            Align2::LEFT_CENTER,
                            label,
                            fonts::inter_regular(13.),
                            tk.fg_1,
                        );
                        hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
                    };
                    if row(ui, "folder", crate::tr("Folders")) {
                        state.selected_folder = None;
                        state.selected_nav = NavItem::Scans;
                        ui.close();
                    }
                    for (label, path) in &segs[1..segs.len() - 1] {
                        if row(ui, "folder", label) {
                            if let Some(p) = path {
                                action = ShellAction::SelectFolder(p.clone());
                            }
                            ui.close();
                        }
                    }
                });
            ui.label(RichText::new("›").size(13.).color(tk.fg_a3));
            if let Some((current, _)) = segs.last() {
                ui.label(RichText::new(current).size(13.).color(crate::skins::vlc::palette(ui).text_primary));
            }
        }
    });

    let title = segs.last().map(|(l, _)| l.as_str()).unwrap_or("Folder");
    let mut sub_parts = Vec::new();
    if folder_count > 0 {
        sub_parts.push(format!(
            "{folder_count} folder{}",
            if folder_count == 1 { "" } else { "s" }
        ));
    }
    sub_parts.push(format!(
        "{video_count} video{}",
        if video_count == 1 { "" } else { "s" }
    ));
    if total_bytes > 0 {
        sub_parts.push(format_file_size(total_bytes));
    }
    let sub = sub_parts.join("  ·  ");

    let (title_r, _) = ui.allocate_exact_size(vec2(w, 78.), Sense::hover());
    text(
        ui,
        pos2(title_r.left() + pad, title_r.top() + 32.),
        if w >= 800. { w - 590. } else { w - 160. },
        title,
        28.,
        true,
        crate::skins::vlc::palette(ui).text_primary,
    );
    text(
        ui,
        pos2(title_r.left() + pad, title_r.top() + 59.),
        if w >= 800. { w - 590. } else { w - 160. },
        &sub,
        12.5,
        false,
        crate::skins::vlc::palette(ui).text_secondary,
    );

    let add_r = Rect::from_min_size(
        pos2(title_r.right() - pad - 122., title_r.top() + 21.),
        vec2(122., 38.),
    );
    if action_button(ui, add_r, "+  Add folder", false) {
        action = ShellAction::AddFolderPicker;
    }

    let stacked = w < 480. && !all_scope_paths.is_empty();
    let ctrl_r = if w >= 800. {
        Rect::from_min_max(
            pos2(add_r.left() - 450., title_r.top()),
            pos2(add_r.left() - 14., title_r.bottom()),
        )
    } else {
        ui.allocate_exact_size(vec2(w, if stacked { 94. } else { 50. }), Sense::hover())
            .0
    };
    let cy = if stacked {
        ctrl_r.top() + 25.
    } else {
        ctrl_r.center().y
    };
    let mut lx = ctrl_r.left() + pad;
    if !all_scope_paths.is_empty() {
        let play_r = Rect::from_min_size(pos2(lx, cy - 19.), vec2(114., 38.));
        if action_button(ui, play_r, "▶  Play all", true) {
            action = ShellAction::PlayFolder(all_scope_paths.to_vec());
        }
        lx += 126.;

        let shuf_r = Rect::from_center_size(pos2(lx + 14., cy), vec2(32., 32.));
        let shuf_resp = ui
            .interact(shuf_r, Id::unique("vlc_folder_shuffle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Shuffle play");
        crate::icons::paint_asset(
            ui.painter(),
            Rect::from_center_size(shuf_r.center(), vec2(18., 18.)),
            "shuffle",
            if shuf_resp.hovered() { crate::skins::vlc::palette(ui).text_primary } else { crate::skins::vlc::palette(ui).text_secondary },
        );
        if shuf_resp.clicked() {
            action = ShellAction::ShufflePlay(all_scope_paths.to_vec());
        }
        lx += 36.;

        let q_r = Rect::from_center_size(pos2(lx + 14., cy), vec2(32., 32.));
        let q_resp = ui
            .interact(q_r, Id::unique("vlc_folder_queue"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        crate::more::action_help(&q_resp, "Add all to queue");
        crate::icons::paint_asset(
            ui.painter(),
            Rect::from_center_size(q_r.center(), vec2(18., 18.)),
            "queue",
            if q_resp.hovered() { crate::skins::vlc::palette(ui).text_primary } else { crate::skins::vlc::palette(ui).text_secondary },
        );
        if q_resp.clicked() {
            action = ShellAction::EnqueueMedia(all_scope_paths.to_vec());
        }
    }

    let cy = if stacked { ctrl_r.bottom() - 22. } else { cy };
    let is_grid = state.this_pc_view != ThisPcViewMode::Details;
    if let Some(next_grid) = view_toggle_icons(ui, ctrl_r.right() - pad, cy, is_grid) {
        state.this_pc_view = if next_grid {
            ThisPcViewMode::Icons
        } else {
            ThisPcViewMode::Details
        };
        state.library_view = if next_grid {
            crate::view_models::ViewMode::Grid
        } else {
            crate::view_models::ViewMode::List
        };
    }

    let sort_label = match state.this_pc_sort {
        ThisPcSortField::Name => "Name  ▾",
        ThisPcSortField::DateModified => "Date modified  ▾",
        ThisPcSortField::Size => "Size  ▾",
        ThisPcSortField::Duration => "Duration  ▾",
        ThisPcSortField::Type => "Type  ▾",
        ThisPcSortField::Quality => "Quality  ▾",
    };
    let sort_w = ui
        .painter()
        .layout_no_wrap(sort_label.into(), FontId::proportional(13.), crate::skins::vlc::palette(ui).text_secondary)
        .size()
        .x
        + 18.;
    let sort_r = Rect::from_min_size(
        pos2(ctrl_r.right() - pad - 72. - sort_w, cy - 15.),
        vec2(sort_w, 30.),
    );
    let sort_resp = ui
        .interact(sort_r, Id::unique("vlc_folder_sort_btn"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().text(
        sort_r.center(),
        Align2::CENTER_CENTER,
        sort_label,
        FontId::proportional(13.),
        if sort_resp.hovered() { crate::skins::vlc::palette(ui).text_primary } else { crate::skins::vlc::palette(ui).text_secondary },
    );
    egui::Popup::menu(&sort_resp)
        .frame(crate::skins::vlc::components::popup_frame(ui))
        .show(|ui| {
            for (field, name) in [
                (ThisPcSortField::Name, "Name"),
                (ThisPcSortField::DateModified, "Date modified"),
                (ThisPcSortField::Size, "Size"),
                (ThisPcSortField::Duration, "Duration"),
                (ThisPcSortField::Type, "Type"),
                (ThisPcSortField::Quality, "Quality"),
            ] {
                if crate::skins::vlc::components::choice(ui, state.this_pc_sort == field, name).clicked() {
                    state.this_pc_sort = field;
                    ui.close();
                }
            }
        });

    action
}

pub(crate) fn row(ui: &mut Ui, title: &str, sub: &str, label: &str, r: Rect) -> bool {
    let tk = crate::skins::vlc::palette(ui).tokens;
    let width = r.width() - if label.is_empty() { 0. } else { 128. };
    text(
        ui,
        r.left_center() - vec2(0., 9.),
        width,
        title,
        16.,
        true,
        tk.fg_1,
    );
    text(
        ui,
        r.left_center() + vec2(0., 11.),
        width,
        sub,
        13.,
        false,
        tk.fg_a2,
    );
    ui.painter().hline(
        r.x_range(),
        r.bottom(),
        Stroke::new(1., tk.divider_dim),
    );
    !label.is_empty()
        && action_button(
            ui,
            Rect::from_center_size(r.right_center() - vec2(54., 0.), vec2(108., 32.)),
            label,
            false,
        )
}

fn network_or_folders(
    ui: &mut Ui,
    s: &mut ShellState,
    t: &ShellTokens,
    items: &[MediaItem],
    cache: &mut LruTextureCache,
) -> ShellAction {
    let mut action = ShellAction::None;
    let body = ui.max_rect();
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    child.shrink_clip_rect(body);
    if s.selected_nav == NavItem::Servers {
        crate::servers_page::render_servers_page(&mut child, s, t, items, cache, &mut action);
    } else {
        let items = s.dedupe_visible_items(items);
        crate::ui_helpers::slim_vscroll(&mut child, "vlc_folders", |ui| {
            let w = ui.available_width();
            let cols = ((w + 20.) / 340.).ceil().max(1.) as usize;
            let width = (w + 20.) / cols as f32 - 20.;
            let height = (width * 1.2).clamp(320., 420.);
            ui.add_space(8.);
            for start in (0..=s.root_folders.len()).step_by(cols) {
                let (line, _) = ui.allocate_exact_size(vec2(w, height + 16.), Sense::hover());
                for i in start..(start + cols).min(s.root_folders.len() + 1) {
                    let r = Rect::from_min_size(
                        line.min + vec2((i - start) as f32 * (width + 20.), 0.),
                        vec2(width, height),
                    );
                    let response = ui
                        .interact(r, Id::unique(("vlc_root", i)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let edge = if response.hovered() {
                        crate::skins::vlc::palette(ui).accent
                    } else {
                        Color32::from_gray(37)
                    };
                    ui.painter()
                        .rect_stroke(r, 20, Stroke::new(1., edge), StrokeKind::Inside);
                    let p = r.min + vec2(58., 76.);
                    let root = s.root_folders.get(i);
                    let title = root.map_or("Add a folder", |root| {
                        root.path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or_else(|| root.path.to_str().unwrap_or("Folder"))
                    });
                    draw_svg_icon(ui.painter(),p,48.,shell_accent(s),if root.is_none(){"add"}else{"folder-two-tone"});
                    let mut size = 0;
                    let paths: Vec<PathBuf> = items
                        .iter()
                        .filter(|m| {
                            root.is_some_and(|root| Path::new(&m.file_path).starts_with(&root.path))
                                && !m.is_missing
                        })
                        .map(|m| {
                            size += m.size_bytes;
                            PathBuf::from(&m.file_path)
                        })
                        .collect();
                    let count = paths.len();
                    let (sub, label) = if root.is_none() {
                        ("Drop a folder here".into(), "Browse")
                    } else if paths.is_empty() {
                        ("0 videos".into(), "Open")
                    } else {
                        (
                            format!(
                                "{count} video{}, {}",
                                if count == 1 { "" } else { "s" },
                                format_file_size(size)
                            ),
                            "▶ Play",
                        )
                    };
                    let base = r.left_bottom() + vec2(32., -56.);
                    text(
                        ui,
                        base - vec2(0., 82.),
                        width - 54.,
                        title,
                        (width * 0.095).min(33.),
                        true,
                        crate::skins::vlc::palette(ui).text_primary,
                    );
                    text(
                        ui,
                        base - vec2(0., 53.),
                        width - 54.,
                        &sub,
                        13.,
                        false,
                        crate::skins::vlc::palette(ui).text_secondary,
                    );
                    let clicked = action_button(
                        ui,
                        Rect::from_center_size(base + vec2(54., 0.), vec2(108., 48.)),
                        label,
                        false,
                    );
                    if let Some(root) = root {
                        if clicked && count > 0 {
                            action = ShellAction::PlayFolder(paths);
                        } else if clicked || response.clicked() {
                            action = ShellAction::SelectFolder(root.path.clone());
                        }
                        response
                            .on_hover_text(root.path.display().to_string())
                            .context_menu(|ui| {
                                for (label, cmd) in [
                                    ("Rescan", ShellAction::RescanFolder(root.path.clone())),
                                    (
                                        "Exclude subfolders",
                                        ShellAction::ExcludeSubfolderInRoot(root.path.clone()),
                                    ),
                                    (
                                        "Remove folder",
                                        ShellAction::RemoveFolder(root.path.clone()),
                                    ),
                                ] {
                                    if ui.button(label).clicked() {
                                        action = cmd;
                                        ui.close();
                                    }
                                }
                            });
                    } else if clicked || response.clicked() {
                        action = ShellAction::AddFolderPicker;
                    }
                }
            }
        });
    }
    action
}

#[test]
fn vlc_tiles_stay_bounded_on_wide_displays() {
    for w in [640., 1064., 1920., 3440., 5120.] {
        for (limit, cap, gap) in [
            (4, 320., metrics().tile_gap),
            (5, 320., metrics().tile_gap),
            (6, 216., metrics().square_gap),
            (6, 216., 0.),
            (6, 216., 32.),
        ] {
            let cols = column_count(w, 20., limit, gap);
            let width = (w - 40. + gap) / cols as f32 - gap;
            assert!(width > 0. && width <= cap);
        }
    }
    assert_eq!(column_count(1064., 20., 4, metrics().tile_gap), 4);
}

#[test]
fn vlc_settings_retains_rail_and_home_in_light_mode() {
    let ctx = egui::Context::default();
    let mut state = ShellState::new();
    state.settings.skin_id = "vlc".into();
    state.settings.vlc_appearance = "light".into();
    state.settings.vlc_sidebar_collapsed = true;
    state.settings_reduce_motion = true;
    state.open_settings();
    state.settings_section = 7;
    let tokens = ShellTokens::from_skin_id("vlc");
    let icons = crate::icons::IconRegistry::new();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.,720.));
    let pos = pos2(99.,20.);
    for press in [None,Some(true),Some(false)] {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = press {
            events.push(egui::Event::PointerButton {pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()});
        }
        let mut out = ctx.run_ui(egui::RawInput {screen_rect:Some(screen),events,..Default::default()}, |ui| {
            let pal = shell_palette(ui, &state);
            assert!(!pal.is_dark && pal.tokens.fg_1.r() < pal.surface.r());
            let mut action = ShellAction::None;
            let body = Rect::from_min_max(pos2(0.,metrics().bar_height), screen.max);
            let content = rail(ui, body, &mut state, &mut action);
            assert_eq!(content.left(),216.);
            assert_eq!(content.height(),body.height());
            let mut pane = ui.new_child(UiBuilder::new().max_rect(content));
            crate::settings_page::render(&mut pane, &mut state, &tokens, &icons);
            navigation(ui, Rect::from_min_size(Pos2::ZERO, vec2(1280.,metrics().bar_height)), &mut state, &mut action, true);
        });
        out.textures_delta.clear();
        if press == Some(true) {
            for label in ["Home", "General", "Window", "Start in compact mode"] {
                assert!(out.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(t) if t.galley.text() == label)), "missing {label}");
            }
        }
    }
    assert_eq!(state.selected_nav, NavItem::Home);
    assert!(state.settings.vlc_sidebar_collapsed);
}

#[test]
fn vlc_actions_stay_clear_of_platform_controls() {
    for mac in [true, false] {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let width = 960.;
        fonts::install_vlc_fonts(&ctx);
        let target = pos2(if mac { 179. } else { 105. }, 20.);
        for step in 0..4 {
            let mut events = vec![];
            if step >= 1 {
                events.push(egui::Event::PointerMoved(target));
            }
            if step >= 2 {
                events.push(egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Primary,
                    pressed: step == 2,
                    modifiers: Default::default(),
                });
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    navigation(
                        ui,
                        Rect::from_min_size(Pos2::ZERO, vec2(width, metrics().bar_height)),
                        &mut state,
                        &mut ShellAction::None,
                        mac,
                    );
                },
            );
            out.textures_delta.clear();
            assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Mesh(m) if m.calc_bounds().center().distance(target)<2.)));
        }
        assert_eq!(state.active_popup, Some(ActivePopupMenu::File));
    }
}

pub(crate) fn back_button(ui: &mut Ui, label: &str) -> bool {
    let tk = crate::skins::vlc::palette(ui).tokens;
    let font = fonts::inter_regular(14.);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, tk.fg_a1);
    let total_w = (16. + 8. + galley.size().x + 16.).max(64.);
    let (r, resp) = ui.allocate_exact_size(vec2(total_w, 28.), Sense::click());
    let color = if resp.hovered() || resp.has_focus() { tk.accent_main } else { tk.fg_1 };
    draw_svg_icon(
        ui.painter(),
        pos2(r.left() + 14., r.center().y),
        16.,
        color,
        "arrow-left",
    );
    ui.painter().text(
        pos2(r.left() + 28., r.center().y),
        Align2::LEFT_CENTER,
        label,
        fonts::inter_regular(14.),
        color,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub(crate) fn page_back(ui: &mut Ui, label: &str) -> bool {
    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let font = fonts::inter_regular(14.);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    let pill_w = (16. + 8. + galley.size().x + 20.).max(72.);
    let pill = Rect::from_min_size(pos2(slot.left() + 20., slot.center().y - 14.), vec2(pill_w, 28.));
    let mut header = ui.new_child(UiBuilder::new().max_rect(pill));
    back_button(&mut header, label)
}


pub(crate) fn app_icon_sized(ui: &Ui, center: egui::Pos2, size: f32) {
    let icon_id = Id::unique("valor_title_icon");
    let icon = ui.data(|d| d.get_temp::<egui::TextureHandle>(icon_id)).or_else(|| {
        let rgba = image::load_from_memory(include_bytes!("../../../../assets/valor.ico")).ok()?.into_rgba8();
        let img = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
        let tex = ui.ctx().load_texture("valor.ico", img, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(icon_id, tex.clone()));
        Some(tex)
    });
    if let Some(icon) = icon {
        ui.painter().image(icon.id(), Rect::from_center_size(center, vec2(size, size)), Rect::from_min_max(pos2(0.,0.),pos2(1.,1.)), Color32::WHITE);
    }
}

pub(crate) fn app_icon(ui: &Ui, center: egui::Pos2) {
    app_icon_sized(ui, center, 24.);
}

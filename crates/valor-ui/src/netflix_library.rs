use crate::{
    design_tokens::paint_cover_image,
    media_pages::{
        attach_media_context_menu, card_is_remote, paint_tile_media_icons,
        tile_art, tile_placeholder, truncate_text, NETFLIX_RED,
    },
    shell::ShellAction,
    shell_state::{ActivePopupMenu, LibrarySubView, ProgressFilter, ShellState},
    shell_tokens::ShellTokens,
    texture_cache::LruTextureCache,
    view_models::{
        format_duration_compact, FilterPill, LibraryTab, MovieCardViewModel, ResolutionFilter,
        SeriesCardViewModel,
    },
};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Mesh, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::collections::HashMap;
use valor_core::models::PlaybackPosition;

const CRIMSON_FILL: Color32 = Color32::from_rgb(84, 16, 29);
const CRIMSON_STROKE: Color32 = Color32::from_rgb(225, 41, 59);
const MUSIC_ACCENT: Color32 = Color32::from_rgb(236, 24, 41);
const TEXT_MUTED: Color32 = Color32::from_rgb(162, 162, 172);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabContentKey {
    pub fav_only: bool,
    pub tab: LibraryTab,
    pub portrait: bool,
}

impl TabContentKey {
    fn tab_index(self) -> i32 {
        if self.fav_only {
            4
        } else {
            match self.tab {
                LibraryTab::Movies => 0,
                LibraryTab::Series => 1,
                LibraryTab::Videos => 2,
                LibraryTab::Playlists => 3,
            }
        }
    }
}

#[derive(Clone, Copy)]
struct TabAnimState {
    cur: TabContentKey,
    prev: TabContentKey,
    started_at: Option<std::time::Instant>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct LayerMotion {
    pub key: TabContentKey,
    pub opacity: f32,
    pub dx: f32,
    pub reveal_t: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CrossTransition {
    pub outgoing: Option<LayerMotion>,
    pub incoming: LayerMotion,
}

/// Simultaneous cross-dissolve + directional side slide for Netflix Library tab and aspect
/// switches: the old view glides out as the new view glides in simultaneously with zero blank gap.
pub(crate) fn tab_cross_transition(
    ui: &Ui,
    current: TabContentKey,
    reduce_motion: bool,
) -> CrossTransition {
    let id = egui::Id::unique("valor_nf_lib_side_transition");
    if reduce_motion {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id,
                TabAnimState {
                    cur: current,
                    prev: current,
                    started_at: None,
                },
            )
        });
        return CrossTransition {
            outgoing: None,
            incoming: LayerMotion {
                key: current,
                opacity: 1.0,
                dx: 0.0,
                reveal_t: 1.0,
            },
        };
    }

    let now = std::time::Instant::now();
    let mut anim = ui
        .ctx()
        .data(|d| d.get_temp::<TabAnimState>(id))
        .unwrap_or(TabAnimState {
            cur: current,
            prev: current,
            started_at: None,
        });

    if anim.cur != current {
        anim.prev = anim.cur;
        anim.cur = current;
        anim.started_at = Some(now);
        crate::showcase::dismiss_preview(ui.ctx());
    }

    const CROSS_SECS: f64 = 0.44;

    let res = if let Some(started) = anim.started_at {
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        if elapsed < CROSS_SECS {
            let p = (elapsed / CROSS_SECS).clamp(0.0, 1.0) as f32;
            // Slow, soulful horizontal side fade-out and side fade-in without card shrink/reload.
            let eased = 0.5 - 0.5 * (std::f32::consts::PI * p).cos();
            let tab_delta = anim.cur.tab_index() - anim.prev.tab_index();
            let dir = if tab_delta != 0 {
                if tab_delta > 0 { 1.0 } else { -1.0 }
            } else if anim.cur.portrait != anim.prev.portrait {
                if anim.cur.portrait { 1.0 } else { -1.0 }
            } else {
                1.0
            };
            let travel = if tab_delta != 0 { 52.0 } else { 24.0 };
            ui.ctx().request_repaint();
            CrossTransition {
                outgoing: Some(LayerMotion {
                    key: anim.prev,
                    opacity: (1.0 - eased).clamp(0.0, 1.0),
                    dx: -dir * travel * eased,
                    reveal_t: 1.0,
                }),
                incoming: LayerMotion {
                    key: anim.cur,
                    opacity: eased.clamp(0.0, 1.0),
                    dx: dir * travel * (1.0 - eased),
                    reveal_t: 1.0,
                },
            }
        } else {
            anim.started_at = None;
            CrossTransition {
                outgoing: None,
                incoming: LayerMotion {
                    key: anim.cur,
                    opacity: 1.0,
                    dx: 0.0,
                    reveal_t: 1.0,
                },
            }
        }
    } else {
        CrossTransition {
            outgoing: None,
            incoming: LayerMotion {
                key: current,
                opacity: 1.0,
                dx: 0.0,
                reveal_t: 1.0,
            },
        }
    };

    ui.ctx().data_mut(|d| d.insert_temp(id, anim));
    res
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavTabKind {
    Movies,
    Shows,
    Videos,
    Playlists,
    MyList,
}

impl NavTabKind {
    fn from_state(state: &ShellState) -> Self {
        if state.library_subview == LibrarySubView::Favourites {
            Self::MyList
        } else {
            match state.library_tab {
                LibraryTab::Movies => Self::Movies,
                LibraryTab::Series => Self::Shows,
                LibraryTab::Videos => Self::Videos,
                LibraryTab::Playlists => Self::Playlists,
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Movies => "Movies",
            Self::Shows => "Shows",
            Self::Videos => "Videos",
            Self::Playlists => "Playlists",
            Self::MyList => "My List",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Self::Movies => "Movies",
            Self::Shows => "Shows",
            Self::Videos => "Videos",
            Self::Playlists => "Playlists",
            Self::MyList => "My List",
        }
    }
}

/// Subtle crimson-obsidian top wash matching Valor's Netflix History & Network pages,
/// painted inside the browse viewport so detail pages can still drive `showcase_bg`.
#[derive(Debug, Clone, Copy)]
pub struct TabLayerMotion {
    pub tab: i32,
    pub opacity: f32,
    pub dx: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct TabSlideState {
    pub outgoing: Option<TabLayerMotion>,
    pub incoming: TabLayerMotion,
}

#[derive(Clone, Copy)]
struct SharedTabAnim {
    cur: i32,
    prev: i32,
    started_at: Option<std::time::Instant>,
}

/// Slow, soulful horizontal side fade-out / fade-in shared by Library, Music, and Network tabs.
pub fn tab_slide_transition(
    ui: &Ui,
    id: egui::Id,
    tab: i32,
    reduce_motion: bool,
) -> TabSlideState {
    if reduce_motion {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id,
                SharedTabAnim {
                    cur: tab,
                    prev: tab,
                    started_at: None,
                },
            )
        });
        return TabSlideState {
            outgoing: None,
            incoming: TabLayerMotion {
                tab,
                opacity: 1.0,
                dx: 0.0,
            },
        };
    }

    let now = std::time::Instant::now();
    let mut anim = ui
        .ctx()
        .data(|d| d.get_temp::<SharedTabAnim>(id))
        .unwrap_or(SharedTabAnim {
            cur: tab,
            prev: tab,
            started_at: None,
        });

    if anim.cur != tab {
        anim.prev = anim.cur;
        anim.cur = tab;
        anim.started_at = Some(now);
    }

    const CROSS_SECS: f64 = 0.44;
    let res = if let Some(started) = anim.started_at {
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        if elapsed < CROSS_SECS {
            let p = (elapsed / CROSS_SECS).clamp(0.0, 1.0) as f32;
            let eased = 0.5 - 0.5 * (std::f32::consts::PI * p).cos();
            let dir = if anim.cur >= anim.prev { 1.0 } else { -1.0 };
            let travel = 52.0;
            ui.ctx().request_repaint();
            TabSlideState {
                outgoing: Some(TabLayerMotion {
                    tab: anim.prev,
                    opacity: (1.0 - eased).clamp(0.0, 1.0),
                    dx: -dir * travel * eased,
                }),
                incoming: TabLayerMotion {
                    tab: anim.cur,
                    opacity: eased.clamp(0.0, 1.0),
                    dx: dir * travel * (1.0 - eased),
                },
            }
        } else {
            anim.prev = anim.cur;
            anim.started_at = None;
            TabSlideState {
                outgoing: None,
                incoming: TabLayerMotion {
                    tab: anim.cur,
                    opacity: 1.0,
                    dx: 0.0,
                },
            }
        }
    } else {
        TabSlideState {
            outgoing: None,
            incoming: TabLayerMotion {
                tab: anim.cur,
                opacity: 1.0,
                dx: 0.0,
            },
        }
    };

    ui.ctx().data_mut(|d| d.insert_temp(id, anim));
    res
}

pub(crate) fn paint_ambient_wash(_ui: &Ui, _rect: Rect) {
    // Full-bleed diagonal ambient glow is painted edge-to-edge in shell.rs over body_rect.
}

pub(crate) fn has_active_filters(state: &ShellState) -> bool {
    !state.library_search.trim().is_empty()
        || state.library_filter != FilterPill::All
        || state.filter_choice.is_active()
}

fn active_filter_badge_count(state: &ShellState) -> usize {
    let mut n = 0usize;
    let c = &state.filter_choice;
    if state.library_filter != FilterPill::All || c.progress != ProgressFilter::All {
        n += 1;
    }
    if c.resolution != ResolutionFilter::All {
        n += 1;
    }
    if c.hdr_only {
        n += 1;
    }
    if !c.facets.genre.is_empty() {
        n += 1;
    }
    if !c.facets.availability.is_empty() {
        n += 1;
    }
    if !c.facets.runtime.is_empty() {
        n += 1;
    }
    if !c.facets.watchlisted.is_empty() {
        n += 1;
    }
    n
}

fn draw_landscape_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    // Matched 14px height and 1.35px stroke with draw_portrait_icon.
    let grid = Rect::from_center_size(rect.center(), vec2(17.0, 14.0));
    let gap = 2.4;
    let cell_w = (grid.width() - gap) * 0.5;
    let cell_h = (grid.height() - gap) * 0.5;
    for row in 0..2 {
        for col in 0..2 {
            let cell = Rect::from_min_size(
                pos2(
                    grid.left() + col as f32 * (cell_w + gap),
                    grid.top() + row as f32 * (cell_h + gap),
                ),
                vec2(cell_w, cell_h),
            );
            painter.rect_stroke(cell, CornerRadius::same(1), Stroke::new(1.35, color), StrokeKind::Inside);
        }
    }
}

fn draw_portrait_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    // Matched 14px height and 1.35px stroke with draw_landscape_icon.
    let card = Rect::from_center_size(rect.center(), vec2(10.5, 14.0));
    painter.rect_stroke(card, CornerRadius::same(2), Stroke::new(1.35, color), StrokeKind::Inside);
}

fn render_underline_tabs_in_rect(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    bar_rect: Rect,
    left_bound: f32,
    right_bound: f32,
) {
    let active_kind = NavTabKind::from_state(state);
    let tabs = [
        NavTabKind::Movies,
        NavTabKind::Shows,
        NavTabKind::Videos,
        NavTabKind::Playlists,
        NavTabKind::MyList,
    ];
    let avail = (right_bound - left_bound).max(160.0);
    let slot = (avail / tabs.len() as f32).clamp(56.0, 98.0);
    let total_w = slot * tabs.len() as f32;
    let max_first = (right_bound - total_w).max(left_bound);
    let first = (bar_rect.center().x - total_w * 0.5).clamp(left_bound, max_first);
    let font = FontId::proportional(if slot < 74.0 { 12.5 } else { 14.0 });

    let mut active_key = None;
    let mut active_rect = None;

    for (i, tab) in tabs.into_iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(first + i as f32 * slot, bar_rect.top()),
            vec2(slot, bar_rect.height()),
        );
        let resp = ui
            .interact(r, ui.scope_id().with(("nf_lib_pill_tab", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let selected = active_kind == tab;
        let col = if selected || resp.hovered() {
            tokens.text_primary
        } else {
            tokens.text_secondary
        };
        let label = truncate_text(ui, tab.label(), font.clone(), (r.width() - 8.0).max(16.0));
        let label_galley_rect = ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            col,
        );
        if selected {
            active_key = Some(i);
            active_rect = Some(Rect::from_center_size(
                pos2(r.center().x, bar_rect.bottom() - 1.5),
                vec2((label_galley_rect.width() + 14.0).min(slot - 4.0), 3.0),
            ));
        }
        if resp.clicked() {
            state.selected_series = None;
            state.selected_series_season = None;
            ui.ctx()
                .data_mut(|d| d.remove::<String>(egui::Id::unique("library_movie")));
            match tab {
                NavTabKind::MyList => {
                    state.library_subview = LibrarySubView::Favourites;
                }
                NavTabKind::Movies => {
                    state.library_subview = LibrarySubView::Category;
                    state.library_tab = LibraryTab::Movies;
                    state.library_tab_user_picked = true;
                }
                NavTabKind::Shows => {
                    state.library_subview = LibrarySubView::Category;
                    state.library_tab = LibraryTab::Series;
                    state.library_tab_user_picked = true;
                }
                NavTabKind::Videos => {
                    state.library_subview = LibrarySubView::Category;
                    state.library_tab = LibraryTab::Videos;
                    state.library_tab_user_picked = true;
                }
                NavTabKind::Playlists => {
                    state.library_subview = LibrarySubView::Category;
                    state.library_tab = LibraryTab::Playlists;
                    state.library_tab_user_picked = true;
                }
            }
        }
    }

    if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
        ui,
        egui::Id::unique("valor_netflix_lib_tabs_glide"),
        active_key,
        active_rect,
        state.settings_reduce_motion,
    ) {
        ui.painter()
            .rect_filled(glide_r, CornerRadius::same(2), MUSIC_ACCENT);
    }
}

fn render_right_toolbar(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
    show_aspect_toggle: bool,
) {
    ui.spacing_mut().item_spacing.x = 6.0;

    // Music-style icon-only Landscape (16:9) vs Portrait (2:3) form buttons
    if show_aspect_toggle {
        for (portrait_mode, tip) in [
            (false, "Landscape cards (16:9)"),
            (true, "Portrait posters (2:3)"),
        ] {
            let (seg, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
            let resp = resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip);
            let active = state.series_tiles == portrait_mode;
            if active {
                ui.painter()
                    .rect_filled(seg, CornerRadius::same(8), tokens.selected_fill);
            } else if resp.hovered() {
                ui.painter().rect_filled(
                    seg,
                    CornerRadius::same(8),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                );
            }
            let icon_col = if active {
                MUSIC_ACCENT
            } else if resp.hovered() {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            if portrait_mode {
                draw_portrait_icon(ui.painter(), seg, icon_col);
            } else {
                draw_landscape_icon(ui.painter(), seg, icon_col);
            }
            if resp.clicked() {
                state.series_tiles = portrait_mode;
            }
        }
    }

    // Stream icon button (borderless Music style)
    let (stream_rect, _) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::hover());
    if ui.rect_contains_pointer(stream_rect) {
        ui.painter().rect_filled(
            stream_rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );
    }
    if crate::shell::stream_button(ui, stream_rect, tokens) {
        *action = ShellAction::OpenNetworkStreamDialog;
    }

    // Filters popover icon button (Music active tile style)
    let popup = ActivePopupMenu::Filter;
    let (filter_rect, filter_resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
    let filter_resp = filter_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Filters and sorting");
    let badge_cnt = active_filter_badge_count(state);
    let filter_active = badge_cnt > 0 || state.active_popup == Some(popup);
    if filter_active {
        ui.painter()
            .rect_filled(filter_rect, CornerRadius::same(8), tokens.selected_fill);
    } else if filter_resp.hovered() {
        ui.painter().rect_filled(
            filter_rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );
    }
    let filter_icon_col = if filter_active {
        MUSIC_ACCENT
    } else if filter_resp.hovered() {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    crate::icons::paint_asset(
        ui.painter(),
        filter_rect.shrink2(vec2(8.0, 6.0)),
        "sliders",
        filter_icon_col,
    );
    if badge_cnt > 0 {
        let dot = pos2(filter_rect.right() - 3.0, filter_rect.top() + 3.0);
        ui.painter().circle_filled(dot, 7.0, MUSIC_ACCENT);
        ui.painter().text(
            dot,
            Align2::CENTER_CENTER,
            badge_cnt.to_string(),
            FontId::proportional(9.0),
            Color32::WHITE,
        );
    }
    if filter_resp.clicked() {
        state.titlebar_popup_anchor = Pos2::new(filter_rect.left(), filter_rect.bottom() + 6.0);
        state.toggle_popup(popup);
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique("valor_popup_opened_this_frame"), true));
    }
}

pub(crate) fn render_header(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    right_pad: f32,
    item_count: usize,
    action: &mut ShellAction,
) {
    let avail_w = (ui.available_width() - right_pad).max(260.0);
    let active_kind = NavTabKind::from_state(state);
    let show_aspect_toggle = !matches!(active_kind, NavTabKind::Playlists | NavTabKind::Videos);
    let is_filtered = has_active_filters(state);
    let count_text = match active_kind {
        _ if is_filtered => format!("{item_count} matching"),
        _ => format!("{item_count} title{}", if item_count == 1 { "" } else { "s" }),
    };

    let wide = avail_w >= 860.0;
    ui.allocate_ui_with_layout(Vec2::new(avail_w, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(avail_w);
        if wide {
            let (row_rect, _) = ui.allocate_exact_size(vec2(avail_w, 44.0), Sense::hover());
            ui.painter().hline(
                row_rect.x_range(),
                row_rect.bottom(),
                Stroke::new(1.0, tokens.divider),
            );
            let count_rect = if active_kind == NavTabKind::Playlists {
                Rect::from_center_size(row_rect.left_center(), Vec2::ZERO)
            } else {
                let title_rect = ui.painter().text(
                    row_rect.left_center(),
                    Align2::LEFT_CENTER,
                    active_kind.heading(),
                    FontId::proportional(28.0),
                    tokens.text_primary,
                );
                ui.painter().text(
                    pos2(title_rect.right() + 12.0, row_rect.center().y + 2.0),
                    Align2::LEFT_CENTER,
                    &count_text,
                    FontId::proportional(13.0),
                    tokens.text_secondary,
                )
            };

            let right_w = if show_aspect_toggle { 146.0 } else { 70.0 } + 8.0;
            let right_rect = Rect::from_min_max(
                pos2((row_rect.right() - right_w).max(count_rect.right() + 20.0), row_rect.top()),
                row_rect.max - vec2(0.0, 2.0),
            );
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            right_ui.horizontal(|ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    render_right_toolbar(ui, state, tokens, action, show_aspect_toggle);
                });
            });

            let left_bound = count_rect.right() + 16.0;
            let right_bound = right_rect.left() - 12.0;
            if right_bound > left_bound + 160.0 {
                render_underline_tabs_in_rect(ui, state, tokens, row_rect, left_bound, right_bound);
            }
        } else {
            let (top_rect, _) = ui.allocate_exact_size(vec2(avail_w, 40.0), Sense::hover());
            if active_kind != NavTabKind::Playlists {
                let title_rect = ui.painter().text(
                    top_rect.left_center(),
                    Align2::LEFT_CENTER,
                    active_kind.heading(),
                    FontId::proportional(24.0),
                    tokens.text_primary,
                );
                ui.painter().text(
                    pos2(title_rect.right() + 10.0, top_rect.center().y + 2.0),
                    Align2::LEFT_CENTER,
                    &count_text,
                    FontId::proportional(12.5),
                    tokens.text_secondary,
                );
            }
            let right_w = if show_aspect_toggle { 154.0 } else { 74.0 } + 8.0;
            let right_rect = Rect::from_min_max(
                pos2((top_rect.right() - right_w).max(top_rect.left() + 100.0), top_rect.top()),
                top_rect.max,
            );
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            right_ui.horizontal(|ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    render_right_toolbar(ui, state, tokens, action, show_aspect_toggle);
                });
            });

            let (tabs_rect, _) = ui.allocate_exact_size(vec2(avail_w, 38.0), Sense::hover());
            ui.painter().hline(
                tabs_rect.x_range(),
                tabs_rect.bottom(),
                Stroke::new(1.0, tokens.divider),
            );
            render_underline_tabs_in_rect(
                ui,
                state,
                tokens,
                tabs_rect,
                tabs_rect.left(),
                tabs_rect.right(),
            );
        }
        ui.add_space(16.0);
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_netflix_movie_card(
    ui: &mut Ui,
    card_rect: Rect,
    art_h: f32,
    portrait: bool,
    show_caption: bool,
    movie: &MovieCardViewModel,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let art_rect = Rect::from_min_size(card_rect.min, vec2(card_rect.width(), art_h));
    let response = ui
        .interact(
            art_rect,
            ui.scope_id().with(("nf_lib_movie", &movie.primary_fingerprint)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);

    let item_opt = state
        .library_cache
        .path_index
        .get(&movie.primary_file_path)
        .and_then(|&idx| state.library_cache.active_items.get(idx))
        .cloned();
    if let Some(m) = item_opt.as_ref() {
        if !m.is_missing {
            attach_media_context_menu(
                &response,
                &m.file_path,
                &m.fingerprint,
                &mut state.selected_media_info,
                action,
            );
        }
        if ui.is_enabled() && crate::showcase::candidate(ui, &response) && !m.is_missing {
            let mut preview_item = m.clone();
            preview_item.duration = movie.duration_secs;
            crate::showcase::tile(
                ui,
                state,
                crate::showcase::Entry::new(
                    &preview_item,
                    m.series_id.as_deref(),
                    &movie.display_title,
                    movie.resume_pos_secs.unwrap_or(0.0),
                ),
                art_rect,
                &response,
            );
        }
    }

    let hover_t = ui.ctx().animate_bool_with_time(
        response.id.with("lift"),
        response.hovered(),
        if state.settings_reduce_motion { 0.0 } else { 0.09 },
    );
    let visual = crate::motion::reveal(ui, art_rect.expand(2.5 * hover_t));
    let rad = CornerRadius::same(10);
    let details = state.tmdb_library_details.get(&movie.primary_fingerprint);

    let art_path = details
        .and_then(|i| {
            if portrait {
                i.poster_path.clone().or_else(|| i.backdrop_path.clone())
            } else {
                i.backdrop_path.clone().or_else(|| i.poster_path.clone())
            }
        });
    let (tex, pending) = tile_art(ui, textures, art_path.as_ref(), [movie.primary_fingerprint.as_str()]);

    ui.painter().rect_filled(visual, rad, tokens.card_fill);
    if let Some(t) = tex.as_ref() {
        paint_cover_image(ui, t, visual, rad);
        if !portrait {
            let info = crate::title_art::info(state, &movie.primary_fingerprint, None);
            let logo = crate::title_art::logo(ui.ctx(), state, textures, info);
            let bottom_pad = if movie.progress.is_some_and(|p| p > 0.0) { 10.0 } else { 0.0 };
            crate::title_art::paint(ui.painter(), visual, Some(t), logo.as_ref(), "", bottom_pad);
        }
    } else {
        tile_placeholder(ui, visual, pending, state.settings_reduce_motion);
    }

    // Unboxed minimalist corner icons (no pill boxes or bordered text)
    paint_tile_media_icons(
        ui.painter(),
        pos2(visual.right() - 8.0, visual.top() + 8.0),
        movie.height.unwrap_or(0) >= 2160,
        movie.is_hdr,
        card_is_remote(&movie.primary_file_path),
    );

    // Flush bottom progress bar inside the card edge
    if let Some(p) = movie.progress.filter(|&p| p > 0.0) {
        crate::ui_kit::tile_progress(ui.painter(), visual, 10, p, NETFLIX_RED);
    }

    ui.painter().rect_stroke(
        visual,
        rad,
        Stroke::new(
            1.0,
            if response.hovered() {
                tokens.accent
            } else {
                Color32::from_white_alpha(20)
            },
        ),
        StrokeKind::Inside,
    );

    if show_caption {
        // Clean caption below card
        let title_font = FontId::proportional(13.5);
        let title = truncate_text(ui, &movie.display_title, title_font.clone(), card_rect.width());
        ui.painter().text(
            pos2(card_rect.left(), art_rect.bottom() + 8.0),
            Align2::LEFT_TOP,
            title,
            title_font,
            if response.hovered() {
                Color32::WHITE
            } else {
                tokens.text_primary
            },
        );

        let mut meta_parts = Vec::new();
        if let Some(rem) = movie.resume_pos_secs.filter(|&s| s > 0.0) {
            let left = (movie.duration_secs - rem).max(0.0);
            if left > 0.0 {
                meta_parts.push(format!("{} left", format_duration_compact(left)));
            }
        } else if movie.is_watched {
            meta_parts.push("Watched".into());
        }
        if let Some(y) = details
            .and_then(|i| i.release_year.parse::<u32>().ok())
            .or(movie.year)
            .filter(|&y| y > 0)
        {
            meta_parts.push(y.to_string());
        }
        if movie.duration_secs > 60.0 {
            meta_parts.push(format_duration_compact(movie.duration_secs));
        }
        if !meta_parts.is_empty() {
            let meta_font = FontId::proportional(11.5);
            let meta = truncate_text(
                ui,
                &meta_parts.join(" · "),
                meta_font.clone(),
                card_rect.width(),
            );
            ui.painter().text(
                pos2(card_rect.left(), art_rect.bottom() + 26.0),
                Align2::LEFT_TOP,
                meta,
                meta_font,
                if movie.resume_pos_secs.is_some() {
                    Color32::from_rgb(225, 225, 232)
                } else {
                    TEXT_MUTED
                },
            );
        }

    }
    if response.clicked() {
        if let Some(t) = tex.as_ref() {
            crate::motion::origin(ui.ctx(), visual, Some(t));
        }
        if state.library_tab == LibraryTab::Movies || state.library_subview == LibrarySubView::Favourites {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::unique("library_movie"),
                    movie.primary_fingerprint.clone(),
                );
                d.insert_temp(egui::Id::unique("library_detail_origin"), visual);
            });
        } else {
            *action = ShellAction::PlayMedia(movie.primary_file_path.clone().into());
        }
    }
}

/// Width reserved at the trailing edge, including the caption gap.
pub(crate) fn series_status(p: &egui::Painter, right: egui::Pos2, item: &SeriesCardViewModel) -> f32 {
    if item.episode_count == 0 { return 0.; }
    let (label, ink) = if item.is_completed {
        ("✓ Watched".to_owned(), Color32::from_rgb(122, 224, 157))
    } else {
        (format!("{} left", item.episode_count.saturating_sub(item.watched_count)), Color32::WHITE)
    };
    let text = p.layout_no_wrap(label, FontId::proportional(11.5), ink);
    let width = text.size().x + 16.;
    p.rect_filled(Rect::from_center_size(right - vec2(width/2.,0.), vec2(width,19.)), 10, Color32::from_white_alpha(24));
    p.galley(right - vec2(width-8.,text.size().y/2.), text, ink);
    width + 8.
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_netflix_series_card(
    ui: &mut Ui,
    card_rect: Rect,
    art_h: f32,
    portrait: bool,
    show_caption: bool,
    item: &SeriesCardViewModel,
    positions: &HashMap<String, PlaybackPosition>,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let art_rect = Rect::from_min_size(card_rect.min, vec2(card_rect.width(), art_h));
    let response = ui
        .interact(
            art_rect,
            ui.scope_id().with(("nf_lib_series", &item.series_key)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);

    let ep_opt = item
        .next_episode_item
        .as_ref()
        .or_else(|| item.episodes.first());
    if let Some(ep) = ep_opt {
        if !ep.is_missing {
            attach_media_context_menu(
                &response,
                &ep.file_path,
                &ep.fingerprint,
                &mut state.selected_media_info,
                action,
            );
        }
        if ui.is_enabled()
            && crate::showcase::candidate(ui, &response)
            && !ep.is_missing
            && !crate::view_models::needs_episode_mapping(ep)
        {
            let start = positions
                .get(&ep.fingerprint)
                .filter(|p| !p.completed)
                .map_or(0.0, |p| p.position_secs);
            crate::showcase::tile(
                ui,
                state,
                crate::showcase::Entry::new(ep, Some(&item.series_key), &item.title, start),
                art_rect,
                &response,
            );
        }
    }

    let hover_t = ui.ctx().animate_bool_with_time(
        response.id.with("lift"),
        response.hovered(),
        if state.settings_reduce_motion { 0.0 } else { 0.09 },
    );
    let visual = crate::motion::reveal(ui, art_rect.expand(2.5 * hover_t));
    let rad = CornerRadius::same(10);

    let tmdb_info = state.tmdb_info_for(&item.series_key);
    let art_path = tmdb_info
        .and_then(|i| {
            if portrait {
                i.poster_path.clone().or_else(|| i.backdrop_path.clone())
            } else {
                i.backdrop_path.clone().or_else(|| i.poster_path.clone())
            }
        });
    let (tex, pending) = tile_art(ui, textures, art_path.as_ref(), std::iter::once(item.primary_fingerprint.as_str())
            .chain(item.episodes.iter().map(|e| e.fingerprint.as_str())));

    ui.painter().rect_filled(visual, rad, tokens.card_fill);
    if let Some(t) = tex.as_ref() {
        paint_cover_image(ui, t, visual, rad);
        if !portrait {
            let logo = crate::title_art::logo(ui.ctx(), state, textures, tmdb_info);
            let bottom_pad = if item.progress > 0.0 { 10.0 } else { 0.0 };
            crate::title_art::paint(ui.painter(), visual, Some(t), logo.as_ref(), "", bottom_pad);
        }
    } else {
        tile_placeholder(ui, visual, pending, state.settings_reduce_motion);
    }

    // Top-left status / arrival badge
    let has_new_ep = !state.discovered_media.is_empty()
        && item
            .episodes
            .iter()
            .any(|e| !e.is_missing && state.discovered_media.contains(&e.fingerprint));

    if has_new_ep {
        let tag = Rect::from_min_size(visual.min + vec2(8.0, 8.0), vec2(58.0, 17.0));
        ui.painter()
            .rect_filled(tag, CornerRadius::same(4), Color32::from_rgb(229, 9, 20));
        ui.painter().text(
            tag.center(),
            Align2::CENTER_CENTER,
            "NEW EP",
            FontId::proportional(9.5),
            Color32::WHITE,
        );
    }

    // Unboxed minimalist corner icons (no pill boxes or bordered text)
    paint_tile_media_icons(
        ui.painter(),
        pos2(visual.right() - 8.0, visual.top() + 8.0),
        item.episodes.iter().any(|e| e.height.unwrap_or(0) >= 2160),
        item.episodes.iter().any(|e| e.is_hdr),
        card_is_remote(&item.primary_file_path),
    );

    // Flush bottom progress bar
    if item.progress > 0.0 && !item.is_completed {
        crate::ui_kit::tile_progress(ui.painter(), visual, 10, item.progress, NETFLIX_RED);
    }

    ui.painter().rect_stroke(
        visual,
        rad,
        Stroke::new(
            1.0,
            if response.hovered() {
                tokens.accent
            } else {
                Color32::from_white_alpha(20)
            },
        ),
        StrokeKind::Inside,
    );

    if show_caption {
        // Clean caption below card
        let title_font = FontId::proportional(13.5);
        let title = truncate_text(ui, &item.title, title_font.clone(), card_rect.width());
        ui.painter().text(
            pos2(card_rect.left(), art_rect.bottom() + 8.0),
            Align2::LEFT_TOP,
            title,
            title_font,
            if response.hovered() {
                Color32::WHITE
            } else {
                tokens.text_primary
            },
        );
        let reserve = series_status(ui.painter(), pos2(card_rect.right(), art_rect.bottom()+34.), item);
        let mut sub = format!("{} season{} · {} ep{}", item.season_count,
            if item.season_count == 1 { "" } else { "s" }, item.episode_count,
            if item.episode_count == 1 { "" } else { "s" });
        let meta_font = FontId::proportional(11.5);
        let available = (card_rect.width() - reserve).max(1.);
        if ui.painter().layout_no_wrap(sub.clone(), meta_font.clone(), TEXT_MUTED).size().x > available {
            sub = format!("{}S · {} eps", item.season_count, item.episode_count);
        }
        let sub = truncate_text(ui, &sub, meta_font.clone(), available);
        ui.painter().text(
            pos2(card_rect.left(), art_rect.bottom() + 26.0),
            Align2::LEFT_TOP,
            sub,
            meta_font,
            TEXT_MUTED,
        );

    }
    if response.clicked() {
        if let Some(t) = tex.as_ref() {
            crate::motion::origin(ui.ctx(), visual, Some(t));
        }
        state.selected_series = Some(item.series_key.clone());
        state.selected_series_season = None;
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("library_detail_origin"), visual));
    }
}

fn tech_pill(ui: &mut Ui, label: &str, highlight: bool) {
    let font = FontId::proportional(11.5);
    let fg = if highlight {
        Color32::from_rgb(245, 200, 90)
    } else {
        Color32::from_gray(225)
    };
    let tw = ui.painter().layout_no_wrap(label.into(), font.clone(), fg).size().x;
    let (r, _) = ui.allocate_exact_size(vec2(tw + 16.0, 24.0), Sense::hover());
    ui.painter().rect_filled(
        r,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(18, 18, 24, 210),
    );
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(6),
        Stroke::new(1.0, Color32::from_white_alpha(38)),
        StrokeKind::Inside,
    );
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, fg);
}

fn circle_action_button(
    ui: &mut Ui,
    id: egui::Id,
    icon: &'static str,
    tooltip: &str,
    active: bool,
    tint: Color32,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let bg = if active {
        CRIMSON_FILL
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(64, 64, 74, 230)
    } else {
        Color32::from_rgba_unmultiplied(28, 28, 34, 210)
    };
    ui.painter().circle_filled(r.center(), 19.5, bg);
    ui.painter().circle_stroke(
        r.center(),
        19.5,
        Stroke::new(
            1.0,
            if active {
                CRIMSON_STROKE
            } else {
                Color32::from_white_alpha(65)
            },
        ),
    );
    crate::icons::paint_asset(ui.painter(), r.shrink(10.0), icon, tint);
    let _ = id;
    resp.clicked()
}

pub(crate) fn paint_full_bleed_hero_bg(
    ui: &Ui,
    tex: &egui::TextureHandle,
    _bottom_y: f32,
) {
    let hero_bg = ui
        .ctx()
        .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(egui::Id::unique("movie_hero_bg")));
    let full_bleed_rect = hero_bg
        .map(|(_, r)| r)
        .unwrap_or_else(|| ui.clip_rect());
    let scroll_y = (ui.clip_rect().top() - ui.min_rect().top()).max(0.0);
    let draw_rect = full_bleed_rect.translate(vec2(0.0, -scroll_y));
    let visible = draw_rect.intersect(full_bleed_rect);
    let mut shapes = Vec::new();
    if visible.is_positive() {
        let ts = tex.size_vec2();
        let src_ar = (ts.x / ts.y.max(1.0)).max(0.01);
        let dst_ar = (draw_rect.width() / draw_rect.height().max(1.0)).max(0.01);
        let uv = if src_ar > dst_ar {
            let half = (dst_ar / src_ar) * 0.5;
            Rect::from_min_max(pos2(0.5 - half, 0.0), pos2(0.5 + half, 1.0))
        } else {
            let half = (src_ar / dst_ar) * 0.5;
            Rect::from_min_max(pos2(0.0, 0.5 - half), pos2(1.0, 0.5 + half))
        };
        let vy0 = (visible.top() - draw_rect.top()) / draw_rect.height().max(1.0);
        let vy1 = (visible.bottom() - draw_rect.top()) / draw_rect.height().max(1.0);
        let uv_vis = Rect::from_min_max(
            pos2(uv.left(), egui::lerp(uv.top()..=uv.bottom(), vy0)),
            pos2(uv.right(), egui::lerp(uv.top()..=uv.bottom(), vy1)),
        );
        let mut img_mesh = Mesh::with_texture(tex.id());
        img_mesh.add_rect_with_uv(visible, uv_vis, Color32::WHITE);
        shapes.push(egui::Shape::mesh(img_mesh));
        push_hero_scrim_shapes(&mut shapes, draw_rect, full_bleed_rect);
    }
    if let Some((slot, _)) = hero_bg {
        ui.ctx()
            .layer_painter(ui.layer_id())
            .set(slot, egui::Shape::Vec(shapes));
    } else if !shapes.is_empty() {
        let p = ui.painter().with_clip_rect(full_bleed_rect);
        p.add(egui::Shape::Vec(shapes));
    }
}

fn push_hero_scrim_shapes(shapes: &mut Vec<egui::Shape>, rect: Rect, clip: Rect) {
    let edge = Color32::from_rgb(8, 8, 12);
    let y_top = rect.top().max(clip.top());
    let y_bot = rect.bottom().min(clip.bottom());
    if y_bot <= y_top {
        return;
    }
    let mut h_mesh = Mesh::default();
    let h_stops = [
        (0.00_f32, 235_u8),
        (0.16, 198),
        (0.40, 118),
        (0.68, 28),
        (0.88, 12),
        (1.00, 140),
    ];
    for (u, a) in h_stops {
        let x = rect.left() + rect.width() * u;
        let c = Color32::from_rgba_unmultiplied(edge.r(), edge.g(), edge.b(), a);
        let base = h_mesh.vertices.len() as u32;
        h_mesh.colored_vertex(pos2(x, y_top), c);
        h_mesh.colored_vertex(pos2(x, y_bot), c);
        if base >= 2 {
            h_mesh.add_triangle(base - 2, base - 1, base + 1);
            h_mesh.add_triangle(base - 2, base + 1, base);
        }
    }
    shapes.push(egui::Shape::mesh(h_mesh));

    let mut v_mesh = Mesh::default();
    // Gradually dilutes the full-height backdrop behind title, episodes, and actors into deep shadow.
    let v_stops = [
        (0.00_f32, 68_u8),
        (0.18, 28),
        (0.36, 78),
        (0.52, 148),
        (0.68, 202),
        (0.84, 234),
        (1.00, 248),
    ];
    for (v, a) in v_stops {
        let y = (rect.top() + rect.height() * v).clamp(clip.top(), clip.bottom());
        let c = Color32::from_rgba_unmultiplied(edge.r(), edge.g(), edge.b(), a);
        let base = v_mesh.vertices.len() as u32;
        v_mesh.colored_vertex(pos2(rect.left(), y), c);
        v_mesh.colored_vertex(pos2(rect.right(), y), c);
        if base >= 2 {
            v_mesh.add_triangle(base - 2, base - 1, base + 1);
            v_mesh.add_triangle(base - 2, base + 1, base);
        }
    }
    shapes.push(egui::Shape::mesh(v_mesh));
}

pub(crate) fn render_netflix_cast_strip(
    ui: &mut Ui,
    textures: &mut LruTextureCache,
    info: &crate::shell_state::TmdbSeriesInfo,
) {
    if info.cast.is_empty() {
        return;
    }
    let avail_w = ui.available_width().max(260.0);
    let gap = 12.0_f32;
    let target_w = 132.0_f32;
    let visible_cols = ((avail_w + gap) / (target_w + gap)).round().clamp(3.0, 14.0);
    let card_w = ((avail_w - gap * (visible_cols - 1.0)) / visible_cols).clamp(96.0, 196.0);
    let card_h = (card_w * 1.34).round();

    ui.add_space(18.0);
    ui.label(
        RichText::new("Actors")
            .size(17.5)
            .strong()
            .color(Color32::WHITE),
    );
    ui.add_space(12.0);
    egui::ScrollArea::horizontal()
        .id_salt(("nf_cast", info.tmdb_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for person in &info.cast {
                    ui.vertical(|ui| {
                        ui.set_width(card_w);
                        let (r, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
                        if ui.is_rect_visible(r) {
                            let path = person
                                .photo_path
                                .clone()
                                .filter(|p| p.is_file())
                                .or_else(|| crate::media_pages::still(ui, person.profile_url.as_deref()));
                            let rad = CornerRadius::same(10);
                            if let Some(tex) = path.as_ref().and_then(|p| {
                                textures.get_or_request(ui.ctx(), &p.to_string_lossy(), Some(p))
                            }) {
                                paint_cover_image(ui, tex, r, rad);
                            } else {
                                ui.painter().rect_filled(r, rad, Color32::from_rgb(28, 28, 34));
                                let initials: String = person
                                    .name
                                    .split_whitespace()
                                    .filter_map(|n| n.chars().next())
                                    .take(2)
                                    .collect();
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    initials,
                                    FontId::proportional((card_w * 0.22).clamp(18.0, 28.0)),
                                    Color32::from_gray(200),
                                );
                            }
                            // Subtle bottom scrim inside portrait card (matches Spartacus actor tile look).
                            let mut scrim = Mesh::default();
                            let top_y = r.top() + r.height() * 0.66;
                            let clear = Color32::TRANSPARENT;
                            let dark = Color32::from_rgba_unmultiplied(8, 8, 12, 165);
                            scrim.colored_vertex(pos2(r.left(), top_y), clear);
                            scrim.colored_vertex(pos2(r.right(), top_y), clear);
                            scrim.colored_vertex(pos2(r.right(), r.bottom()), dark);
                            scrim.colored_vertex(pos2(r.left(), r.bottom()), dark);
                            scrim.add_triangle(0, 1, 2);
                            scrim.add_triangle(0, 2, 3);
                            ui.painter().with_clip_rect(r).add(scrim);
                            ui.painter().rect_stroke(
                                r,
                                rad,
                                Stroke::new(
                                    if resp.hovered() { 1.5 } else { 1.0 },
                                    Color32::from_white_alpha(if resp.hovered() { 95 } else { 24 }),
                                ),
                                StrokeKind::Inside,
                            );
                        }
                        ui.add_space(6.0);
                        let name_size = (card_w * 0.095).clamp(12.0, 13.5);
                        let role_size = (card_w * 0.084).clamp(10.5, 12.0);
                        let name = truncate_text(ui, &person.name, FontId::proportional(name_size), card_w);
                        ui.label(RichText::new(name).size(name_size).strong().color(Color32::from_gray(238)));
                        if !person.role.trim().is_empty() {
                            let role = truncate_text(ui, &person.role, FontId::proportional(role_size), card_w);
                            ui.label(RichText::new(role).size(role_size).color(TEXT_MUTED));
                        }
                    });
                }
            });
        });
}

pub mod details;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_state::TmdbSeriesInfo;
    use chrono::Utc;
    use egui::{Event, PointerButton, RawInput};
    use std::collections::HashMap;
    use valor_core::models::MediaItem;

    #[test]
    fn playlist_back_sits_above_the_name_and_returns_to_grid() {
        for width in [520., 1140.] {
            let ctx = egui::Context::default();
            let tokens = ShellTokens::from_skin_id("netflix");
            let mut state = ShellState::new();
            state.library_tab = LibraryTab::Playlists;
            state.library_subview = LibrarySubView::Category;
            state.selected_playlist_id = Some("test".into());
            state.selected_nav = crate::shell_state::NavItem::Library;
            state.playlists.push(valor_core::models::Collection {
                id: "test".into(), name: "Weekend".into(), collection_type: "playlist".into(),
                item_ids: vec![], current_index: 0, last_played_at: None, is_pinned: false,
            });
            let mut textures = LruTextureCache::new();
            let mut pos = Pos2::ZERO;
            for pressed in [None, Some(true), Some(false)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 480.))),
                    ..Default::default()
                };
                input.events.push(egui::Event::PointerMoved(pos));
                if let Some(pressed) = pressed {
                    input.events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(input, |ui| {
                    render_header(ui, &mut state, &tokens, 20., 1, &mut ShellAction::None);
                    crate::playlists_tab::render_playlists_view(ui, &mut state, &[], &tokens,
                        &mut textures, &mut ShellAction::None);
                });
                out.textures_delta.clear();
                assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if matches!(t.galley.text(), "1 playlist" | "PLAYLIST"))));
                if pressed.is_none() {
                    let label = |name: &str| out.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == name && t.pos.y > 85. =>
                            Some(Rect::from_min_size(t.pos, t.galley.size())),
                        _ => None,
                    }).unwrap();
                    let back = label("Playlists");
                    let name = label("Weekend");
                    assert!(back.bottom() < name.top() && (back.left() - name.left()).abs() < 32.);
                    pos = back.center();
                }
            }
            assert!(state.selected_playlist_id.is_none());
            assert_eq!(state.library_tab, LibraryTab::Playlists);
        }
    }

    fn sample_movie(id: &str, title: &str, height: u32, hdr: bool) -> MediaItem {
        let now = Utc::now();
        MediaItem {
            peer_metadata: None,
            id: id.into(),
            file_path: format!("F:/Movies/{title}.2024.mkv"),
            title: title.into(),
            size_bytes: 18_400_000_000,
            duration: 9_960.0,
            width: Some(3840),
            height: Some(height),
            video_codec: Some("hevc".into()),
            audio_codec: Some("eac3".into()),
            is_hdr: hdr,
            fingerprint: format!("fp_{id}"),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn detail_more_menu_supports_series_local_and_remote_movies() {
        for (series, remote) in [(true, false), (false, false), (false, true)] {
            let ctx = egui::Context::default();
            let mut movie = sample_movie("menu", "Test", 1080, false);
            movie.file_path = if remote { "https://example.org/movie.mkv".into() }
                else { std::env::temp_dir().join("movie.mkv").to_string_lossy().into_owned() };
            let frame = |click: Option<(Pos2, bool)>| {
                let mut action = ShellAction::None;
                let events = click.map(|(pos, pressed)| vec![Event::PointerMoved(pos),
                    Event::PointerButton { pos, pressed, button: PointerButton::Primary,
                        modifiers: Default::default() }]).unwrap_or_default();
                let mut out = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
                    crate::media_pages::detail_menu(ui, "menu", (!series).then_some((&movie, false)),
                        &mut None, &mut action);
                });
                out.textures_delta.clear();
                let labels = out.shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos + t.galley.size()/2.)),
                    _ => None,
                }).collect::<HashMap<_, _>>();
                (action, labels)
            };
            frame(None);
            for down in [true, false] { frame(Some((pos2(20., 20.), down))); }
            frame(None);
            let (_, labels) = frame(None);
            assert!(labels.contains_key("Fix match…"), "{labels:?}");
            assert_eq!(labels.contains_key("File info"), !series);
            assert_eq!(labels.keys().any(|s| s.starts_with("Show in ")), !series && !remote);
            let at = labels[if series { "Fix match…" } else { "Mark as watched" }];
            frame(Some((at, true)));
            let (action, _) = frame(Some((at, false)));
            assert_eq!(action, if series { ShellAction::ChangeTmdb("menu".into()) }
                else { ShellAction::MarkMovieWatched { fingerprint: "menu".into(), watched: true, duration: movie.duration } });
        }
    }

    #[test]
    fn netflix_library_supports_landscape_portrait_toggle_and_my_list() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.selected_nav = crate::shell_state::NavItem::Library;
        state.library_subview = LibrarySubView::Category;
        state.library_tab = LibraryTab::Movies;
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut textures = LruTextureCache::new();
        let positions = HashMap::new();
        let items = vec![
            sample_movie("m1", "Astral Drift", 2160, true),
            sample_movie("m2", "Meridian Zero", 1080, false),
        ];
        state.favourites.insert("fp_m1".into());

        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0));
        let mut run = |state: &mut ShellState, events: Vec<Event>| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::media_pages::render_library(
                        ui,
                        state,
                        &items,
                        &positions,
                        &tokens,
                        &mut textures,
                    );
                },
            );
            out.textures_delta.clear();
            out.shapes
        };

        // Default is Landscape (series_tiles == false)
        assert!(!state.series_tiles);
        let shapes = run(&mut state, vec![]);

        // Click "My List" pill tab
        let my_list_pos = shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "My List" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("My List tab should render");
        run(
            &mut state,
            vec![
                Event::PointerMoved(my_list_pos),
                Event::PointerButton {
                    pos: my_list_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        run(
            &mut state,
            vec![
                Event::PointerMoved(my_list_pos),
                Event::PointerButton {
                    pos: my_list_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert_eq!(state.library_subview, LibrarySubView::Favourites);

        // Toggle Portrait mode and verify both Landscape and Portrait render cleanly
        state.series_tiles = true;
        let portrait_shapes = run(&mut state, vec![]);
        assert!(portrait_shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Astral Drift"))));
    }

    #[test]
    fn netflix_series_scroll_is_modal_and_escape_returns_to_home() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let mut textures = LruTextureCache::new();
        let mut ep = sample_movie("e1", "Orbit", 1080, false);
        ep.series_id = Some("Orbit".into());
        ep.season_number = Some(1);
        ep.episode_number = Some(1);
        let positions = HashMap::new();
        state.ensure_library_models(&[ep], &positions);
        let key = state.library_cache.series[0].series_key.clone();
        let mut info = TmdbSeriesInfo::default();
        info.season_episode_counts.insert(1, 15);
        info.episode_titles.insert((1,1), "Launch".into());
        state.tmdb_series_cache.insert(key.clone(), info);
        state.netflix_detail = Some(details::Selection::new("", Some(&key), Some(1)));
        let mut moved = false;
        let mut first_y = None;
        for frame in 0..9 {
            let mut events = vec![Event::PointerMoved(pos2(510., 620.))];
            if frame == 3 {
                events.push(Event::MouseWheel {
                    phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown,
                    unit: egui::MouseWheelUnit::Point, delta: vec2(0.,-120.), modifiers: Default::default()
                });
            }
            if frame == 8 {
                events.push(Event::Key { key: egui::Key::Escape, physical_key: None,
                    pressed: true, repeat: false, modifiers: Default::default() });
            }
            let mut out = ctx.run_ui(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 940.))),
                time: Some(frame as f64 * 0.1), events, ..Default::default()
            }, |ui| {
                let background = egui::ScrollArea::vertical().show(ui, |ui| ui.add_space(3000.));
                assert_eq!(background.state.clamped_offset().y, 0.);
                details::show(ui.ctx(), &mut state, &positions, &mut textures);
            });
            out.textures_delta.clear();
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    if t.galley.text() == "Launch" && frame >= 2 {
                        moved |= t.pos.y < *first_y.get_or_insert(t.pos.y) - 20.;
                    }
                }
            }
        }
        assert!(moved, "episode list should scroll inside the modal");
        assert!(state.netflix_detail.is_none());
        assert_eq!(state.selected_nav, crate::shell_state::NavItem::Home);
    }

    #[test]
    fn netflix_movie_modal_renders_hero_and_tabs() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut textures = LruTextureCache::new();
        let movie = sample_movie("m1", "Astral Drift", 2160, true);
        let movie2 = sample_movie("m2", "Solaris Echo", 1080, false);
        state.tmdb_library_details.insert(
            movie.fingerprint.clone(),
            TmdbSeriesInfo {
                name: "Astral Drift".into(),
                overview: "A stranded research crew navigates an uncharted gravity anomaly.".into(),
                release_year: "2024".into(),
                directors: vec!["Marcus Vance".into()],
                genres: vec!["Sci-Fi".into()],
                vote_average: 8.5,
                ..Default::default()
            },
        );
        state.tmdb_library_details.insert(
            movie2.fingerprint.clone(),
            TmdbSeriesInfo {
                name: "Solaris Echo".into(),
                genres: vec!["Sci-Fi".into()],
                ..Default::default()
            },
        );
        let items = vec![movie.clone(), movie2];
        let positions = HashMap::new();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("library_movie"), movie.fingerprint.clone()));

        state.selected_nav = crate::shell_state::NavItem::Library;
        let mut render = || ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                ..Default::default()
            },
            |ui| {
                crate::media_pages::render_library(
                    ui,
                    &mut state,
                    &items,
                    &positions,
                    &tokens,
                    &mut textures,
                );
                details::show(ui.ctx(), &mut state, &positions, &mut textures);
            },
        );
        render().textures_delta.clear();
        let mut out = render();
        out.textures_delta.clear();

        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "Astral Drift"));
        assert!(texts.iter().any(|t| t == "4K UHD"));
        assert!(texts.iter().any(|t| t == "HDR"));
        assert!(texts.iter().any(|t| t == "More Like This"));
        let play_rect = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("Play") => {
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .expect("Play button label should render");
        assert!(
            play_rect.bottom() < ctx.content_rect().bottom(),
            "Play button must not clip at hero bottom: {play_rect:?}"
        );
    }

    #[test]
    fn netflix_tab_cross_transition_slides_both_layers_simultaneously() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 600.0));
        let movies = TabContentKey {
            fav_only: false,
            tab: LibraryTab::Movies,
            portrait: false,
        };
        let shows = TabContentKey {
            fav_only: false,
            tab: LibraryTab::Series,
            portrait: false,
        };
        let frame = |key: TabContentKey| {
            let mut res = None;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    res = Some(tab_cross_transition(ui, key, false));
                },
            );
            out.textures_delta.clear();
            res.unwrap()
        };

        let f0 = frame(movies);
        assert!(f0.outgoing.is_none());
        assert_eq!(f0.incoming.key, movies);
        assert_eq!(f0.incoming.dx, 0.0);
        assert_eq!(f0.incoming.opacity, 1.0);

        let f1 = frame(shows);
        let out = f1.outgoing.expect("outgoing layer should crossfade simultaneously");
        assert_eq!(out.key, movies);
        assert!(out.dx <= 0.0);
        assert_eq!(f1.incoming.key, shows);
        assert!(f1.incoming.dx >= 0.0);

        std::thread::sleep(std::time::Duration::from_millis(470));
        let f2 = frame(shows);
        assert!(f2.outgoing.is_none());
        assert_eq!(f2.incoming.key, shows);
        assert_eq!(f2.incoming.dx, 0.0);
        assert_eq!(f2.incoming.opacity, 1.0);
    }

    #[test]
    fn partly_watched_series_hover_shows_episode_and_remaining_time_and_respects_scroll_cooldown() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let mut textures = LruTextureCache::new();
        let mut ep1 = sample_movie("s1e1", "Secret Service", 1080, false);
        ep1.series_id = Some("Secret Service".into());
        ep1.season_number = Some(1);
        ep1.episode_number = Some(1);
        ep1.duration = 2700.;
        let mut ep2 = sample_movie("s1e2", "Secret Service", 1080, false);
        ep2.series_id = Some("Secret Service".into());
        ep2.season_number = Some(1);
        ep2.episode_number = Some(2);
        ep2.duration = 2700.;
        let mut positions = HashMap::new();
        positions.insert(
            ep1.fingerprint.clone(),
            PlaybackPosition {
                fingerprint: ep1.fingerprint.clone(),
                position_secs: 2700.,
                duration_secs: 2700.,
                completed: true,
                updated_at: chrono::Utc::now(),
            },
        );
        positions.insert(
            ep2.fingerprint.clone(),
            PlaybackPosition {
                fingerprint: ep2.fingerprint.clone(),
                position_secs: 900.,
                duration_secs: 2700.,
                completed: false,
                updated_at: chrono::Utc::now(),
            },
        );
        state.ensure_library_models(&[ep1, ep2.clone()], &positions);
        let key = state.library_cache.series[0].series_key.clone();
        let mut info = TmdbSeriesInfo::default();
        info.episode_titles.insert((1, 2), "The Mole".into());
        state.tmdb_series_cache.insert(key.clone(), info);

        let tile_rect = Rect::from_min_size(pos2(80., 120.), vec2(220., 124.));
        // Simulate recent scroll at t=1.0; hover at t=1.05 should be suppressed, hover at t=1.5 should open.
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("nf_last_scroll_at"), 1.0_f64));
        let mut run_frame = |t: f64| {
            let mut action = ShellAction::None;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                    time: Some(t),
                    events: vec![Event::PointerMoved(tile_rect.center())],
                    ..Default::default()
                },
                |ui| {
                    let resp = ui.interact(tile_rect, egui::Id::unique("ss_tile"), egui::Sense::click());
                    crate::showcase::tile(
                        ui,
                        &state,
                        crate::showcase::Entry::new(&ep2, Some(&key), "Secret Service", 900.),
                        tile_rect,
                        &resp,
                    );
                    crate::showcase::previews(ui, &mut state, &mut textures, &mut action);
                },
            );
            out.textures_delta.clear();
            let request=crate::hero_preview::take_overlay(&ctx);
            if t<1.22 {assert!(request.is_none());}
            if t==1.75 {
                let request=request.expect("expanded hover requests autoplay");
                assert_eq!(request.path,std::path::PathBuf::from(&ep2.file_path));
                assert_eq!(request.start,900.);
            }
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(txt) => Some(txt.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        let suppressed = run_frame(1.05);
        assert!(!suppressed.iter().any(|t| t == "The Mole"), "hover should stay suppressed during scroll cooldown");

        let _dwell = run_frame(1.30);
        let _start_open = run_frame(1.50);
        let opened = run_frame(1.75);
        assert!(opened.iter().any(|t| t == "S1:E2"));
        assert!(opened.iter().any(|t| t == "The Mole"));
        assert!(opened.iter().any(|t| t.contains("30m left")));
    }

    #[test]
    fn netflix_mouse_close_keeps_browse_scroll_and_animates() {
        for background in [false,true] {
            let ctx=egui::Context::default();
            let mut state=ShellState::new();
            state.settings.skin_id="netflix".into();
            let movie=sample_movie("close","Orbit",1080,false);
            let positions=HashMap::new();
            state.ensure_library_models(&[movie.clone()],&positions);
            let mut textures=LruTextureCache::new();
            state.netflix_detail=Some(details::Selection::new(&movie.fingerprint,None,None)
                .with_origin(Rect::from_min_size(pos2(100.,150.),vec2(220.,124.))));
            let point=if background{pos2(16.,420.)}else{pos2(1046.,58.)};
            for (frame,time) in [0.,0.3,0.4,0.45,0.5,0.8].into_iter().enumerate() {
                let mut events=vec![Event::PointerMoved(point)];
                if frame==2||frame==3 {events.push(Event::PointerButton{pos:point,button:PointerButton::Primary,pressed:frame==2,modifiers:Default::default()});}
                let mut output=ctx.run_ui(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(1280.,800.))),time:Some(time),events,..Default::default()},|ui|{
                    let scroll=egui::ScrollArea::vertical().id_salt("browse").vertical_scroll_offset(240.).show(ui,|ui|ui.add_space(3000.));
                    assert_eq!(scroll.state.clamped_offset().y,240.);
                    details::show(ui.ctx(),&mut state,&positions,&mut textures);
                });
                output.textures_delta.clear();
                if frame==3||frame==4{assert!(state.netflix_detail.is_some(),"close must animate, background={background}");}
            }
            assert!(state.netflix_detail.is_none(),"close must finish, background={background}");
            assert_eq!(state.selected_nav,crate::shell_state::NavItem::Home);
        }
    }

    #[test]
    fn netflix_series_episodes_cap_at_ten_and_close_animates_back_to_origin() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let mut textures = LruTextureCache::new();
        let mut ep = sample_movie("e1", "Orbit", 1080, false);
        ep.series_id = Some("Orbit".into());
        ep.season_number = Some(1);
        ep.episode_number = Some(1);
        let positions = HashMap::new();
        state.ensure_library_models(&[ep], &positions);
        let key = state.library_cache.series[0].series_key.clone();
        let mut info = TmdbSeriesInfo::default();
        info.season_episode_counts.insert(1, 15);
        state.tmdb_series_cache.insert(key.clone(), info);

        let origin = Rect::from_min_size(pos2(100., 140.), vec2(220., 124.));
        state.netflix_detail = Some(details::Selection::new("", Some(&key), Some(1)).with_origin(origin));

        // Open past 0.22s animation and check episode 11 is hidden behind the down-chevron.
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 1600.))),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| { details::show(ui.ctx(), &mut state, &positions, &mut textures); },
        );
        out.textures_delta.clear();
        let mut open_out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 1600.))),
                time: Some(0.30),
                events: vec![Event::PointerMoved(pos2(512., 900.)), Event::MouseWheel {
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -750.),
                    modifiers: Default::default(),
                }],
                ..Default::default()
            },
            |ui| { details::show(ui.ctx(), &mut state, &positions, &mut textures); },
        );
        open_out.textures_delta.clear();
        let mut after_scroll = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 1600.))),
                time: Some(0.35),
                ..Default::default()
            },
            |ui| { details::show(ui.ctx(), &mut state, &positions, &mut textures); },
        );
        after_scroll.textures_delta.clear();
        let texts: Vec<_> = after_scroll.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        }).collect();
        assert!(texts.iter().any(|t| t == "Episode 10"));
        assert!(!texts.iter().any(|t| t == "Episode 11"));
        assert!(state.netflix_detail.is_some(), "modal should still be open after scroll");

        // Press Escape: closing animates back toward origin before clearing netflix_detail.
        let mut close_start = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 1600.))),
                time: Some(0.40),
                events: vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            },
            |ui| { details::show(ui.ctx(), &mut state, &positions, &mut textures); },
        );
        close_start.textures_delta.clear();
        assert!(state.netflix_detail.is_some(), "should animate closing back to origin");

        let mut close_done = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 1600.))),
                time: Some(0.65),
                ..Default::default()
            },
            |ui| { details::show(ui.ctx(), &mut state, &positions, &mut textures); },
        );
        close_done.textures_delta.clear();
        assert!(state.netflix_detail.is_none());
    }
}

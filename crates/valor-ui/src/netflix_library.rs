use crate::{
    design_tokens::paint_cover_image,
    media_pages::{
        attach_media_context_menu, card_is_remote, render_named_poster_card, thumbnail_path,
        truncate_text,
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
use valor_core::models::{MediaItem, PlaybackPosition};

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
        NavTabKind::Playlists => format!("{item_count} playlist{}", if item_count == 1 { "" } else { "s" }),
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
            let title_rect = ui.painter().text(
                row_rect.left_center(),
                Align2::LEFT_CENTER,
                active_kind.heading(),
                FontId::proportional(28.0),
                tokens.text_primary,
            );
            let count_rect = ui.painter().text(
                pos2(title_rect.right() + 12.0, row_rect.center().y + 2.0),
                Align2::LEFT_CENTER,
                &count_text,
                FontId::proportional(13.0),
                tokens.text_secondary,
            );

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

fn paint_micro_badge(
    painter: &egui::Painter,
    pos_top_right: Pos2,
    label: &str,
    bg: Color32,
    fg: Color32,
) -> f32 {
    let font = FontId::proportional(9.5);
    let tw = painter
        .layout_no_wrap(label.into(), font.clone(), fg)
        .size()
        .x;
    let w = (tw + 10.0).max(24.0);
    let rect = Rect::from_min_size(pos2(pos_top_right.x - w, pos_top_right.y), vec2(w, 17.0));
    painter.rect_filled(rect, CornerRadius::same(4), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(0.75, Color32::from_white_alpha(28)),
        StrokeKind::Inside,
    );
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    w + 5.0
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_netflix_movie_card(
    ui: &mut Ui,
    card_rect: Rect,
    art_h: f32,
    portrait: bool,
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
        })
        .or_else(|| thumbnail_path(&movie.primary_fingerprint));
    let tex_key = art_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| movie.primary_fingerprint.clone());
    let tex = art_path
        .as_ref()
        .and_then(|p| textures.get_or_request(ui.ctx(), &tex_key, Some(p)).cloned());

    ui.painter().rect_filled(visual, rad, tokens.card_fill);
    if let Some(t) = tex.as_ref() {
        paint_cover_image(ui, t, visual, rad);
        if !portrait {
            let info = crate::title_art::info(state, &movie.primary_fingerprint, None);
            let logo = crate::title_art::logo(ui.ctx(), state, textures, info);
            let bottom_pad = if movie.progress.is_some_and(|p| p > 0.0) { 10.0 } else { 0.0 };
            crate::title_art::paint(ui.painter(), visual, Some(t), logo.as_ref(), "", bottom_pad);
        }
    } else if art_path.is_some() && textures.pending() {
        crate::motion::skeleton(ui, visual, state.settings_reduce_motion);
    } else {
        render_named_poster_card(
            ui,
            visual,
            &movie.display_title,
            None,
            None,
            response.hovered(),
            tokens,
        );
    }

    // Subtle corner micro-badges
    let mut badge_x = visual.right() - 8.0;
    let badge_y = visual.top() + 8.0;
    if card_is_remote(&movie.primary_file_path) {
        badge_x -= paint_micro_badge(
            ui.painter(),
            pos2(badge_x, badge_y),
            "REMOTE",
            Color32::from_rgba_unmultiplied(18, 24, 42, 220),
            Color32::from_rgb(140, 180, 255),
        );
    }
    if movie.is_hdr {
        badge_x -= paint_micro_badge(
            ui.painter(),
            pos2(badge_x, badge_y),
            "HDR",
            Color32::from_rgba_unmultiplied(14, 14, 18, 215),
            Color32::from_rgb(245, 200, 90),
        );
    }
    if movie.height.unwrap_or(0) >= 2160 {
        paint_micro_badge(
            ui.painter(),
            pos2(badge_x, badge_y),
            "4K",
            Color32::from_rgba_unmultiplied(14, 14, 18, 215),
            Color32::WHITE,
        );
    }

    // Flush bottom progress bar inside the card edge
    if let Some(p) = movie.progress.filter(|&p| p > 0.0) {
        let track = Rect::from_min_size(
            pos2(visual.left() + 6.0, visual.bottom() - 6.0),
            vec2((visual.width() - 12.0).max(4.0), 3.0),
        );
        ui.painter()
            .rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(65));
        ui.painter().rect_filled(
            Rect::from_min_size(track.min, vec2(track.width() * p.clamp(0.0, 1.0), 3.0)),
            CornerRadius::same(2),
            tokens.accent,
        );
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

    if response.clicked() {
        if let Some(t) = tex.as_ref() {
            crate::motion::origin(ui.ctx(), visual, Some(t));
        }
        if state.library_tab == LibraryTab::Movies || state.library_subview == LibrarySubView::Favourites {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::unique("library_movie"),
                    movie.primary_fingerprint.clone(),
                )
            });
        } else {
            *action = ShellAction::PlayMedia(movie.primary_file_path.clone().into());
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_netflix_series_card(
    ui: &mut Ui,
    card_rect: Rect,
    art_h: f32,
    portrait: bool,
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
        })
        .or_else(|| thumbnail_path(&item.primary_fingerprint))
        .or_else(|| {
            item.episodes
                .iter()
                .find_map(|e| thumbnail_path(&e.fingerprint))
        });
    let tex_key = art_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| item.primary_fingerprint.clone());
    let tex = art_path
        .as_ref()
        .and_then(|p| textures.get_or_request(ui.ctx(), &tex_key, Some(p)).cloned());

    ui.painter().rect_filled(visual, rad, tokens.card_fill);
    if let Some(t) = tex.as_ref() {
        paint_cover_image(ui, t, visual, rad);
        if !portrait {
            let logo = crate::title_art::logo(ui.ctx(), state, textures, tmdb_info);
            let bottom_pad = if item.progress > 0.0 { 10.0 } else { 0.0 };
            crate::title_art::paint(ui.painter(), visual, Some(t), logo.as_ref(), "", bottom_pad);
        }
    } else if art_path.is_some() && textures.pending() {
        crate::motion::skeleton(ui, visual, state.settings_reduce_motion);
    } else {
        render_named_poster_card(
            ui,
            visual,
            &item.title,
            None,
            None,
            response.hovered(),
            tokens,
        );
    }

    // Top-left status / arrival badge
    let has_new_ep = !state.discovered_media.is_empty()
        && item
            .episodes
            .iter()
            .any(|e| !e.is_missing && state.discovered_media.contains(&e.fingerprint));
    let unwatched = item.episode_count.saturating_sub(item.watched_count);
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
    } else if item.watched_count > 0 && unwatched > 0 {
        let lbl = format!("{unwatched} LEFT");
        let w = (lbl.len() as f32 * 6.0 + 12.0).max(46.0);
        let tag = Rect::from_min_size(visual.min + vec2(8.0, 8.0), vec2(w, 17.0));
        ui.painter().rect_filled(
            tag,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(14, 14, 18, 215),
        );
        ui.painter().rect_stroke(
            tag,
            CornerRadius::same(4),
            Stroke::new(0.75, Color32::from_white_alpha(28)),
            StrokeKind::Inside,
        );
        ui.painter().text(
            tag.center(),
            Align2::CENTER_CENTER,
            lbl,
            FontId::proportional(9.5),
            Color32::WHITE,
        );
    }

    // Top-right corner micro-badges
    let mut badge_x = visual.right() - 8.0;
    let badge_y = visual.top() + 8.0;
    if card_is_remote(&item.primary_file_path) {
        badge_x -= paint_micro_badge(
            ui.painter(),
            pos2(badge_x, badge_y),
            "REMOTE",
            Color32::from_rgba_unmultiplied(18, 24, 42, 220),
            Color32::from_rgb(140, 180, 255),
        );
    }
    if item.episodes.iter().any(|e| e.is_hdr) {
        badge_x -= paint_micro_badge(
            ui.painter(),
            pos2(badge_x, badge_y),
            "HDR",
            Color32::from_rgba_unmultiplied(14, 14, 18, 215),
            Color32::from_rgb(245, 200, 90),
        );
    }
    if item.episodes.iter().any(|e| e.height.unwrap_or(0) >= 2160) {
        paint_micro_badge(
            ui.painter(),
            pos2(badge_x, badge_y),
            "4K",
            Color32::from_rgba_unmultiplied(14, 14, 18, 215),
            Color32::WHITE,
        );
    }

    // Flush bottom progress bar
    if item.progress > 0.0 {
        let track = Rect::from_min_size(
            pos2(visual.left() + 6.0, visual.bottom() - 6.0),
            vec2((visual.width() - 12.0).max(4.0), 3.0),
        );
        ui.painter()
            .rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(65));
        ui.painter().rect_filled(
            Rect::from_min_size(
                track.min,
                vec2(track.width() * item.progress.clamp(0.0, 1.0), 3.0),
            ),
            CornerRadius::same(2),
            tokens.accent,
        );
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
    let season_lbl = format!(
        "{} season{}",
        item.season_count,
        if item.season_count == 1 { "" } else { "s" }
    );
    let ep_lbl = format!("{} eps", item.episode_count);
    let status_lbl = if item.is_completed {
        "Completed".to_string()
    } else if unwatched > 0 && item.watched_count > 0 {
        format!("{unwatched} left")
    } else if let Some(y) = item.year.filter(|&y| y > 0) {
        y.to_string()
    } else {
        String::new()
    };
    let sub = [season_lbl, ep_lbl, status_lbl]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let meta_font = FontId::proportional(11.5);
    let sub = truncate_text(ui, &sub, meta_font.clone(), card_rect.width());
    ui.painter().text(
        pos2(card_rect.left(), art_rect.bottom() + 26.0),
        Align2::LEFT_TOP,
        sub,
        meta_font,
        TEXT_MUTED,
    );

    if response.clicked() {
        if let Some(t) = tex.as_ref() {
            crate::motion::origin(ui.ctx(), visual, Some(t));
        }
        state.selected_series = Some(item.series_key.clone());
        state.selected_series_season = None;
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

fn circle_menu_button(ui: &mut Ui, fp: &str, action: &mut ShellAction) {
    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("More options");
    let open = egui::Popup::menu(&resp).is_open();
    let bg = if open || resp.hovered() {
        Color32::from_rgba_unmultiplied(64, 64, 74, 235)
    } else {
        Color32::from_rgba_unmultiplied(24, 24, 30, 220)
    };
    ui.painter().circle_filled(r.center(), 19.5, bg);
    ui.painter().circle_stroke(
        r.center(),
        19.5,
        Stroke::new(1.0, Color32::from_white_alpha(65)),
    );
    crate::icons::paint_asset(ui.painter(), r.shrink(10.0), "more-horizontal", Color32::WHITE);
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(184.0);
        ui.spacing_mut().button_padding = vec2(12.0, 8.0);
        if ui
            .add_sized([184.0, 36.0], egui::Button::new("Change TMDB ID…").frame(false))
            .clicked()
        {
            *action = ShellAction::ChangeTmdb(fp.to_owned());
            ui.close();
        }
    });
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

/// Redesigned Widescreen Movie Detail page for the Netflix theme:
/// full-bleed backdrop hero + `showcase::ambient` lighting + technical pills + Cast (no "More Like This").
pub(crate) fn render_netflix_movie_detail(
    ui: &mut Ui,
    movie: &MediaItem,
    start: f64,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
) -> ShellAction {
    let mut action = ShellAction::None;
    let info = state.tmdb_library_details.get(&movie.fingerprint).cloned();
    let tex = crate::showcase::art(ui, state, textures, &movie.fingerprint, None, false);
    // Clean top ambient glow that melts seamlessly into deep obsidian beneath Cast (Avengers reference).
    crate::showcase::ambient(ui, tex.as_ref(), true);

    let detail_id = egui::Id::unique("library_movie");
    let escape_pressed = !state.settings_modal_open
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.key_pressed(egui::Key::Escape));
    if escape_pressed {
        ui.ctx().data_mut(|d| d.remove::<String>(detail_id));
        return action;
    }

    crate::ui_helpers::slim_vscroll(ui, "nf_movie_detail_scroll", |ui| {
        let avail_w = (ui.available_width() - 28.0).max(320.0);
        let content_w = (avail_w * 0.62).max(280.0).min(avail_w - 56.0);
        let title = info
            .as_ref()
            .map(|i| i.name.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(&movie.title);
        let logo = crate::title_art::logo(ui.ctx(), state, textures, info.as_ref());

        // Pre-measure overlay height top-down so buttons NEVER clip at the bottom of the hero.
        let title_size = (avail_w * 0.034).clamp(26.0, 42.0);
        let title_galley = logo.is_none().then(|| {
            let mut job = egui::text::LayoutJob::simple(
                title.to_string(),
                FontId::proportional(title_size),
                Color32::WHITE,
                content_w,
            );
            job.wrap.max_rows = 2;
            ui.painter().layout_job(job)
        });
        let title_h = if let Some(l) = logo.as_ref() {
            let max_logo = vec2(content_w.min(340.0), 84.0);
            let sz = l.size_vec2();
            let sc = (max_logo.x / sz.x.max(1.0)).min(max_logo.y / sz.y.max(1.0));
            sz.y * sc
        } else {
            title_galley.as_ref().map_or(44.0, |g| g.size().y)
        };
        let overview_galley = info
            .as_ref()
            .map(|i| i.overview.trim())
            .filter(|s| !s.is_empty())
            .map(|ov| {
                let mut job = egui::text::LayoutJob::simple(
                    ov.to_string(),
                    FontId::proportional(14.0),
                    Color32::from_gray(225),
                    content_w,
                );
                job.wrap.max_rows = 3;
                ui.painter().layout_job(job)
            });
        let overview_h = overview_galley.as_ref().map_or(0.0, |g| g.size().y + 10.0);
        let director_h = info
            .as_ref()
            .filter(|i| !i.directors.is_empty())
            .map_or(0.0, |_| 22.0);
        let win_h = ui
            .ctx()
            .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(egui::Id::unique("movie_hero_bg")))
            .map(|(_, r)| r.height())
            .unwrap_or_else(|| ui.ctx().content_rect().height());
        // Reserve generous top breathing room above title/buttons so Actors sit right beneath cleanly.
        let min_hero_h = 74.0 + title_h + 10.0 + 28.0 + 10.0 + overview_h + director_h + 16.0 + 42.0 + 22.0;
        let cast_reserve = if info.as_ref().is_some_and(|i| !i.cast.is_empty()) {
            270.0
        } else {
            40.0
        };
        let target_hero_h = (win_h - cast_reserve).max(min_hero_h);
        let hero_h = target_hero_h.clamp(380.0, 820.0).max(min_hero_h);

        let (hero_rect, _) = ui.allocate_exact_size(vec2(avail_w, hero_h), Sense::hover());
        // True full-bleed backdrop painted in the shell slot BELOW the sidebar & top bar,
        // spanning the entire window edge-to-edge with zero restriction.
        if let Some(t) = tex.as_ref() {
            paint_full_bleed_hero_bg(ui, t, hero_rect.bottom());
        }

        // Top-left borderless back link aligned vertically with the sidebar hamburger icon (rect.top() + 36).
        let back_label = if state.library_subview == LibrarySubView::Favourites {
            "← My List"
        } else if state.library_tab == LibraryTab::Videos {
            "← All videos"
        } else {
            "← All movies"
        };
        let back_font = FontId::proportional(13.5);
        let back_w = ui
            .painter()
            .layout_no_wrap(back_label.into(), back_font.clone(), Color32::WHITE)
            .size()
            .x
            + 8.0;
        let sidebar_menu_y = ui
            .ctx()
            .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(egui::Id::unique("movie_hero_bg")))
            .map(|(_, r)| r.top() + 36.0)
            .unwrap_or(hero_rect.top() + 36.0);
        let back_rect = Rect::from_center_size(
            pos2(hero_rect.left() + 28.0 + back_w * 0.5, sidebar_menu_y),
            vec2(back_w, 28.0),
        );
        let back_resp = ui
            .interact(back_rect, ui.scope_id().with("nf_detail_back"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let back_hovered = back_resp.hovered() || ui.rect_contains_pointer(back_rect);
        let back_col = if back_hovered {
            tokens.accent
        } else {
            Color32::from_rgba_unmultiplied(200, 200, 210, 195)
        };
        ui.painter().text(
            pos2(back_rect.left(), back_rect.center().y),
            Align2::LEFT_CENTER,
            back_label,
            back_font,
            back_col,
        );
        if back_resp.clicked() {
            ui.ctx().data_mut(|d| d.remove::<String>(detail_id));
        }

        // Bottom-anchored top-down overlay container (guaranteed never to clip bottom buttons)
        let block_h = title_h + 10.0 + 30.0 + 10.0 + overview_h + director_h + 16.0 + 42.0;
        let top_y = (hero_rect.bottom() - 26.0 - block_h).max(back_rect.bottom() + 14.0);
        let overlay_rect = Rect::from_min_max(
            pos2(hero_rect.left() + 28.0, top_y),
            pos2(hero_rect.left() + 28.0 + content_w, hero_rect.bottom() - 22.0),
        );
        let mut ov = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(overlay_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        ov.set_clip_rect(hero_rect.shrink(4.0));

        // 1. Title / Logo
        if let Some(l) = logo {
            let max_logo = vec2(content_w.min(340.0), 84.0);
            let sz = l.size_vec2();
            let sc = (max_logo.x / sz.x.max(1.0)).min(max_logo.y / sz.y.max(1.0));
            ov.add(egui::Image::new(egui::load::SizedTexture::from_handle(&l)).fit_to_exact_size(sz * sc))
                .on_hover_text(title);
        } else if let Some(galley) = title_galley {
            let (tr, _) = ov.allocate_exact_size(galley.size(), Sense::hover());
            // Subtle shadow + crisp white title
            ov.painter()
                .galley(tr.min + vec2(0.0, 2.0), galley.clone(), Color32::from_black_alpha(180));
            ov.painter().galley(tr.min, galley, Color32::WHITE);
        }

        ov.add_space(10.0);

        // 2. Metadata + Technical Spec Pills
        ov.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(7.0, 6.0);
            let mut summary_parts = Vec::new();
            if let Some(i) = info.as_ref() {
                if let Some(rating) = state.display_rating(i) {
                    summary_parts.push(format!("★ {rating:.1}"));
                }
                if !i.release_year.is_empty() {
                    summary_parts.push(i.release_year.clone());
                }
                if !i.certification.is_empty() {
                    summary_parts.push(i.certification.clone());
                }
                for g in i.genres.iter().take(2) {
                    summary_parts.push(g.clone());
                }
            }
            if movie.duration > 0.0 {
                summary_parts.push(format_duration_compact(movie.duration));
            }
            if !summary_parts.is_empty() {
                ui.label(
                    RichText::new(summary_parts.join("  ·  "))
                        .size(13.5)
                        .color(Color32::from_gray(225)),
                );
                ui.add_space(4.0);
            }

            if let Some(h) = movie.height {
                let res_lbl = match h {
                    2160.. => "4K UHD",
                    1080.. => "1080p",
                    720.. => "720p",
                    _ => "SD",
                };
                tech_pill(ui, res_lbl, h >= 2160);
            }
            if movie.is_hdr {
                tech_pill(ui, "HDR", true);
            }
            if let Some(codec) = movie.video_codec.as_deref().filter(|s| !s.is_empty()) {
                tech_pill(ui, &codec.to_uppercase(), false);
            }
            if movie.size_bytes > 0 {
                let size_str = crate::shell::format_file_size(movie.size_bytes);
                if !size_str.is_empty() {
                    tech_pill(ui, &size_str, false);
                }
            }
            tech_pill(
                ui,
                if card_is_remote(&movie.file_path) {
                    "REMOTE"
                } else {
                    "ON THIS PC"
                },
                false,
            );
        });

        ov.add_space(10.0);

        // 3. Synopsis & Director
        if let Some(galley) = overview_galley {
            let (sr, _) = ov.allocate_exact_size(galley.size(), Sense::hover());
            ov.painter().galley(sr.min, galley, Color32::from_gray(224));
            ov.add_space(8.0);
        }
        if let Some(i) = info.as_ref().filter(|i| !i.directors.is_empty()) {
            ov.label(
                RichText::new(format!("Directed by {}", i.directors.join(", ")))
                    .size(12.5)
                    .color(Color32::from_gray(180)),
            );
        }

        ov.add_space(16.0);

        // 4. Playback & Action Bar
        ov.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            let play_label = if start > 0.0 && movie.duration > start {
                let left = format_duration_compact(movie.duration - start);
                format!("▶  Resume · {left} left")
            } else if start > 0.0 {
                "▶  Resume".to_string()
            } else {
                "▶  Play".to_string()
            };
            let play_btn = egui::Button::new(
                RichText::new(play_label)
                    .size(14.5)
                    .strong()
                    .color(Color32::BLACK),
            )
            .fill(Color32::WHITE)
            .corner_radius(CornerRadius::same(20))
            .min_size(vec2(120.0, 40.0));
            if ui
                .add(play_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                if let Some(t) = tex.as_ref() {
                    crate::motion::origin(ui.ctx(), hero_rect, Some(t));
                }
                action = ShellAction::PlayMediaFromMiniBar {
                    path: movie.file_path.clone().into(),
                    start_secs: start,
                    audio_only: false,
                };
            }

            if start > 0.0 {
                let restart_btn = egui::Button::new(
                    RichText::new("Restart").size(13.5).color(Color32::WHITE),
                )
                .fill(Color32::from_rgba_unmultiplied(24, 24, 30, 220))
                .stroke(Stroke::new(1.0, Color32::from_white_alpha(55)))
                .corner_radius(CornerRadius::same(20))
                .min_size(vec2(84.0, 40.0));
                if ui
                    .add(restart_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    action = ShellAction::PlayMediaFromMiniBar {
                        path: movie.file_path.clone().into(),
                        start_secs: 0.0,
                        audio_only: false,
                    };
                }
            }

            let fav = state.favourites.contains(&movie.fingerprint);
            let fav_icon = crate::icons::love_icon(fav, false, false);
            if circle_action_button(
                ui,
                ui.scope_id().with("nf_det_fav"),
                fav_icon,
                if fav { "Remove from My List" } else { "Add to My List" },
                fav,
                if fav { Color32::LIGHT_RED } else { Color32::WHITE },
            ) {
                action = ShellAction::ToggleFavourite(movie.fingerprint.clone());
            }

            let in_playlist = state.playlists.iter().any(|pl| {
                pl.item_ids
                    .iter()
                    .any(|id| id == &movie.file_path || id == &movie.fingerprint)
            });
            if circle_action_button(
                ui,
                ui.scope_id().with("nf_det_pl"),
                if in_playlist { "check" } else { "plus" },
                "Add to playlist",
                in_playlist,
                Color32::WHITE,
            ) {
                action = ShellAction::OpenAddToPlaylistModal(movie.file_path.clone());
            }

            let queued = state
                .active_queue_paths
                .iter()
                .any(|p| p == std::path::Path::new(&movie.file_path));
            if circle_action_button(
                ui,
                ui.scope_id().with("nf_det_q"),
                if queued { "check" } else { "queue" },
                "Add to queue",
                queued,
                Color32::WHITE,
            ) {
                action = ShellAction::EnqueueMedia(vec![movie.file_path.clone().into()]);
            }

            circle_menu_button(ui, &movie.fingerprint, &mut action);
        });

        // Below Hero: Cast only (explicitly no "More Like This")
        if let Some(i) = info.as_ref() {
            render_netflix_cast_strip(ui, textures, i);
        }
        let _ = tokens;
        ui.add_space(24.0);
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_state::TmdbSeriesInfo;
    use chrono::Utc;
    use egui::{Event, PointerButton, RawInput};
    use std::collections::HashMap;
    use valor_core::models::MediaItem;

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
    fn netflix_movie_detail_renders_hero_without_more_like_this() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut textures = LruTextureCache::new();
        let movie = sample_movie("m1", "Astral Drift", 2160, true);
        state.tmdb_library_details.insert(
            movie.fingerprint.clone(),
            TmdbSeriesInfo {
                name: "Astral Drift".into(),
                overview: "A stranded research crew navigates an uncharted gravity anomaly.".into(),
                release_year: "2024".into(),
                directors: vec!["Marcus Vance".into()],
                vote_average: 8.5,
                ..Default::default()
            },
        );
        let items = vec![movie.clone()];
        let positions = HashMap::new();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("library_movie"), movie.fingerprint.clone()));

        let mut out = ctx.run_ui(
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
            },
        );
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
        assert!(!texts.iter().any(|t| t.eq_ignore_ascii_case("More Like This")));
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
}

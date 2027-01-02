use super::{
    circle_action_button, render_netflix_movie_card, render_netflix_series_card, tech_pill,
    LruTextureCache, SeriesCardViewModel, ShellAction, ShellState,
};
use crate::shell_state::TmdbSeriesInfo;
use crate::shell_tokens::ShellTokens;
use crate::view_models::LibraryTab;
use egui::*;
use std::collections::{BTreeSet, HashMap};
use valor_core::models::{MediaItem, PlaybackPosition};

mod archive;
pub use archive::{Archive, ArchiveAction};

type Positions = HashMap<String, PlaybackPosition>;
const BG: Color32 = Color32::from_rgb(24, 24, 24);
const MUTED: Color32 = Color32::from_gray(162);
const LABEL_MUTED: Color32 = Color32::from_gray(119);
const GREEN: Color32 = Color32::from_rgb(70, 211, 113);
const BLUE: Color32 = Color32::from_rgb(96, 165, 250);
const ROW: f32 = 112.;

pub struct Selection {
    pub fp: String,
    pub series: Option<String>,
    pub season: Option<u32>,
    origin: Option<Rect>,
    opened: Option<f64>,
    closing: Option<f64>,
    scroll_y: f32,
    restore_scroll: bool,
    all_seasons: bool,
    show_all_episodes: bool,
    queue_selection: BTreeSet<String>,
    previous: Option<Box<Selection>>,
}

impl Selection {
    pub(crate) fn new(fp: &str, key: Option<&str>, season: Option<u32>) -> Self {
        Self {
            fp: fp.into(),
            series: key.map(str::to_owned),
            season,
            origin: None,
            opened: None,
            closing: None,
            scroll_y: 0.,
            restore_scroll: false,
            all_seasons: false,
            show_all_episodes: false,
            queue_selection: BTreeSet::new(),
            previous: None,
        }
    }

    pub(crate) fn with_origin(mut self, rect: Rect) -> Self {
        self.origin = Some(rect);
        self
    }
}

pub(crate) fn capture(ctx: &Context, state: &mut ShellState) {
    if state.selected_nav != crate::shell_state::NavItem::Library {
        return;
    }
    let fp = ctx.data_mut(|d| d.remove_temp::<String>(Id::unique("library_movie")));
    let origin = ctx.data_mut(|d| {
        let key = Id::unique("library_detail_origin");
        let rect = d.get_temp::<Rect>(key);
        d.remove::<Rect>(key);
        rect
    });
    let mut next = None;
    if let Some(key) = state.selected_series.take() {
        next = Some(Selection::new(
            "",
            Some(&key),
            state.selected_series_season.take(),
        ));
    } else if let Some(fp) = fp {
        let key = state
            .library_cache
            .series
            .iter()
            .find(|s| s.episodes.iter().any(|m| m.fingerprint == fp));
        next = Some(Selection::new(
            &fp,
            key.map(|s| s.series_key.as_str()),
            None,
        ));
    }
    if let Some(mut sel) = next {
        if let Some(rect) = origin {
            sel = sel.with_origin(rect);
        }
        state.netflix_detail = Some(sel);
    }
}

fn start(item: &MediaItem, positions: &Positions) -> f64 {
    positions
        .get(&item.fingerprint)
        .filter(|p| !p.completed)
        .map_or(0., |p| p.position_secs.max(0.))
}

fn play(item: &MediaItem, seconds: f64) -> ShellAction {
    ShellAction::PlayMediaFromMiniBar {
        path: item.file_path.clone().into(),
        start_secs: seconds,
        audio_only: false,
    }
}

pub(crate) fn show(
    ctx: &Context,
    state: &mut ShellState,
    positions: &Positions,
    cache: &mut LruTextureCache,
) -> ShellAction {
    show_inner(ctx, state, positions, cache, None)
}

mod loading;
pub use loading::{show_archive_loading, show_loading, show_remote_loading};

pub fn set_preview_pending(ctx: &Context, fp: &str, pending: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(("preview_pending", fp)), pending));
}

fn detail_rect(screen: Rect) -> Rect {
    let size = (screen.size() - vec2(40., 48.))
        .min(vec2(880., 1080.))
        .max(vec2(260., 220.));
    Rect::from_center_size(screen.center(), size)
}

fn hero_height(width: f32, height: f32) -> f32 {
    (width * 0.5625).min(height * 0.56).max(200.)
}

fn detail_modal(modal_rect: Rect, backdrop_alpha: u8) -> Modal {
    Modal::new(Id::unique("netflix-title"))
        .area(
            Area::new(Id::unique("netflix-title-area"))
                .order(Order::Middle)
                .fixed_pos(modal_rect.min),
        )
        .backdrop_color(Color32::from_black_alpha(backdrop_alpha))
        .frame(Frame::NONE.fill(BG).corner_radius(10))
}

fn close_button(ui: &mut Ui, origin: Pos2, modal_rect: Rect) -> bool {
    let x = Rect::from_center_size(
        origin + vec2(modal_rect.width() - 34., 34.),
        Vec2::splat(36.),
    );
    let response = ui
        .interact(x, ui.scope_id().with("close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().circle_filled(
        x.center(),
        18.,
        if response.hovered() {
            Color32::from_gray(58)
        } else {
            Color32::from_rgba_unmultiplied(24, 24, 24, 220)
        },
    );
    crate::icons::paint_asset(ui.painter(), x.shrink(9.), "close", Color32::WHITE);
    response.on_hover_text("Close (Esc)").clicked()
}

fn show_inner(
    ctx: &Context,
    state: &mut ShellState,
    positions: &Positions,
    cache: &mut LruTextureCache,
    mut preview: Option<&mut archive::Controls<'_>>,
) -> ShellAction {
    let Some(mut selection) = state.netflix_detail.take() else {
        return ShellAction::None;
    };
    let series_idx = selection
        .series
        .as_ref()
        .and_then(|k| state.library_cache.series_index.get(k))
        .copied();
    let catalog_series = std::sync::Arc::clone(&state.library_cache.series);
    let series = if let Some(p) = &preview {
        p.archive.series.iter().find(|s| Some(&s.series_key) == selection.series.as_ref())
    } else {
        series_idx.map(|i| &catalog_series[i])
    };
    let item_clone = if let Some(s) = series {
        crate::view_models::series_play_target(&s.episodes, positions)
            .or_else(|| s.episodes.first())
            .cloned()
    } else if let Some(p) = &preview {
        p.archive.entries.iter().find(|(_,m)| m.fingerprint == selection.fp).map(|(_,m)| m.clone())
    } else {
        state
            .library_cache
            .fingerprint_index
            .get(&selection.fp)
            .map(|&i| state.library_cache.active_items[i].clone())
            .or_else(|| state.network_tiles.get(&selection.fp).cloned())
    };
    let Some(item) = item_clone.as_ref() else {
        return ShellAction::None;
    };
    let info = crate::title_art::info(
        state,
        &item.fingerprint,
        series.map(|s| s.series_key.as_str()),
    )
    .cloned();
    let info = info.as_ref();
    let pending = ctx.data(|d| d.get_temp::<bool>(Id::unique(("preview_pending", &item.fingerprint))).unwrap_or(false));
    let reduced = state.settings.prefers_reduced_motion;
    let title = series
        .map(|s| s.title.as_str())
        .or_else(|| info.map(|i| i.name.as_str()).filter(|t| !t.is_empty()))
        .unwrap_or(&item.title)
        .to_owned();

    let screen = ctx.content_rect();
    let target_rect = detail_rect(screen);
    let size = target_rect.size();
    let return_rect = selection.origin.or_else(|| {
        let mut previous = selection.previous.as_deref();
        while let Some(parent) = previous {
            if parent.origin.is_some() {
                return parent.origin;
            }
            previous = parent.previous.as_deref();
        }
        None
    });
    let now = ctx.input(|i| i.time);
    let (modal_rect, ease, animating) = if let Some(closed_at) = selection.closing {
        if let Some(from) = return_rect.filter(|_| !state.settings_reduce_motion) {
            let elapsed = (now - closed_at).max(0.);
            let progress = (elapsed as f32 / 0.18).clamp(0., 1.);
            let ease = (1. - progress).powi(3);
            if progress < 1. {
                ctx.request_repaint();
            }
            let rect = Rect::from_min_max(
                from.min.lerp(target_rect.min, ease),
                from.max.lerp(target_rect.max, ease),
            );
            (rect, ease, true)
        } else {
            (target_rect, 0., true)
        }
    } else if let Some(from) = selection.origin.filter(|_| !state.settings_reduce_motion) {
        let elapsed = (now - *selection.opened.get_or_insert(now)).max(0.);
        let progress = (elapsed as f32 / 0.22).clamp(0., 1.);
        let ease = 1. - (1. - progress).powi(3);
        if progress < 1. {
            ctx.request_repaint();
        }
        let rect = Rect::from_min_max(
            from.min.lerp(target_rect.min, ease),
            from.max.lerp(target_rect.max, ease),
        );
        (rect, ease, progress < 1.)
    } else {
        (target_rect, 1., false)
    };

    let tokens = ShellTokens::from_skin_id(&state.settings.skin_id);
    let mut action = ShellAction::None;
    let mut file_info = None;
    let mut close = false;
    let mut back = false;
    let backdrop_alpha = (195. * ease).round() as u8;
    let modal = detail_modal(modal_rect, backdrop_alpha)
        .show(ctx, |ui| {
            ui.set_clip_rect(modal_rect.intersect(screen));
            if animating {
                ui.disable();
            }
            ui.set_opacity(ease.max(0.2));
            ui.set_width(modal_rect.width());
            ui.set_height(modal_rect.height());
            ui.visuals_mut().override_text_color = Some(Color32::from_gray(235));
            let origin = ui.min_rect().min;
            let scroll_id = ("title-scroll", &item.fingerprint, selection.series.clone());
            let scroll_id = ui.make_persistent_id(scroll_id);
            if animating || selection.restore_scroll {
                let offset = if animating { 0. } else { selection.scroll_y };
                let id = ui.make_persistent_id(scroll_id).with("arke_set_y");
                ctx.data_mut(|d| d.insert_temp(id, offset));
                selection.restore_scroll = animating;
            }
            let scrolled = crate::ui_helpers::slim_vscroll(ui, scroll_id, |ui| {
                let width = ui.available_width();
                let h = hero_height(width, size.y);
                let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                let hero_rad = CornerRadius {
                    nw: 10,
                    ne: 10,
                    sw: 0,
                    se: 0,
                };
                if ui.is_rect_visible(r) {
                    if let Some(tex) = crate::showcase::hero_art(
                        ui,
                        state,
                        cache,
                        &item.fingerprint,
                        selection.series.as_deref(),
                        false,
                    ) {
                        crate::design_tokens::paint_cover_image(ui, &tex, r, hero_rad);
                    } else if pending || info.is_some_and(|i| i.backdrop_path.is_some() || i.poster_path.is_some()) {
                        crate::motion::skeleton_rad(ui, r, hero_rad.nw as f32, reduced);
                    } else {
                        ui.painter()
                            .rect_filled(r, hero_rad, Color32::from_rgb(36, 38, 44));
                    }
                    if !animating && source_rank(item) > 0 {
                        crate::hero_preview::request_overlay(
                            ui,
                            ui.painter(),
                            r,
                            &item.file_path,
                            start(item, positions),
                        );
                    }
                    let fade_top = r.bottom() - (h * 0.52).min(220.);
                    let mut mesh = Mesh::default();
                    let steps = 6;
                    for step in 0..=steps {
                        let t = step as f32 / steps as f32;
                        let y = egui::lerp(fade_top..=r.bottom(), t);
                        let a = (t * t * 255.).round() as u8;
                        let col = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), a);
                        let idx = mesh.vertices.len() as u32;
                        mesh.vertices.push(epaint::Vertex {
                            pos: pos2(r.left(), y),
                            uv: Pos2::ZERO,
                            color: col,
                        });
                        mesh.vertices.push(epaint::Vertex {
                            pos: pos2(r.right(), y),
                            uv: Pos2::ZERO,
                            color: col,
                        });
                        if step > 0 {
                            mesh.indices.extend_from_slice(&[
                                idx - 2,
                                idx - 1,
                                idx,
                                idx - 1,
                                idx + 1,
                                idx,
                            ]);
                        }
                    }
                    ui.painter().add(Shape::mesh(mesh));

                    if !animating {
                        if state.discovered_media.contains(&item.fingerprint)
                            || series.is_some_and(|s| s.is_new)
                        {
                            let badge = Rect::from_min_size(
                                r.min
                                    + vec2(
                                        if selection.previous.is_some() {
                                            64.
                                        } else {
                                            18.
                                        },
                                        18.,
                                    ),
                                vec2(108., 24.),
                            );
                            ui.painter()
                                .rect_filled(badge, 4, Color32::from_rgb(210, 14, 28));
                            ui.painter().text(
                                badge.center(),
                                Align2::CENTER_CENTER,
                                "Recently added",
                                FontId::proportional(12.),
                                Color32::WHITE,
                            );
                        }
                        let pad_x = if width > 600. { 40. } else { 18. };
                        let base = r.left_bottom() + vec2(pad_x, -64.);
                        let max_w = width - 2. * pad_x;
                        if let Some(logo) = crate::title_art::logo(ctx, state, cache, info) {
                            let dim = logo.size_vec2();
                            let scaled = dim * ((max_w * 0.62 / dim.x).min(h * 0.28 / dim.y));
                            ui.painter().image(
                                logo.id(),
                                Rect::from_min_size(base - vec2(0., scaled.y + 18.), scaled),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        } else {
                            let mut job = text::LayoutJob::simple(
                                title.clone(),
                                FontId::proportional((width * 0.05).clamp(22., 44.)),
                                Color32::WHITE,
                                max_w,
                            );
                            job.wrap.max_rows = if h > 230. { 2 } else { 1 };
                            let g = ui.painter().layout_job(job);
                            ui.painter().galley(
                                base - vec2(0., g.size().y + 16.),
                                g,
                                Color32::WHITE,
                            );
                        }
                        let controls = Rect::from_min_size(base, vec2(max_w, 38.));
                        let mut row = ui.new_child(
                            UiBuilder::new()
                                .max_rect(controls)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        let ui = &mut row;
                        ui.spacing_mut().item_spacing.x = 8.;
                        let sec = start(item, positions);
                        let playable = !item.is_missing
                            && !item.file_path.is_empty()
                            && (series.is_none()
                                || !crate::view_models::needs_episode_mapping(item));
                        let (button, resp) = ui.allocate_exact_size(
                            vec2(114., 38.),
                            if playable {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        ui.painter().rect_filled(
                            button,
                            4,
                            if !playable {
                                MUTED
                            } else if resp.hovered() {
                                Color32::from_gray(218)
                            } else {
                                Color32::WHITE
                            },
                        );
                        let label = if !playable {
                            "Unavailable"
                        } else if sec > 0. {
                            crate::tr("Resume")
                        } else {
                            crate::tr("Play")
                        };
                        if playable {
                            crate::icons::paint_asset(
                                ui.painter(),
                                Rect::from_center_size(
                                    button.left_center() + vec2(22., 0.),
                                    Vec2::splat(17.),
                                ),
                                "play",
                                Color32::BLACK,
                            );
                            if crate::more::action_tip(resp, label).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                action = play(item, sec);
                            }
                        }
                        ui.painter().text(
                            button.center() + vec2(if playable { 10. } else { 0. }, 0.),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(15.5),
                            Color32::BLACK,
                        );
                        let netflix = crate::more::netflix(ui.ctx());
                        let strip_bg = ui.painter().add(egui::Shape::Noop);
                        let strip = (netflix && preview.is_some()).then_some(strip_bg);
                        let left = ui.cursor().left();
                        if netflix { ui.spacing_mut().item_spacing.x = 3.; }
                        let fav = state.favourites.contains(&item.fingerprint);
                        for (icon, tip, active, command) in [
                            (
                                if fav { "check" } else { "plus" },
                                if fav {
                                    "Remove from My List"
                                } else {
                                    "Add to My List"
                                },
                                fav,
                                ShellAction::ToggleFavourite(item.fingerprint.clone()),
                            ),
                            (
                                "folder-plus",
                                "Add to playlist",
                                false,
                                ShellAction::OpenAddToPlaylistModal(item.file_path.clone()),
                            ),
                            (
                                "queue",
                                crate::tr("Add to queue"),
                                false,
                                ShellAction::EnqueueMedia(vec![item.file_path.clone().into()]),
                            ),
                            ("restart", "Restart", false, play(item, 0.)),
                        ] {
                            if (preview.is_some() && item.fingerprint.starts_with("zip-") && matches!(icon, "folder-plus" | "queue"))
                                || ui.available_width() < 88.
                                || (icon == "restart" && sec <= 0.)
                                || (!playable && !active)
                            {
                                continue;
                            }
                            let clicked = if state.settings.skin_id == "vlc" {
                                let vlc_icon = match icon {
                                    "folder-plus" => "playlist",
                                    "queue" => "queue",
                                    "restart" => "replay",
                                    other => other,
                                };
                                crate::media_pages::vlc_detail_action(ui, vlc_icon, tip, active).clicked()
                            } else {
                                circle_action_button(
                                    ui,
                                    ui.scope_id().with(icon),
                                    icon,
                                    tip,
                                    active,
                                    Color32::WHITE,
                                )
                            };
                            if clicked {
                                action = command
                            }
                        }
                        if let Some(p) = &mut preview {
                            p.menu(ui, &title);
                        } else if netflix {
                            let (_, dots) = ui.allocate_exact_size(vec2(40., 40.), Sense::click());
                            let dots = dots.on_hover_cursor(CursorIcon::PointingHand);
                            dots.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More options"));
                            let bounds = Rect::from_min_max(pos2(left - 4., button.center().y - 23.),
                                pos2(dots.rect.right() + 4., button.center().y + 23.));
                            crate::more::strip_menu(ui, &dots, bounds, strip_bg, |menu| {
                                let row = crate::more::row;
                                let watched = series.map_or_else(
                                    || positions.get(&item.fingerprint).is_some_and(|p| p.completed),
                                    |s| s.is_completed,
                                );
                                if row(menu, "queue", "Manage lists…") {
                                    action = ShellAction::OpenAddToPlaylistModal(item.file_path.clone());
                                } else if playable && row(menu, "queue", "Add to queue") {
                                    action = ShellAction::EnqueueMedia(vec![item.file_path.clone().into()]);
                                } else if !crate::media_pages::card_is_remote(&item.file_path)
                                    && row(menu, "cloud", "Share") {
                                    action = ShellAction::QuickSharePath {
                                        scope_kind: "item".into(), target_path: item.file_path.clone().into(),
                                    };
                                } else if row(menu, "check", if watched { "Mark unwatched" } else { "Mark watched" }) {
                                    action = if let Some(s) = series {
                                        ShellAction::MarkSeriesWatched {
                                            series_key: s.series_key.clone(), mark_watched: !watched,
                                        }
                                    } else {
                                        ShellAction::MarkMovieWatched {
                                            fingerprint: item.fingerprint.clone(), duration: item.duration, watched: !watched,
                                        }
                                    };
                                } else if row(menu, "nav.history", crate::tr("History")) {
                                    state.history_search = title.clone();
                                    action = ShellAction::SelectNav(crate::shell_state::NavItem::History);
                                    close = true;
                                } else if std::path::Path::new(&item.file_path).is_absolute()
                                    && row(menu, "folder-open", if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" }) {
                                    action = ShellAction::OpenInExplorer(item.file_path.clone().into());
                                } else if row(menu, "info", "File info") {
                                    file_info = Some(item.fingerprint.clone());
                                } else if row(menu, "fix-match", "Change TMDB…") {
                                    action = ShellAction::ChangeTmdb(item.fingerprint.clone());
                                    close = true;
                                } else if row(menu, "trash", "Remove from library") {
                                    action = ShellAction::RemoveFromLibrary(item.fingerprint.clone());
                                    close = true;
                                } else {
                                    return;
                                }
                                menu.close();
                            });
                        } else {
                            crate::media_pages::detail_menu(
                                ui,
                                &item.fingerprint,
                                series.is_none().then(|| {
                                    (
                                        item,
                                        positions
                                            .get(&item.fingerprint)
                                            .is_some_and(|p| p.completed),
                                    )
                                }),
                                &mut file_info,
                                &mut action,
                            );
                        }
                        if let Some(index) = strip {
                            let bounds = Rect::from_min_max(pos2(left - 4., button.center().y - 23.),
                                pos2(ui.min_rect().right() + 4., button.center().y + 23.));
                            ui.painter().set(index, egui::Shape::rect_filled(bounds, 23, crate::more::LIST_BG));
                        }
                    }
                }

                if !animating && source_rank(item) > 0 {
                    let rect =
                        Rect::from_center_size(r.right_bottom() - vec2(34., 34.), Vec2::splat(36.));
                    let button = ui
                        .interact(rect, ui.scope_id().with("preview-mute"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter()
                        .circle_filled(rect.center(), 18., Color32::from_black_alpha(130));
                    crate::icons::paint_asset(
                        ui.painter(),
                        rect.shrink(9.),
                        if state.hero_preview_muted {
                            "speaker-simple-slash"
                        } else {
                            "speaker-simple-high"
                        },
                        Color32::WHITE,
                    );
                    if button
                        .on_hover_text(if state.hero_preview_muted {
                            "Unmute preview"
                        } else {
                            "Mute preview"
                        })
                        .clicked()
                    {
                        state.hero_preview_muted = !state.hero_preview_muted;
                    }
                }
                if animating {
                    return;
                }

                let padding = if width > 600. { 40 } else { 18 };
                Frame::NONE
                    .inner_margin(Margin::symmetric(padding, 18))
                    .show(ui, |ui| {
                        ui.set_width(width - 2. * padding as f32);
                        ui.spacing_mut().item_spacing.y = 12.;
                        let resume_secs = start(item, positions);
                        let continuing =
                            series.is_some_and(|s| preview.is_some() || s.watched_count > 0) || resume_secs > 0.;
                        let episode = info.and_then(|i| {
                            i.episode_details
                                .get(&(item.season_number?, item.episode_number?))
                        });
                        let summary = |ui: &mut Ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8., 6.);
                                if let Some(i) = info {
                                    if let Some(v) = state.display_rating(i) {
                                        ui.label(
                                            RichText::new(format!("★ {v:.1}"))
                                                .color(GREEN)
                                                .size(14.)
                                                .strong(),
                                        );
                                    }
                                    if !i.release_year.is_empty() {
                                        ui.label(
                                            RichText::new(&i.release_year)
                                                .color(Color32::from_gray(205))
                                                .size(14.),
                                        );
                                    }
                                    if !i.certification.is_empty() {
                                        tech_pill(ui, &i.certification, false);
                                    }
                                }
                                if let Some(s) = series {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} Season{}",
                                            s.season_count,
                                            if s.season_count == 1 { "" } else { "s" }
                                        ))
                                        .color(Color32::from_gray(205))
                                        .size(14.),
                                    );
                                } else if item.duration > 0. {
                                    ui.label(
                                        RichText::new(crate::view_models::format_duration_compact(
                                            item.duration,
                                        ))
                                        .color(Color32::from_gray(205))
                                        .size(14.),
                                    );
                                }
                                if let Some(height) = item.height {
                                    tech_pill(
                                        ui,
                                        match height {
                                            2160.. => "4K UHD",
                                            720.. => "HD",
                                            _ => "SD",
                                        },
                                        false,
                                    );
                                }
                                if item.is_hdr {
                                    tech_pill(ui, "HDR", true);
                                }
                                let (source, color) = availability(Some(item));
                                ui.label(RichText::new(source).color(color).size(13.).strong());
                                if series.is_some() && continuing {
                                    if let (Some(sn), Some(en)) =
                                        (item.season_number, item.episode_number)
                                    {
                                        ui.label(
                                            RichText::new(format!("S{sn} · E{en}"))
                                                .color(Color32::from_gray(215))
                                                .size(13.)
                                                .strong(),
                                        );
                                    }
                                }
                                if positions
                                    .get(&item.fingerprint)
                                    .is_some_and(|p| p.completed)
                                {
                                    ui.label(RichText::new("Watched").color(GREEN).size(13.));
                                }
                            });
                            if let Some(next) = info
                                .and_then(|i| i.next_episode_to_air.as_ref())
                                .filter(|n| crate::media_pages::is_air_date_future(&n.air_date))
                            {
                                ui.label(
                                    RichText::new(format!(
                                        "Next episode   S{} · E{}   —   {}",
                                        next.season,
                                        next.episode,
                                        air_date(&next.air_date)
                                    ))
                                    .size(13.5)
                                    .color(BLUE)
                                    .strong(),
                                );
                            }
                            if continuing {
                                if let Some(ep) = episode.filter(|e| !e.title.is_empty()) {
                                    ui.label(RichText::new(&ep.title).size(16.).strong());
                                }
                                let duration = item.duration.max(positions.get(&item.fingerprint).map_or(0., |p| p.duration_secs)).max(
                                    episode.and_then(|e| e.runtime_mins).unwrap_or(0) as f64 * 60.,
                                );
                                if resume_secs > 0. && duration > resume_secs {
                                    ui.horizontal(|ui| {
                                        let (bar, _) = ui.allocate_exact_size(
                                            vec2((ui.available_width() - 100.).max(60.), 12.),
                                            Sense::hover(),
                                        );
                                        ui.painter().hline(
                                            bar.x_range(),
                                            bar.center().y,
                                            Stroke::new(3., Color32::from_gray(70)),
                                        );
                                        ui.painter().hline(
                                            bar.left()
                                                ..=bar.left()
                                                    + bar.width()
                                                        * (resume_secs / duration).clamp(0., 1.)
                                                            as f32,
                                            bar.center().y,
                                            Stroke::new(3., Color32::from_rgb(229, 9, 20)),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{}m left",
                                                ((duration - resume_secs) / 60.).ceil() as u32
                                            ))
                                            .size(13.)
                                            .color(MUTED),
                                        );
                                    });
                                }
                            }
                            let overview = episode
                                .filter(|_| continuing)
                                .map(|e| e.overview.as_str())
                                .filter(|s| !s.is_empty())
                                .or_else(|| info.map(|i| i.overview.as_str()))
                                .unwrap_or("");
                            if !overview.is_empty() {
                                let mut job = text::LayoutJob::simple(
                                    overview.into(),
                                    FontId::proportional(15.),
                                    Color32::from_gray(236),
                                    ui.available_width(),
                                );
                                job.wrap.max_rows = 4;
                                ui.label(job).on_hover_text(overview);
                            } else if pending && info.is_none() {
                                for fraction in [0.60, 0.58, 0.41] {
                                    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width() * fraction, 16.), Sense::hover());
                                    crate::motion::skeleton_rad(ui, line, 3., reduced);
                                }
                            }
                        };
                        if let Some(i) = info.filter(|i| {
                            width > 620.
                                && (!i.cast.is_empty()
                                    || !i.genres.is_empty()
                                    || !i.directors.is_empty())
                        }) {
                            let left = ui.available_width() * 0.62;
                            ui.horizontal_top(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(left);
                                    summary(ui);
                                });
                                ui.add_space(24.);
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 8.;
                                    credits(ui, i, 4);
                                });
                            });
                        } else {
                            summary(ui);
                        }

                        if let Some(s) = series {
                            ui.add_space(22.);
                            episodes(ui, s, info, &mut selection, positions, cache, &mut action);
                        }

                        ui.add_space(22.);
                        if let Some(p) = &preview {
                            p.titles(ui, &mut selection);
                        }
                        similar(
                            ui,
                            state,
                            &tokens,
                            positions,
                            cache,
                            item,
                            series,
                            info,
                            &mut action,
                        );

                        ui.add_space(24.);
                        ui.label(
                            RichText::new(format!("About {title}"))
                                .size(20.)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(8.);
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.y = 10.;
                            if let Some(i) = info {
                                credits(ui, i, usize::MAX);
                                field(ui, "Maturity rating", &i.certification);
                                field(ui, "Regions", &i.regions.join(", "));
                                field(ui, "Status", &i.status);
                            }
                            field(
                                ui,
                                "Video",
                                &[
                                    item.width
                                        .zip(item.height)
                                        .map(|(w, h)| format!("{w} × {h}")),
                                    item.video_codec.clone(),
                                ]
                                .into_iter()
                                .flatten()
                                .collect::<Vec<_>>()
                                .join(" · "),
                            );
                            field(ui, crate::tr("Audio"), item.audio_codec.as_deref().unwrap_or_default());
                            field(
                                ui,
                                "File",
                                std::path::Path::new(&item.file_path)
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .filter(|_| {
                                        !crate::media_pages::card_is_remote(&item.file_path)
                                    })
                                    .unwrap_or(&title),
                            );
                        });
                        ui.add_space(20.);
                    });
            });

            if !animating {
                selection.scroll_y = scrolled.state.clamped_offset().y;
            }
            if !animating {
                ctx.data_mut(|d| d.insert_temp(Id::unique("nf_detail_preview"), true));
                crate::showcase::previews(ui, state, cache, &mut action);
                ctx.data_mut(|d| d.remove::<bool>(Id::unique("nf_detail_preview")));

                if selection.previous.is_some() {
                    let r = Rect::from_center_size(origin + vec2(34., 34.), Vec2::splat(36.));
                    let b = ui
                        .interact(r, ui.scope_id().with("previous-title"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().circle_filled(
                        r.center(),
                        18.,
                        if b.hovered() {
                            Color32::from_gray(58)
                        } else {
                            Color32::from_rgba_unmultiplied(24, 24, 24, 220)
                        },
                    );
                    crate::icons::paint_asset(ui.painter(), r.shrink(9.), "back", Color32::WHITE);
                    back = b.on_hover_text(crate::tr("Back")).clicked();
                }
                close |= close_button(ui, origin, modal_rect);
            }
        });

    if let Some(fp) = file_info {
        state.selected_media_info = Some(fp);
    }

    let movie_click = ctx.data_mut(|d| d.remove_temp::<String>(Id::unique("library_movie")));
    ctx.data_mut(|d| d.remove::<Rect>(Id::unique("library_detail_origin")));
    let replaced = state.netflix_detail.take().or_else(|| {
        if let Some(key) = state.selected_series.take() {
            Some(Selection::new(
                "",
                Some(&key),
                state.selected_series_season.take(),
            ))
        } else {
            movie_click.map(|fp| {
                let key = state
                    .library_cache
                    .series
                    .iter()
                    .find(|s| s.episodes.iter().any(|m| m.fingerprint == fp))
                    .map(|s| s.series_key.as_str());
                Selection::new(&fp, key, None)
            })
        }
    });

    let should_close = close || modal.should_close();
    if selection.closing.is_some() {
        if ease > 0. {
            state.netflix_detail = Some(selection);
        } else {
            crate::showcase::dismiss_preview(ctx);
        }
        ctx.request_repaint();
    } else if !should_close
        && state.selected_media_info.is_none()
        && !matches!(
            action,
            ShellAction::MapEpisode(_)
                | ShellAction::OpenAddToPlaylistModal(_)
                | ShellAction::PlayMediaFromMiniBar { .. }
                | ShellAction::PlayMedia(_)
        )
    {
        if back {
            state.netflix_detail = selection.previous.map(|mut prev| {
                prev.restore_scroll = true;
                prev.opened = Some(now - 1.);
                prev.closing = None;
                *prev
            });
            crate::showcase::dismiss_preview(ctx);
        } else if let Some(mut target) = replaced {
            if target.fp == selection.fp && target.series == selection.series {
                state.netflix_detail = Some(selection);
            } else {
                let mut ancestor = selection.previous.as_deref();
                let mut depth = 0;
                while let Some(parent) = ancestor {
                    depth += 1;
                    if parent.fp == target.fp && parent.series == target.series {
                        break;
                    }
                    ancestor = parent.previous.as_deref();
                }
                if ancestor.is_some() {
                    for _ in 0..depth {
                        selection = *selection.previous.take().unwrap();
                    }
                    selection.restore_scroll = true;
                    selection.opened = Some(now - 1.);
                    selection.closing = None;
                    state.netflix_detail = Some(selection);
                } else {
                    target.origin = None;
                    target.opened = None;
                    target.closing = None;
                    target.previous = Some(Box::new(selection));
                    state.netflix_detail = Some(target);
                }
                crate::showcase::dismiss_preview(ctx);
                crate::hero_preview::take_overlay(ctx);
            }
        } else {
            state.netflix_detail = Some(selection);
        }
    } else if should_close && return_rect.is_some() && !state.settings_reduce_motion {
        selection.closing = Some(now);
        state.netflix_detail = Some(selection);
        crate::showcase::dismiss_preview(ctx);
        ctx.request_repaint();
    } else {
        crate::showcase::dismiss_preview(ctx);
        ctx.request_repaint();
    }
    action
}

fn field(ui: &mut Ui, name: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    let mut job = text::LayoutJob::default();
    for (s, c) in [
        (format!("{name}: "), LABEL_MUTED),
        (value.into(), Color32::from_gray(224)),
    ] {
        job.append(&s, 0., TextFormat::simple(FontId::proportional(13.5), c));
    }
    ui.label(job);
}

fn credits(ui: &mut Ui, i: &TmdbSeriesInfo, limit: usize) {
    field(
        ui,
        "Cast",
        &i.cast
            .iter()
            .take(limit)
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    );
    field(ui, "Genres", &i.genres.join(", "));
    field(ui, "Directed by", &i.directors.join(", "));
}

fn episodes(
    ui: &mut Ui,
    s: &SeriesCardViewModel,
    info: Option<&TmdbSeriesInfo>,
    sel: &mut Selection,
    positions: &Positions,
    cache: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let mut seasons = BTreeSet::new();
    let mut local: HashMap<(u32, u32), &MediaItem> = HashMap::new();
    for ep in &s.episodes {
        let parsed = if ep.season_number.is_none() || ep.episode_number.is_none() {
            crate::media_pages::parse_sxxexx_from_filename(&ep.file_path)
        } else {
            None
        };
        let sn = ep
            .season_number
            .or_else(|| parsed.map(|v| v.0))
            .unwrap_or(1);
        seasons.insert(sn);
        if crate::view_models::needs_episode_mapping(ep) {
            if ui.button(format!("Map episode · {}", ep.title)).clicked() {
                *action = ShellAction::MapEpisode(ep.fingerprint.clone());
            }
            continue;
        }
        let en = ep
            .episode_number
            .or_else(|| parsed.map(|v| v.1))
            .unwrap_or(1);
        let slot = local.entry((sn, en)).or_insert(ep);
        if source_rank(ep) > source_rank(slot) {
            *slot = ep;
        }
    }
    let upcoming = info.and_then(|i| i.next_episode_to_air.as_ref());
    if let Some(i) = info {
        seasons.extend(i.season_episode_counts.keys().copied());
        seasons.extend(i.episode_details.keys().map(|k| k.0));
        if let Some(next) = upcoming {
            seasons.insert(next.season);
        }
    }
    let mut season = sel
        .season
        .or_else(|| s.next_episode_item.as_ref()?.season_number)
        .filter(|sn| seasons.contains(sn))
        .unwrap_or_else(|| seasons.first().copied().unwrap_or(1));
    let count_for = |sn: u32| {
        let known = info
            .and_then(|i| i.season_episode_counts.get(&sn))
            .copied()
            .unwrap_or(0);
        let meta = info
            .into_iter()
            .flat_map(|i| i.episode_details.keys().chain(i.episode_titles.keys()));
        local
            .keys()
            .chain(meta)
            .filter(|k| k.0 == sn)
            .map(|k| k.1)
            .max()
            .unwrap_or(0)
            .max(known)
            .max(upcoming.filter(|n| n.season == sn).map_or(0, |n| n.episode))
    };

    let can_queue = |episode: &MediaItem| !episode.is_missing && !episode.file_path.is_empty();
    if !sel.queue_selection.is_empty() {
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("Add selected to queue ({})", sel.queue_selection.len())).clicked() {
                *action = ShellAction::EnqueueMedia(s.episodes.iter()
                    .filter(|ep| can_queue(ep) && sel.queue_selection.contains(&ep.fingerprint))
                    .map(|ep| ep.file_path.clone().into()).collect());
                sel.queue_selection.clear();
            }
            if ui.button("Clear selection").clicked() { sel.queue_selection.clear(); }
        });
    }
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Episodes")
                .size(20.)
                .strong()
                .color(Color32::WHITE),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            season_picker(ui, &mut season, &mut sel.all_seasons, &seasons, count_for);
        });
    });
    ui.add_space(6.);
    sel.season = Some(season);
    let mut entries: Vec<(u32, u32)> = Vec::new();
    if sel.all_seasons {
        for &sn in &seasons {
            for n in 1..=count_for(sn) {
                entries.push((sn, n));
            }
        }
    } else {
        for n in 1..=count_for(season) {
            entries.push((season, n));
        }
    }
    let total = entries.len();
    let shown = if sel.show_all_episodes {
        total
    } else {
        total.min(10)
    };
    ui.spacing_mut().item_spacing.y = 0.;
    let width = ui.available_width();
    let (list, _) = ui.allocate_exact_size(vec2(width, ROW * shown as f32), Sense::hover());
    let first = ((ui.clip_rect().top() - list.top()) / ROW).floor().max(0.) as usize;
    let end = ((ui.clip_rect().bottom() - list.top()) / ROW)
        .ceil()
        .max(0.) as usize;
    for idx in first..end.min(shown) {
        let (sn, n) = entries[idx];
        let file = local.get(&(sn, n)).copied();
        let ep = file.filter(|e| source_rank(e) > 0);
        let next = upcoming.filter(|e| e.season == sn && e.episode == n);
        let detail = info.and_then(|i| i.episode_details.get(&(sn, n)));
        let r = Rect::from_min_size(list.min + vec2(0., ROW * idx as f32), vec2(width, ROW));
        let mut r = r;
        if let Some(e) = ep.filter(|e| can_queue(e)) {
            let rect = Rect::from_center_size(r.right_center() - vec2(19., 0.), Vec2::splat(34.));
            let selected = sel.queue_selection.contains(&e.fingerprint);
            let toggle = ui.interact(rect, ui.scope_id().with(("queue-select", sn, n)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if toggle.hovered() { ui.painter().circle_filled(rect.center(), 16., crate::more::HOVER); }
            crate::icons::paint_asset(ui.painter(), rect.shrink(7.), if selected { "check" } else { "plus" }, Color32::WHITE);
            if toggle.on_hover_text(if selected { "Deselect episode" } else { "Select for queue" }).clicked() {
                if selected { sel.queue_selection.remove(&e.fingerprint); }
                else { sel.queue_selection.insert(e.fingerprint.clone()); }
            }
            r.max.x -= 38.;
        }
        let resp = ui.interact(
            r,
            ui.scope_id().with((&s.series_key, sn, n)),
            if ep.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let p = ui.painter();
        let hot = resp.hovered() && ep.is_some();
        if hot {
            p.rect_filled(r, 6, Color32::from_gray(32));
        }
        p.hline(
            r.x_range(),
            r.bottom(),
            Stroke::new(1., Color32::from_gray(44)),
        );
        p.text(
            r.left_center() + vec2(20., 0.),
            Align2::CENTER_CENTER,
            if sel.all_seasons {
                format!("{sn}.{n}")
            } else {
                format!("{n}")
            },
            FontId::proportional(if sel.all_seasons { 15. } else { 20. }),
            MUTED,
        );
        let w = (width * 0.25).min(126.);
        let thumb = Rect::from_center_size(
            r.left_center() + vec2(44. + w / 2., 0.),
            vec2(w, w * 0.5625),
        );
        p.rect_filled(thumb, 4, Color32::from_gray(40));
        let path = crate::media_pages::still(ui, detail.and_then(|d| d.still_path.as_deref()))
            .or_else(|| crate::media_pages::thumbnail_path(&ep?.fingerprint));
        if let Some(t) = path
            .and_then(|path| cache.get_or_request(ui.ctx(), &path.to_string_lossy(), Some(&path)))
        {
            crate::design_tokens::paint_cover_image(ui, t, thumb, CornerRadius::same(4));
        }
        let x = thumb.right() + 14.;
        let duration = detail.and_then(|d| d.runtime_mins).or_else(|| {
            ep.filter(|e| e.duration > 0.)
                .map(|e| (e.duration / 60.).round() as u32)
        });
        if let Some(min) = duration {
            p.text(
                r.right_top() + vec2(-8., 18.),
                Align2::RIGHT_TOP,
                format!("{min}m"),
                FontId::proportional(13.),
                MUTED,
            );
        }
        let title = detail
            .map(|d| &d.title)
            .filter(|t| !t.is_empty())
            .or_else(|| next.map(|e| &e.title).filter(|t| !t.is_empty()))
            .or_else(|| info?.episode_titles.get(&(sn, n)))
            .cloned()
            .unwrap_or_else(|| format!("Episode {n}"));
        let font = FontId::proportional(15.);
        p.text(
            pos2(x, r.top() + 17.),
            Align2::LEFT_TOP,
            crate::ui_helpers::truncate_text_exact(
                p,
                &title,
                font.clone(),
                (r.right() - x - 54.).max(2.),
            ),
            font,
            Color32::WHITE,
        );
        let desc = detail
            .map(|d| d.overview.as_str())
            .filter(|o| !o.is_empty())
            .unwrap_or("No description available.");
        let date = detail
            .map(|d| d.air_date.as_str())
            .filter(|d| !d.is_empty())
            .or_else(|| next.map(|e| e.air_date.as_str()))
            .unwrap_or("");
        let future = crate::media_pages::is_air_date_future(date);
        let (label, ink) = if ep.is_none() && future {
            ("Upcoming", BLUE)
        } else {
            availability(file)
        };
        let left = pos2(x, r.top() + 42.);
        let status = p.text(
            left,
            Align2::LEFT_TOP,
            label,
            FontId::proportional(13.),
            ink,
        );
        let watched = file
            .and_then(|e| positions.get(&e.fingerprint))
            .is_some_and(|p| p.completed);
        let mut facts = Vec::new();
        if watched {
            facts.push("Watched".to_string());
        }
        if !date.is_empty() {
            facts.push(if future {
                format!("Airs {}", air_date(date))
            } else {
                air_date(date)
            });
        }
        if !facts.is_empty() {
            let font = FontId::proportional(13.);
            let text = crate::ui_helpers::truncate_text_exact(
                p,
                &facts.join("   ·   "),
                font.clone(),
                (r.right() - status.right() - 22.).max(1.),
            );
            p.text(
                status.right_top() + vec2(14., 0.),
                Align2::LEFT_TOP,
                text,
                font,
                if future {
                    BLUE
                } else {
                    Color32::from_gray(212)
                },
            );
        }
        let mut job = text::LayoutJob::simple(
            desc.into(),
            FontId::proportional(13.),
            MUTED,
            (r.right() - x - 10.).max(1.),
        );
        job.wrap.max_rows = 2;
        let g = p.layout_job(job);
        let truncated = g.elided;
        p.galley(pos2(x, r.top() + 65.), g, MUTED);
        if let Some(e) = ep {
            let sec = start(e, positions);
            if let Some(ratio) = positions
                .get(&e.fingerprint)
                .and_then(|pos| episode_progress(e, pos))
            {
                p.hline(
                    thumb.left()..=thumb.left() + w * ratio,
                    thumb.bottom(),
                    Stroke::new(3., Color32::RED),
                );
            }
            if resp.clicked() {
                *action = play(e, sec);
            }
            if hot {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
        }
        if truncated {
            resp.on_hover_text(desc);
        }
    }
    if total > 10 && !sel.show_all_episodes {
        let (bar, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
        let btn_rect = Rect::from_center_size(bar.center(), Vec2::splat(34.));
        let btn = ui
            .interact(btn_rect, ui.scope_id().with("show_all_eps"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("Show all {total} episodes"));
        let p = ui.painter();
        p.hline(
            bar.x_range(),
            bar.center().y,
            Stroke::new(1., Color32::from_gray(44)),
        );
        p.circle_filled(
            btn_rect.center(),
            17.,
            if btn.hovered() {
                Color32::from_gray(56)
            } else {
                BG
            },
        );
        p.circle_stroke(
            btn_rect.center(),
            17.,
            Stroke::new(1.2, Color32::from_gray(120)),
        );
        crate::icons::paint_asset(p, btn_rect.shrink(8.), "caret-down", Color32::WHITE);
        if btn.clicked() {
            sel.show_all_episodes = true;
        }
    }
}

#[derive(Clone)]
enum SimilarTarget {
    Movie(crate::view_models::MovieCardViewModel),
    Series(SeriesCardViewModel),
}

#[allow(clippy::too_many_arguments)]
fn similar(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    positions: &Positions,
    cache: &mut LruTextureCache,
    item: &MediaItem,
    series: Option<&SeriesCardViewModel>,
    info: Option<&TmdbSeriesInfo>,
    action: &mut ShellAction,
) {
    if info.is_none_or(|i| i.genres.is_empty()) {
        return;
    }
    let current_fp = item.fingerprint.clone();
    let current_series = series.map(|s| s.series_key.clone());
    let mut matches: Vec<SimilarTarget> = Vec::new();
    for m in state.library_cache.movies.iter() {
        if m.primary_fingerprint == current_fp {
            continue;
        }
        if info
            .zip(crate::title_art::info(state, &m.primary_fingerprint, None))
            .is_some_and(|(a, b)| a.genres.iter().any(|g| b.genres.contains(g)))
        {
            matches.push(SimilarTarget::Movie(m.clone()));
            if matches.len() >= 9 {
                break;
            }
        }
    }
    if matches.len() < 9 {
        for s in state.library_cache.series.iter() {
            if current_series.as_deref() == Some(s.series_key.as_str()) {
                continue;
            }
            if info
                .zip(crate::title_art::info(
                    state,
                    &s.primary_fingerprint,
                    Some(&s.series_key),
                ))
                .is_some_and(|(a, b)| a.genres.iter().any(|g| b.genres.contains(g)))
            {
                matches.push(SimilarTarget::Series(s.clone()));
                if matches.len() >= 9 {
                    break;
                }
            }
        }
    }
    if matches.is_empty() {
        return;
    }

    ui.label(
        RichText::new("More Like This")
            .size(20.)
            .strong()
            .color(Color32::WHITE),
    );
    ui.add_space(10.);

    let gap = 16.;
    let cols = (ui.available_width() / 220.).floor().clamp(1., 3.) as usize;
    let width = (ui.available_width() - (cols.saturating_sub(1) as f32) * gap) / cols as f32;
    let art_h = (width * 0.5625).round();
    let card_h = art_h + 156.;

    let saved_tab = state.library_tab;
    state.library_tab = LibraryTab::Movies;
    for row_items in matches.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for entry in row_items {
                let (card_rect, _) = ui.allocate_exact_size(vec2(width, card_h), Sense::hover());
                if !ui.is_rect_visible(card_rect) {
                    continue;
                }
                ui.painter()
                    .rect_filled(card_rect, 10, Color32::from_gray(44));
                let (fp, key, year, runtime) = match entry {
                    SimilarTarget::Movie(m) => (
                        m.primary_fingerprint.as_str(),
                        None,
                        m.year.map(|y| y.to_string()).unwrap_or_default(),
                        crate::view_models::format_duration_compact(m.duration_secs),
                    ),
                    SimilarTarget::Series(s) => (
                        s.primary_fingerprint.as_str(),
                        Some(s.series_key.as_str()),
                        s.year.map(|y| y.to_string()).unwrap_or_default(),
                        format!("{} seasons", s.season_count),
                    ),
                };
                match entry {
                    SimilarTarget::Movie(movie) => {
                        render_netflix_movie_card(
                            ui, card_rect, art_h, false, false, movie, state, tokens, cache, action,
                        );
                    }
                    SimilarTarget::Series(s) => {
                        render_netflix_series_card(
                            ui, card_rect, art_h, false, false, s, positions, state, tokens, cache, action,
                        );
                    }
                }
                let name = match entry {
                    SimilarTarget::Movie(m) => m.display_title.as_str(),
                    SimilarTarget::Series(s) => s.title.as_str(),
                };
                let title_rect =
                    Rect::from_min_size(card_rect.min + vec2(0., art_h), vec2(width, 40.));

                let font = FontId::proportional(14.);
                ui.painter().text(
                    title_rect.left_center() + vec2(12., 0.),
                    Align2::LEFT_CENTER,
                    crate::ui_helpers::truncate_text_exact(
                        ui.painter(),
                        name,
                        font.clone(),
                        width - 58.,
                    ),
                    font,
                    Color32::WHITE,
                );
                let info = crate::title_art::info(state, fp, key);
                let rating = info
                    .and_then(|i| state.display_rating(i))
                    .map(|v| format!("★ {v:.1}   "))
                    .unwrap_or_default();
                let text_rect = Rect::from_min_max(
                    card_rect.min + vec2(12., art_h + 42.),
                    card_rect.max - vec2(12., 10.),
                );
                let mut text_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(text_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                text_ui.shrink_clip_rect(text_rect);
                text_ui.label(
                    RichText::new(format!("{rating}{year}  ·  {runtime}"))
                        .size(12.)
                        .color(Color32::from_gray(215)),
                );
                if let Some(info) = info {
                    let mut job = text::LayoutJob::simple(
                        info.overview.clone(),
                        FontId::proportional(13.),
                        Color32::from_gray(190),
                        text_ui.available_width(),
                    );
                    job.wrap.max_rows = 4;
                    text_ui.add(Label::new(job).wrap());
                }
                let add = Rect::from_center_size(
                    pos2(card_rect.right() - 25., card_rect.top() + art_h + 19.),
                    Vec2::splat(30.),
                );
                let b = ui
                    .interact(
                        add,
                        ui.scope_id().with(("recommendation-add", fp)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().circle_filled(
                    add.center(),
                    15.,
                    Color32::from_gray(if b.hovered() { 75 } else { 44 }),
                );
                ui.painter()
                    .circle_stroke(add.center(), 15., Stroke::new(1., MUTED));
                let saved = state.favourites.contains(fp);
                crate::icons::paint_asset(
                    ui.painter(),
                    add.shrink(7.),
                    if saved { "check" } else { "plus" },
                    Color32::WHITE,
                );
                if b.on_hover_text(if saved {
                    "Remove from My List"
                } else {
                    "Add to My List"
                })
                .clicked()
                {
                    *action = ShellAction::ToggleFavourite(fp.into());
                }
            }
        });
        ui.add_space(16.);
    }
    state.library_tab = saved_tab;
}

fn source_rank(item: &MediaItem) -> u8 {
    if item.is_missing || item.file_path.is_empty() {
        0
    } else if crate::media_pages::card_is_remote(&item.file_path) {
        1
    } else {
        2
    }
}

fn availability(file: Option<&MediaItem>) -> (&'static str, Color32) {
    match file.map(source_rank).unwrap_or(0) {
        2 => ("Available", GREEN),
        1 => ("Remote", BLUE),
        _ => ("Unavailable", MUTED),
    }
}

fn air_date(date: &str) -> String {
    let trimmed = date.trim();
    if let Ok(parsed) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return parsed.format("%b %-d, %Y").to_string();
    }
    trimmed.to_string()
}

fn episode_progress(item: &MediaItem, pos: &PlaybackPosition) -> Option<f32> {
    if pos.completed {
        return Some(1.);
    }
    if pos.position_secs <= 5.0 {
        return None;
    }
    let d = item.duration.max(pos.duration_secs).max(1.0);
    Some(((pos.position_secs / d) as f32).clamp(0.0, 1.0))
}

fn season_picker(
    ui: &mut Ui,
    season: &mut u32,
    all_seasons: &mut bool,
    seasons: &BTreeSet<u32>,
    count_for: impl Fn(u32) -> u32,
) {
    let list: Vec<u32> = seasons.iter().copied().collect();
    let label_for = |sn: u32| {
        let base = if sn == 0 {
            "Specials".to_string()
        } else {
            format!("Season {sn}")
        };
        let count = count_for(sn);
        if count > 0 {
            format!("{base} ({count})")
        } else {
            base
        }
    };
    let current = if *all_seasons {
        "See All Episodes".to_string()
    } else {
        label_for(*season)
    };
    if !list.is_empty() {
        let mut labels: Vec<String> = list.iter().copied().map(label_for).collect();
        labels.push("See All Episodes".to_string());
        let choices: Vec<&str> = labels.iter().map(String::as_str).collect();
        if let Some(idx) = crate::cnx_kit::cnx_select(
            ui,
            ui.scope_id().with("netflix_season"),
            190.,
            34.,
            &current,
            &choices,
            false,
        ) {
            if idx < list.len() {
                *all_seasons = false;
                *season = list[idx];
            } else {
                *all_seasons = true;
            }
        }
    } else {
        ui.label(RichText::new(current).size(15.).strong().color(MUTED));
    }
}

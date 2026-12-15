
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, OnceLock};
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use parking_lot::RwLock;
use valor_core::models::{HistoryEntry, MediaItem, PlaybackPosition, WatchSession};

use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::shell_tokens::{spacing, typography, ShellTokens};
use crate::texture_cache::LruTextureCache;
use crate::ui_helpers::sub_divider;
use crate::view_models::{
    FilterPill, LibraryTab, MovieCardViewModel, SeriesCardViewModel,
};

pub static STILL_FETCH: OnceLock<std::sync::mpsc::SyncSender<String>> = OnceLock::new();

pub fn still_path_for(image: &str) -> Option<PathBuf> {
    let name = image.strip_prefix('/')?;
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) { return None; }
    Some(cached_thumbnail_dir()?.join("tmdb").join(format!("episode-0-w500-{name}")))
}

pub(crate) fn still(ui: &Ui, image: Option<&str>) -> Option<PathBuf> {
    let image = image?;
    let path = still_path_for(image)?;
    if path.is_file() { return Some(path); }
    request_still_fetch(ui, image);
    None
}

/// Kick off the background TMDB still download for `image` (a
/// `/…​.jpg` still_path) if it isn't on disk yet. Used by the player
/// panels so episode thumbnails fetched from TMDB actually arrive.
pub fn request_still_fetch(ui: &Ui, image: &str) {
    let Some(path) = still_path_for(image) else { return };
    if path.is_file() { return; }
    let id = egui::Id::new(("still_fetch_req", image));
    let age = ui.ctx().data(|d| d.get_temp::<Instant>(id)).map(|t| t.elapsed());
    if age.is_none_or(|t| t.as_secs() > 90) {
        if let Some(tx) = STILL_FETCH.get() {
            if tx.try_send(image.to_owned()).is_ok() {
                ui.ctx().data_mut(|d| d.insert_temp(id, Instant::now()));
            }
        }
    }
    if age.is_none_or(|t| t.as_secs() < 60) {
        ui.ctx().request_repaint_after(Duration::from_millis(400));
    }
}

pub fn cached_thumbnail_dir() -> Option<&'static PathBuf> {
    static THUMB_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    THUMB_DIR
        .get_or_init(|| {
            directories::ProjectDirs::from("com", "valor", "Valor")
                .map(|d| d.cache_dir().join("thumbnails"))
        })
        .as_ref()
}

struct ThumbDirIndex {
    valid_stems: HashSet<String>,
    initialized: bool,
    last_refresh: Instant,
}

static THUMB_INDEX: LazyLock<RwLock<ThumbDirIndex>> = LazyLock::new(|| {
    RwLock::new(ThumbDirIndex {
        valid_stems: HashSet::new(),
        initialized: false,
        last_refresh: Instant::now() - Duration::from_secs(60),
    })
});
static THUMB_SCAN_RUNNING: AtomicBool = AtomicBool::new(false);

fn scan_thumbnail_dir_into_index(dir: &PathBuf) {
    let mut stems = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg")) {
                if let Ok(meta) = entry.metadata() {
                    let len = meta.len();
                    if len != 6146 && len != 6479 && len != 14276 && len >= 1200 {
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            stems.insert(stem.to_string());
                        }
                    }
                }
            }
        }
    }
    let mut guard = THUMB_INDEX.write();
    guard.valid_stems = stems;
    guard.initialized = true;
    guard.last_refresh = Instant::now();
    THUMB_SCAN_RUNNING.store(false, Ordering::Release);
}

pub fn register_thumbnail_ready(fingerprint: &str) {
    if fingerprint.is_empty() {
        return;
    }
    THUMB_INDEX
        .write()
        .valid_stems
        .insert(fingerprint.to_string());
}

pub fn thumbnail_path(fingerprint: &str) -> Option<PathBuf> {
    if fingerprint.is_empty() {
        return None;
    }
    let dir = cached_thumbnail_dir()?;
    {
        let idx = THUMB_INDEX.read();
        if idx.valid_stems.contains(fingerprint) {
            return Some(dir.join(format!("{fingerprint}.jpg")));
        }
        if idx.initialized && idx.last_refresh.elapsed() < Duration::from_secs(5) {
            return None;
        }
    }
    if !THUMB_SCAN_RUNNING.swap(true, Ordering::AcqRel) {
        let dir_clone = dir.clone();
        let _ = std::thread::Builder::new()
            .name("valor-thumb-index".into())
            .spawn(move || scan_thumbnail_dir_into_index(&dir_clone));
    }
    None
}

#[allow(dead_code)]
fn card_frame(tokens: &ShellTokens) -> Frame {
    Frame::new()
        .fill(tokens.card_fill)
        .stroke(Stroke::new(1.0, tokens.divider))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(12.0)
}

#[allow(dead_code)]
fn history_card_frame(tokens: &ShellTokens) -> Frame {
    Frame::new()
        .fill(tokens.card_fill)
        .stroke(Stroke::new(1.0, tokens.divider))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(18.0)
}

fn sample_history_sessions() -> Vec<WatchSession> {
    let now = chrono::Utc::now();
    [
        ("The Blue Road", "S1E1", 1, 0.0, 1372.0, false, false, 0.0),
        ("Liar Game", "S1E7", 2, 0.0, 1320.0, true, true, 0.0),
        ("Liar Game", "S1E5", 3, 0.0, 1320.0, true, true, 3.5),
        ("Liar Game", "S1E4", 4, 0.0, 1380.0, true, true, 3.0),
        ("Video", "", 5, 0.0, 180.0, false, false, 0.0),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(index, (show, ep, hours_ago, start_pos, end_pos, completed, stopped_early, _rating))| {
            let end_time = now - chrono::Duration::hours(hours_ago);
            let full_title = if ep.is_empty() {
                show.to_owned()
            } else {
                format!("{show} · {ep}")
            };
            WatchSession {
                id: format!("sample-history-{index}"),
                fingerprint: format!("sample-fingerprint-{index}"),
                collection_id: None,
                item_title: full_title,
                start_time: end_time - chrono::Duration::minutes(24),
                end_time,
                start_pos_secs: start_pos,
                end_pos_secs: end_pos,
                completed,
                stopped_early,
            }
        },
    )
    .collect()
}

fn title_letter(title: &str) -> String {
    title
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
}

fn title_color(title: &str, tokens: &ShellTokens) -> Color32 {
    let hash = title.bytes().fold(0usize, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as usize)
    });
    tokens.avatar_palette[hash % tokens.avatar_palette.len()]
}

#[allow(dead_code)]
fn avatar(ui: &mut Ui, title: &str, size: f32, tokens: &ShellTokens) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), title_color(title, tokens));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        title_letter(title),
        egui::FontId::proportional(size * 0.46),
        tokens.text_primary,
    );
}

#[allow(dead_code)]
fn progress(ui: &mut Ui, value: f32, tokens: &ShellTokens) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), tokens.divider);
    if value > 0.0 {
        let fill = egui::Rect::from_min_size(
            rect.min,
            Vec2::new(rect.width() * value.clamp(0.0, 1.0), rect.height()),
        );
        ui.painter()
            .rect_filled(fill, CornerRadius::same(2), tokens.accent);
    }
}

fn format_time(seconds: f64) -> Option<String> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let total = seconds as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    Some(if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{}s", total % 60)
    })
}

#[allow(dead_code)]
fn format_hms(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "--:--".to_string();
    }
    let total = seconds.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

fn truncate_text(ui: &Ui, text: &str, font: FontId, max_width: f32) -> String {
    if max_width <= 10.0 {
        return String::new();
    }
    let full_w = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
    if full_w <= max_width {
        return text.to_string();
    }
    let mut truncated = text.to_string();
    while !truncated.is_empty() {
        truncated.pop();
        let candidate = format!("{truncated}…");
        if ui.painter().layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE).size().x <= max_width {
            return candidate;
        }
    }
    "…".to_string()
}

fn library_facets_match(state: &ShellState, fp: &str, path: &str, year: Option<u32>, duration: f64) -> bool {
    let f = &state.filter_choice.facets;
    if f == &Default::default() { return true; }
    let info = state.tmdb_library_details.get(fp);
    let year = info.and_then(|i| i.release_year.parse().ok()).or(year);
    let length = if duration < 3600. { "Under 1 hour" } else if duration < 7200. { "1-2 hours" } else { "2+ hours" };
    let listed = || state.playlists.iter().any(|p| p.name.eq_ignore_ascii_case("Watchlist")
        && p.item_ids.iter().any(|id| id == fp || id == path));
    (f.genre.is_empty() || info.is_some_and(|i| i.genres.contains(&f.genre)))
        && (f.certification.is_empty() || info.is_some_and(|i| i.certification == f.certification))
        && (f.runtime.is_empty() || (duration > 0. && f.runtime == length))
        && (f.decade.is_empty() || year.is_some_and(|y| format!("{}s", y / 10 * 10) == f.decade))
        && (f.availability.is_empty() || (f.availability == "Remote") == card_is_remote(path))
        && (f.watchlisted.is_empty() || (f.watchlisted == "Yes") == listed())

}

fn movie_matches(
    movie: &MovieCardViewModel,
    filter: FilterPill,
    choice: &crate::shell_state::FilterChoice,
    query: &str,
) -> bool {
    let matches_query = query.trim().is_empty()
        || movie
            .display_title
            .to_lowercase()
            .contains(&query.to_lowercase());
    let matches_pill = match filter {
        FilterPill::All => true,
        FilterPill::InProgress => movie.progress.is_some(),
        FilterPill::Unwatched => !movie.is_watched && movie.progress.is_none(),
        FilterPill::Watched => movie.is_watched,
    };
    let matches_choice_progress = match choice.progress {
        crate::shell_state::ProgressFilter::All => true,
        crate::shell_state::ProgressFilter::InProgress => {
            movie.progress.is_some_and(|p| p > 0.0 && p < 1.0)
        }
        crate::shell_state::ProgressFilter::Unwatched => {
            !movie.is_watched && movie.progress.is_none_or(|p| p <= 0.0)
        }
        crate::shell_state::ProgressFilter::Watched => movie.is_watched,
    };
    let h = movie.height.unwrap_or(0);
    let matches_res = match choice.resolution {
        crate::view_models::ResolutionFilter::All => true,
        crate::view_models::ResolutionFilter::Res4K => h >= 2100,
        crate::view_models::ResolutionFilter::Res1080p => h >= 1000 && h < 2100,
        crate::view_models::ResolutionFilter::Res720p => h > 0 && h < 1000,
    };
    let matches_hdr = !choice.hdr_only || movie.is_hdr;
    matches_query && matches_pill && matches_choice_progress && matches_res && matches_hdr
}

fn series_matches(
    series: &SeriesCardViewModel,
    filter: FilterPill,
    choice: &crate::shell_state::FilterChoice,
    query: &str,
) -> bool {
    let matches_query =
        query.trim().is_empty() || series.title.to_lowercase().contains(&query.to_lowercase());
    let matches_pill = match filter {
        FilterPill::All => true,
        FilterPill::InProgress => series.progress > 0.0 && !series.is_completed,
        FilterPill::Unwatched => series.watched_count == 0,
        FilterPill::Watched => series.is_completed,
    };
    let matches_choice_progress = match choice.progress {
        crate::shell_state::ProgressFilter::All => true,
        crate::shell_state::ProgressFilter::InProgress => series.progress > 0.0 && !series.is_completed,
        crate::shell_state::ProgressFilter::Unwatched => series.watched_count == 0,
        crate::shell_state::ProgressFilter::Watched => series.is_completed,
    };
    let matches_res = match choice.resolution {
        crate::view_models::ResolutionFilter::All => true,
        crate::view_models::ResolutionFilter::Res4K => {
            series.episodes.iter().any(|e| e.height.unwrap_or(0) >= 2100)
        }
        crate::view_models::ResolutionFilter::Res1080p => {
            series.episodes.iter().any(|e| {
                let h = e.height.unwrap_or(0);
                h >= 1000 && h < 2100
            })
        }
        crate::view_models::ResolutionFilter::Res720p => {
            series.episodes.iter().any(|e| {
                let h = e.height.unwrap_or(0);
                h > 0 && h < 1000
            })
        }
    };
    let matches_hdr = !choice.hdr_only || series.episodes.iter().any(|e| e.is_hdr);
    matches_query && matches_pill && matches_choice_progress && matches_res && matches_hdr
}

fn paint_play_triangle(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(c.x - r * 0.55, c.y - r * 0.85),
            egui::pos2(c.x + r * 0.95, c.y),
            egui::pos2(c.x - r * 0.55, c.y + r * 0.85),
        ],
        col,
        Stroke::NONE,
    ));
}

pub(crate) fn render_named_poster_card(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    subtitle_badge: Option<&str>,
    progress: Option<f32>,
    is_hovered: bool,
    tokens: &ShellTokens,
) {
    let radius = CornerRadius::same(10);
    let base_color = title_color(title, tokens);
    ui.painter().rect_filled(rect, radius, base_color);

    let dark_overlay = Rect::from_min_max(
        egui::pos2(rect.left(), rect.top() + rect.height() * 0.45),
        rect.max,
    );
    ui.painter().rect_filled(
        dark_overlay,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 10,
            se: 10,
        },
        Color32::from_rgba_unmultiplied(12, 10, 9, 195),
    );

    let circle_center = rect.center() - Vec2::new(0.0, 8.0);
    ui.painter().circle_filled(circle_center, 24.0, Color32::from_black_alpha(110));
    ui.painter().circle_stroke(circle_center, 24.0, Stroke::new(1.25, Color32::from_white_alpha(70)));
    ui.painter().text(
        circle_center,
        Align2::CENTER_CENTER,
        title_letter(title),
        FontId::proportional(20.0),
        Color32::WHITE,
    );

    if let Some(sub) = subtitle_badge {
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 16.0),
            Align2::CENTER_CENTER,
            sub,
            FontId::proportional(11.0),
            Color32::from_gray(205),
        );
    }

    if let Some(p) = progress {
        if p > 0.0 {
            let track = Rect::from_min_size(
                egui::pos2(rect.left() + 12.0, rect.bottom() - 10.0),
                Vec2::new((rect.width() - 24.0).max(4.0), 3.0),
            );
            ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(55));
            let bar = Rect::from_min_size(
                track.min,
                Vec2::new(track.width() * p.clamp(0.0, 1.0), 3.0),
            );
            ui.painter().rect_filled(bar, CornerRadius::same(2), tokens.accent);
        }
    }

    if is_hovered {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.5, tokens.accent),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, tokens.divider),
            egui::StrokeKind::Inside,
        );
    }
}

pub(crate) fn attach_media_context_menu(
    resp: &egui::Response,
    file_path: &str,
    fingerprint: &str,
    selected_media_info: &mut Option<String>,
    action: &mut ShellAction,
) {
    let palette = crate::ui_kit::palette(&resp.ctx);
    let frame = egui::Frame::popup(&resp.ctx.global_style()).fill(palette.card)
        .stroke(Stroke::new(1., palette.line)).corner_radius(11).inner_margin(5);
    egui::Popup::context_menu(resp).frame(frame).show(|ui| {
        ui.set_width(192.);
        ui.spacing_mut().item_spacing.y = 2.;
        let entry = |ui: &mut Ui, icon, label: &str| {
            crate::ui_kit::menu_action(ui, icon, label, palette.text, palette.card_hover, None)
        };
        if entry(ui, "play", "Play in Valor") {
            *action = ShellAction::PlayMedia(std::path::PathBuf::from(file_path));
            ui.close();
        }
        if entry(ui, "screencast", "Cast to device...") {
            *action = ShellAction::CastMedia(std::path::PathBuf::from(file_path));
            ui.close();
        }
        if entry(ui, "queue", "Add to Queue") {
            *action = ShellAction::EnqueueMedia(vec![std::path::PathBuf::from(file_path)]);
            ui.close();
        }
        if entry(ui, "plus", "Add to Playlist...") {
            *action = ShellAction::OpenAddToPlaylistModal(file_path.to_string());
            ui.close();
        }
        if !fingerprint.is_empty() && entry(ui, "heart", "Toggle Favourite") {
            *action = ShellAction::ToggleFavourite(fingerprint.to_string());
            ui.close();
        }
    if !file_path.starts_with("http://") && !file_path.starts_with("https://") {
        if !fingerprint.is_empty() && entry(ui, "pencil-simple", "Change TMDB ID…") {
            *action = ShellAction::ChangeTmdb(fingerprint.to_string());
            ui.close();
        }
        if entry(ui, "cloud", "Share to Network…") {
                *action = ShellAction::QuickSharePath {
                    scope_kind: "item".to_string(),
                    target_path: file_path.to_string(),
                };
                ui.close();
            }
        }
        if entry(ui, "squares-four", "Open with...") {
            *action = ShellAction::OpenWithApp(std::path::PathBuf::from(file_path));
            ui.close();
        }
        if entry(ui, "folder-open", "Show in Explorer") {
            *action = ShellAction::OpenInExplorer(std::path::PathBuf::from(file_path));
            ui.close();
        }
        ui.separator();
        if entry(ui, "info", "File information") {
            *selected_media_info = Some(fingerprint.to_string());
            ui.close();
        }
    });
}

/// True when a card's file path is a remote stream URL (polled
/// server media merged into the library), as opposed to a local file.
pub(crate) fn card_is_remote(file_path: &str) -> bool {
    file_path.starts_with("http://") || file_path.starts_with("https://")
}

pub(crate) struct UnifiedMediaCard<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub file_path: &'a str,
    pub fingerprint: &'a str,
    pub meta_line: &'a str,
    pub duration_secs: f64,
    pub is_hdr: bool,
    pub episode_tag: Option<String>,
    pub progress: Option<f32>,
    pub resume_pos_secs: Option<f64>,
    pub is_watched: bool,
    pub tooltip: Option<String>,
    pub is_remote: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_card_options_popover(
    ui: &mut Ui,
    menu_id: egui::Id,
    anchor_id: egui::Id,
    dots_rect: Rect,
    dots_clicked: bool,
    key: &str,
    title: &str,
    meta_line: &str,
    file_path: &str,
    fingerprint: &str,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let open_fp: Option<String> = ui.data(|d| d.get_temp(menu_id)).flatten();
    if open_fp.as_deref() != Some(key) {
        return;
    }
    let a_rect: Rect = ui.data(|d| d.get_temp(anchor_id)).unwrap_or(dots_rect);
    let pop_w = 276.0;
    let screen = ui.ctx().content_rect();
    let pop_x = (a_rect.right() - pop_w).clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0));
    let is_remote = file_path.starts_with("http://") || file_path.starts_with("https://");
    let pop_y = (a_rect.bottom() + 6.0).min((screen.bottom() - if is_remote { 290.0 } else { 320.0 }).max(8.0));
    let pop_pos = egui::pos2(pop_x, pop_y);
    let pop_area = egui::Area::new(ui.scope_id().with(("card_more_area", key)))
        .order(egui::Order::Foreground)
        .fixed_pos(pop_pos)
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(tokens.window_bg)
                .stroke(Stroke::new(1.0, tokens.divider))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(14.0)
                .show(ui, |ui| {
                    ui.set_width(pop_w - 28.0);
                    ui.label(RichText::new(title).size(13.0).strong().color(tokens.text_primary));
                    if !meta_line.is_empty() {
                        ui.label(RichText::new(meta_line).size(11.0).color(tokens.text_secondary));
                    }
                    ui.add_space(12.0);
                    ui.columns(4, |cols| {
                        let quick = [
                            (0, "Play", true),
                            (1, "Queue", false),
                            (2, "Open with", false),
                            (3, "File info", false),
                        ];
                        for (qi, (kind, lbl, is_accent)) in quick.into_iter().enumerate() {
                            cols[qi].vertical_centered(|ui| {
                                let (cr, c_resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                                if c_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                ui.painter().circle_filled(
                                    cr.center(),
                                    18.0,
                                    if is_accent {
                                        tokens.accent
                                    } else if c_resp.hovered() {
                                        tokens.hover_fill
                                    } else {
                                        tokens.field_fill
                                    },
                                );
                                match kind {
                                    0 => paint_play_triangle(
                                        ui.painter(),
                                        cr.center(),
                                        6.0,
                                        crate::ui_kit::contrast_on_accent(tokens.accent),
                                    ),
                                    1 => {
                                        ui.painter().text(
                                            cr.center(),
                                            Align2::CENTER_CENTER,
                                            "+",
                                            FontId::proportional(16.0),
                                            tokens.text_primary,
                                        );
                                    }
                                    2 => {
                                        let c = cr.center();
                                        let st = Stroke::new(1.4, tokens.text_primary);
                                        let bx = Rect::from_center_size(c + Vec2::new(-1.0, 1.0), Vec2::splat(9.0));
                                        ui.painter().line_segment([bx.left_top(), bx.left_bottom()], st);
                                        ui.painter().line_segment([bx.left_bottom(), bx.right_bottom()], st);
                                        ui.painter().line_segment([bx.left_top(), egui::pos2(c.x - 1.0, bx.top())], st);
                                        ui.painter().line_segment([egui::pos2(bx.right(), c.y + 1.0), bx.right_bottom()], st);
                                        let tip = egui::pos2(c.x + 5.0, c.y - 5.0);
                                        ui.painter().line_segment([c + Vec2::new(-1.0, 1.0), tip], st);
                                        ui.painter().line_segment([tip, tip + Vec2::new(-4.5, 0.0)], st);
                                        ui.painter().line_segment([tip, tip + Vec2::new(0.0, 4.5)], st);
                                    }
                                    _ => {
                                        ui.painter().text(
                                            cr.center(),
                                            Align2::CENTER_CENTER,
                                            "i",
                                            FontId::proportional(14.0),
                                            tokens.text_primary,
                                        );
                                    }
                                }
                                ui.add_space(4.0);
                                let label = ui.add(egui::Label::new(RichText::new(lbl).size(11.0).color(tokens.text_secondary)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                                if label.clicked() || c_resp.clicked() {
                                    match kind {
                                        0 => *action = ShellAction::PlayMedia(std::path::PathBuf::from(file_path)),
                                        1 => *action = ShellAction::EnqueueMedia(vec![std::path::PathBuf::from(file_path)]),
                                        2 => *action = ShellAction::OpenWithApp(std::path::PathBuf::from(file_path)),
                                        _ => state.selected_media_info = Some(fingerprint.to_string()),
                                    }
                                    ui.data_mut(|d| d.insert_temp::<Option<String>>(menu_id, None));
                                }
                            });
                        }
                    });
                    ui.add_space(10.0);
                    sub_divider(ui, tokens);
                    ui.add_space(6.0);
                    let is_fav = !fingerprint.is_empty() && state.favourites.contains(fingerprint);
                    let fav_label = if is_fav {
                        "Remove from Favourites"
                    } else {
                        "Add to Favourites"
                    };
                    let mut rows: Vec<(u8, &str)> = vec![
                        (1, "Cast to device..."),
                        (3, "Add to Playlist..."),
                        (4, fav_label),
                    ];
                    if !is_remote {
                    rows.push((9, "Change TMDB ID…"));
                    rows.push((8, "Share to Network…"));
                    }
        if !is_remote { rows.push((6, "Show in Explorer")); }
                    for (act_id, lbl) in rows {
                        let (rr, r_resp) = ui.allocate_exact_size(Vec2::new(pop_w - 28.0, 28.0), Sense::click());
                        if r_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(rr, CornerRadius::same(7), tokens.hover_fill);
                        }
                        ui.painter().text(
                            egui::pos2(rr.left() + 8.0, rr.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            FontId::proportional(12.5),
                            tokens.text_primary,
                        );
                        if r_resp.clicked() {
                            match act_id {
                                0 => *action = ShellAction::PlayMedia(std::path::PathBuf::from(file_path)),
                                1 => *action = ShellAction::CastMedia(std::path::PathBuf::from(file_path)),
                                2 => *action = ShellAction::EnqueueMedia(vec![std::path::PathBuf::from(file_path)]),
                                3 => *action = ShellAction::OpenAddToPlaylistModal(file_path.to_string()),
                                4 => {
                                    if !fingerprint.is_empty() {
                                        *action = ShellAction::ToggleFavourite(fingerprint.to_string());
                                    }
                                }
                                8 => {
                                    *action = ShellAction::QuickSharePath {
                                        scope_kind: "item".to_string(),
                                        target_path: file_path.to_string(),
                                    };
                                }
                            9 => *action = ShellAction::ChangeTmdb(fingerprint.to_string()),
                            5 => *action = ShellAction::OpenWithApp(std::path::PathBuf::from(file_path)),
                                6 => *action = ShellAction::OpenInExplorer(std::path::PathBuf::from(file_path)),
                                _ => state.selected_media_info = Some(fingerprint.to_string()),
                            }
                            ui.data_mut(|d| d.insert_temp::<Option<String>>(menu_id, None));
                        }
                    }
                });
        });
    if ui.input(|i| i.pointer.any_click()) && !pop_area.response.contains_pointer() && !dots_clicked {
        ui.data_mut(|d| d.insert_temp::<Option<String>>(menu_id, None));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_unified_media_card(
    ui: &mut Ui,
    card_rect: Rect,
    thumb_h: f32,
    card: &UnifiedMediaCard<'_>,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
    scope_salt: &str,
) {
    let thumb_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_rect.width(), thumb_h));
    let mut response = ui.interact(
        if state.settings.skin_id.eq_ignore_ascii_case("netflix") { thumb_rect } else { card_rect },
        ui.scope_id().with((scope_salt, "card", card.file_path)),
        Sense::click(),
    );
    let netflix=state.settings.skin_id.eq_ignore_ascii_case("netflix");
    if netflix && scope_salt=="lib_movie" && !state.select_mode {
        if let Some(m) = state.library_cache.path_index.get(card.file_path).and_then(|&idx| state.library_cache.active_items.get(idx)) {
            attach_media_context_menu(&response,card.file_path,card.fingerprint,&mut state.selected_media_info,action);
            if crate::showcase::resume(ui,state,textures,m,None,card.title,thumb_rect,&response,card.resume_pos_secs.unwrap_or_default(),card.duration_secs,action){
                if state.library_tab == LibraryTab::Movies {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("library_movie"), m.fingerprint.clone()));
                } else { *action=ShellAction::PlayMedia(m.file_path.clone().into()); }
            }
            return;
        }
    }
    let gallery = matches!(scope_salt, "this_pc" | "videos" | "river");
    if let Some(tip)=card.tooltip.as_ref().filter(|_|gallery || !netflix){
        response = response.on_hover_text(tip);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let tile_radius = CornerRadius::same(if gallery { 5 } else { 10 });
    let details = state.tmdb_library_details.get(card.fingerprint).filter(|_| !gallery || card.is_remote);
    if let Some(info) = details.filter(|_|!netflix) {
        let cast = info.cast.iter().map(|p| p.name.as_str()).take(6).collect::<Vec<_>>().join(", ");
        response = response.on_hover_ui(|ui| {
            ui.strong(format!("{} {}", info.name, info.release_year));
            if !info.overview.is_empty() { ui.label(&info.overview); }
            if !info.directors.is_empty() { ui.label(format!("Director: {}", info.directors.iter().take(4).cloned().collect::<Vec<_>>().join(", "))); }
            if !cast.is_empty() { ui.label(format!("Cast: {cast}")); }
        });
    }
    let artwork = details.and_then(|info| {
        if thumb_rect.width() >= thumb_rect.height() {
            info.backdrop_path.clone().or_else(|| info.poster_path.clone())
        } else {
            info.poster_path.clone().or_else(|| info.backdrop_path.clone())
        }
    });
    let texture_key = artwork.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| card.fingerprint.to_owned());
    let thumb = artwork.or_else(|| thumbnail_path(card.fingerprint));
    if let Some(tex) = thumb
        .as_ref()
        .and_then(|p| textures.get_or_request(ui.ctx(), &texture_key, Some(p)))
    {
        ui.painter().rect_filled(thumb_rect, tile_radius, tokens.content_surface);
        let turn = if gallery {
            state.video_metadata.read().get(card.file_path).map_or(0, |m| m.rotate)
        } else { 0 };
        if gallery {
            crate::video_grid::paint_thumbnail(ui, tex, thumb_rect, turn);
        } else {
            crate::design_tokens::paint_cover_image(ui, tex, thumb_rect, tile_radius);
        }
        if let Some(p) = card.progress {
            if p > 0.0 {
                let track = Rect::from_min_size(
                    egui::pos2(thumb_rect.left() + 8.0, thumb_rect.bottom() - 7.0),
                    Vec2::new((thumb_rect.width() - 16.0).max(4.0), 3.0),
                );
                ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(60));
                let bar = Rect::from_min_size(track.min, Vec2::new(track.width() * p.clamp(0.0, 1.0), 3.0));
                ui.painter().rect_filled(bar, CornerRadius::same(2), tokens.accent);
            }
        }
        ui.painter().rect_stroke(
            thumb_rect,
            tile_radius,
            Stroke::new(
                1.0,
                if response.hovered() { tokens.accent } else { tokens.divider },
            ),
            StrokeKind::Inside,
        );
        if response.hovered() {
            ui.painter().circle_filled(thumb_rect.center(), 22.0, tokens.accent);
            paint_play_triangle(
                ui.painter(),
                thumb_rect.center(),
                7.5,
                crate::ui_kit::contrast_on_accent(tokens.accent),
            );
        }
    } else {
        render_named_poster_card(
            ui,
            thumb_rect,
            card.title,
            None,
            card.progress,
            response.hovered(),
            tokens,
        );
    }

    if card.is_hdr {
        let hdr_badge = Rect::from_min_size(
            thumb_rect.min + Vec2::new(8.0, 8.0),
            Vec2::new(34.0, 18.0),
        );
        ui.painter().rect_filled(
            hdr_badge,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(210, 150, 20, 215),
        );
        ui.painter().text(
            hdr_badge.center(),
            Align2::CENTER_CENTER,
            "HDR",
            FontId::proportional(10.0),
            Color32::BLACK,
        );
    }

    // REMOTE tag: polled server media (stream_url file_path). Derived
    // from the card's is_remote flag (set from the URL scheme by the
    // card builders / library merge).
    if card.is_remote {
        let remote_w = 52.0_f32;
        let remote_badge = Rect::from_min_size(
            egui::pos2(thumb_rect.min.x + 8.0, thumb_rect.bottom() - 26.0),
            Vec2::new(remote_w, 18.0),
        );
        ui.painter().rect_filled(
            remote_badge,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(20, 24, 40, 225),
        );
        ui.painter().text(
            remote_badge.center(),
            Align2::CENTER_CENTER,
            "REMOTE",
            FontId::proportional(10.0),
            Color32::from_rgb(140, 180, 255),
        );
    }

    if let Some(ep) = &card.episode_tag {
        let ep_w = (ep.len() as f32 * 7.2 + 12.0).max(46.0);
        let badge = Rect::from_min_size(
            egui::pos2(thumb_rect.max.x - ep_w - 8.0, thumb_rect.min.y + 8.0),
            Vec2::new(ep_w, 18.0),
        );
        ui.painter().rect_filled(badge, CornerRadius::same(4), Color32::from_rgb(26, 48, 80));
        ui.painter().text(
            badge.center(),
            Align2::CENTER_CENTER,
            ep,
            FontId::proportional(10.5),
            Color32::from_rgb(168, 204, 255),
        );
    }

    let mut metadata = card.meta_line.to_owned();
    if card.duration_secs > 0.0 {
        if !metadata.is_empty() { metadata.push_str(" · "); }
        metadata.push_str(&crate::shell::format_gallery_duration(card.duration_secs));
    }

    let selected = state.selected_media.contains(card.id);
    if state.select_mode && (response.hovered() || selected) {
        let cb = Rect::from_min_size(thumb_rect.min + Vec2::new(8.0, 8.0), Vec2::new(20.0, 20.0));
        ui.painter().circle_filled(
            cb.center(),
            10.0,
            if selected { tokens.accent } else { tokens.window_bg },
        );
    }

    attach_media_context_menu(
        &response,
        card.file_path,
        card.fingerprint,
        &mut state.selected_media_info,
        action,
    );

    if response.clicked() {
        if state.select_mode {
            if selected {
                state.selected_media.remove(card.id);
            } else {
                state.selected_media.insert(card.id.to_string());
            }
        } else if scope_salt == "lib_movie" && state.library_tab == LibraryTab::Movies {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("library_movie"),card.fingerprint.to_owned()));
        } else {
            *action = ShellAction::PlayMedia(std::path::PathBuf::from(card.file_path));
        }
    }

    let key = if card.fingerprint.is_empty() { card.id } else { card.fingerprint };
    let is_fav = !key.is_empty() && state.favourites.contains(key);

    let title_y = thumb_rect.bottom() + 6.0;
    let dots_rect = Rect::from_min_size(
        egui::pos2(card_rect.max.x - 26.0, title_y - 1.0),
        Vec2::new(26.0, 20.0),
    );
    // Narrow portraits keep the full title line. Favourite remains in More.
    let compact = gallery && card_rect.width() < 140.;
    if !compact {
        let fav_rect = Rect::from_min_size(
            egui::pos2(dots_rect.min.x - 24.0, title_y - 1.0),
            Vec2::new(22.0, 20.0),
        );
        let f_resp = ui
            .interact(
                fav_rect,
                ui.scope_id().with((scope_salt, "fav", card.id)),
                Sense::click(),
            )
            .on_hover_text(if is_fav {
                "Remove from Favourites"
            } else {
                "Add to Favourites"
            });
        if f_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(fav_rect, CornerRadius::same(6), tokens.hover_fill);
        }
        crate::icons::paint_asset(ui.painter(), Rect::from_center_size(fav_rect.center(), Vec2::splat(18.)),
            crate::icons::love_icon(is_fav, f_resp.hovered(), f_resp.is_pointer_button_down_on()),
            if is_fav {
                tokens.accent
            } else if f_resp.hovered() || response.hovered() {
                tokens.text_primary
            } else {
                tokens.text_muted
            },
        );
        if f_resp.clicked() && !key.is_empty() {
            *action = ShellAction::ToggleFavourite(key.to_string());
        }

    }
    let d_resp = ui
        .interact(
            dots_rect,
            ui.scope_id().with((scope_salt, "dots", card.id)),
            Sense::click(),
        )
        .on_hover_text("More options");
    if d_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    for dx in [-4.5_f32, 0.0, 4.5] {
        ui.painter().circle_filled(
            egui::pos2(dots_rect.center().x + dx, dots_rect.center().y),
            1.4,
            tokens.accent,
        );
    }

    let title_max_w = (card_rect.width() - if compact { 28. } else { 56. }).max(1.);
    let disp_title = crate::ui_helpers::truncate_text_exact(
        ui.painter(),
        card.title,
        FontId::proportional(13.0),
        title_max_w,
    );
    ui.painter().text(
        egui::pos2(card_rect.min.x, title_y + 9.0),
        Align2::LEFT_CENTER,
        disp_title,
        FontId::proportional(13.0),
        if response.hovered() { tokens.accent } else { tokens.text_primary },
    );

    let menu_id = egui::Id::new("global_media_card_more_fp");
    let anchor_id = egui::Id::new("global_media_card_more_pos");
    let dots_clicked = d_resp.clicked();
    if dots_clicked {
        let cur: Option<String> = ui.data(|d| d.get_temp(menu_id)).flatten();
        if cur.as_deref() == Some(key) {
            ui.data_mut(|d| d.insert_temp::<Option<String>>(menu_id, None));
        } else {
            ui.data_mut(|d| {
                d.insert_temp(menu_id, Some(key.to_string()));
                d.insert_temp(anchor_id, dots_rect);
            });
        }
    }
    render_card_options_popover(
        ui,
        menu_id,
        anchor_id,
        dots_rect,
        dots_clicked,
        key,
        card.title,
        &metadata,
        card.file_path,
        card.fingerprint,
        state,
        tokens,
        action,
    );

    let meta_y = title_y + 22.0;
    if !metadata.is_empty() {
        // Keep the year intact on portrait clips. Extra fields remain in the tooltip and menu.
        let width = (card_rect.width() - 2.).max(1.);
        let mut font = FontId::proportional(11.);
        let disp_meta = if gallery {
            let mut line = metadata.as_str();
            while ui.painter().layout_no_wrap(line.to_owned(), font.clone(), tokens.text_muted).size().x > width {
                if let Some((prefix, _)) = line.rsplit_once(" · ") {
                    line = prefix;
                } else if font.size > 9. {
                    font.size -= 0.5;
                } else {
                    break;
                }
            }
            crate::ui_helpers::truncate_text_exact(ui.painter(), line, font.clone(), width)
        } else {
            crate::ui_helpers::truncate_text_exact(ui.painter(), &metadata, font.clone(), width)
        };
        ui.painter().text(
            egui::pos2(card_rect.min.x, meta_y),
            Align2::LEFT_TOP,
            disp_meta,
            font,
            tokens.text_muted,
        );
    }
    if let Some(pos) = card.resume_pos_secs {
        let txt = format!("Resume at {}", format_time(pos).unwrap_or_default());
        ui.painter().text(
            egui::pos2(card_rect.min.x, meta_y + 15.0),
            Align2::LEFT_TOP,
            txt,
            FontId::proportional(11.0),
            tokens.accent,
        );
    } else if card.is_watched {
        ui.painter().text(
            egui::pos2(card_rect.min.x, meta_y + 15.0),
            Align2::LEFT_TOP,
            "Watched",
            FontId::proportional(11.0),
            tokens.success,
        );
    }
}

fn render_library_empty_state(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let has_active_filter = !state.search_query.trim().is_empty()
        || state.filter_choice.is_active() || state.library_filter != FilterPill::All;
    let msg = if has_active_filter {
        "No items match your active search or filters."
    } else {
        "No media indexed here yet. Manage your watched folders or scan a directory."
    };

    let available = ui.available_rect_before_wrap();
    let width = available.width().min(if has_active_filter { 424. } else { 468. });
    let height: f32 = if width >= 420. { 124. } else { 180. };
    let bounds = Rect::from_center_size(available.center(), Vec2::new(width, height.min(available.height())));
    let mut center = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    let ui = &mut center;
    egui::Frame::new()
        .fill(tokens.chrome_bg)
        .stroke(Stroke::new(1.0, tokens.divider))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(24.0)
        .show(ui, |ui| {
            ui.label(
                RichText::new(msg)
                    .size(14.5)
                    .color(tokens.text_secondary),
            );
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
                let mf = egui::Button::new(
                    RichText::new("Manage Folders")
                        .size(13.0)
                        .strong()
                        .color(crate::ui_kit::contrast_on_accent(tokens.accent)),
                )
                .fill(tokens.accent)
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(136.0, 36.0));
                if ui.add(mf).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    *action = ShellAction::SelectNav(crate::shell_state::NavItem::Scans);
                }
                let af = egui::Button::new(
                    RichText::new("Add Folder...")
                        .size(13.0)
                        .color(tokens.text_primary),
                )
                .fill(tokens.field_fill)
                .stroke(Stroke::new(1.0, tokens.divider))
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(112.0, 36.0));
                if ui.add(af).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    *action = ShellAction::AddFolderPicker;
                }
                if has_active_filter {
                    let cf = egui::Button::new(
                        RichText::new("Clear Filters")
                            .size(13.0)
                            .color(tokens.text_primary),
                    )
                    .fill(tokens.field_fill)
                    .stroke(Stroke::new(1.0, tokens.divider))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(104.0, 36.0));
                    if ui.add(cf).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        state.search_query.clear();
                        state.library_filter = FilterPill::All;
                        state.filter_choice = Default::default();
                    }
                }
            });
        });
}

fn render_favourites_view(
    ui: &mut Ui,
    active_items: &[MediaItem],
    positions: &HashMap<String, PlaybackPosition>,
    right_pad: f32,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) -> usize {
    let mut catalog: Vec<&MediaItem> = Vec::new();
    let mut seen_fp = std::collections::HashSet::new();
    for it in active_items {
        if !it.fingerprint.is_empty() && seen_fp.insert(it.fingerprint.clone()) {
            catalog.push(it);
        }
    }
    catalog.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));

    let fav_raw: Vec<MediaItem> = active_items
        .iter()
        .filter(|i| !i.fingerprint.is_empty() && state.favourites.contains(&i.fingerprint))
        .cloned()
        .collect();
    let mut fav_cards: Vec<MovieCardViewModel> =
        crate::view_models::build_movie_card_view_models_from_items(
            &fav_raw,
            positions,
            &HashMap::new(),
        )
        .into_iter()
        .filter(|m| movie_matches(m, state.library_filter, &state.filter_choice, "") && library_facets_match(state, &m.primary_fingerprint, &m.primary_file_path, m.year, m.duration_secs))
        .collect();

    sort_movie_cards(&mut fav_cards, state.library_sort);

    let hdr_w = (ui.available_width() - right_pad).max(200.0);
    let search_id = ui.make_persistent_id("fav_library_search_input");
    if state.focus_favourites_search {
        ui.memory_mut(|m| m.request_focus(search_id));
        state.focus_favourites_search = false;
        state.favourites_dropdown_open = true;
    }

    let search_rect: Rect;
    if hdr_w >= 680.0 {
        let (bar_r, _) = ui.allocate_exact_size(Vec2::new(hdr_w, 38.0), Sense::hover());
        let title_font = crate::cnx_theme::font_outfit_semibold(20.0);
        let title_galley = ui
            .painter()
            .layout_no_wrap("Favourites".to_string(), title_font, tokens.text_primary);
        let count_str = format!(
            "{} item{}",
            fav_cards.len(),
            if fav_cards.len() == 1 { "" } else { "s" }
        );
        let count_font = crate::cnx_theme::font_outfit_regular(13.0);
        let count_galley = ui
            .painter()
            .layout_no_wrap(count_str, count_font, tokens.text_secondary);

        let left_end = bar_r.left() + title_galley.size().x + 12.0 + count_galley.size().x + 16.0;
        ui.painter().galley(
            egui::pos2(bar_r.left(), bar_r.center().y - title_galley.size().y * 0.5),
            title_galley,
            tokens.text_primary,
        );
        ui.painter().galley(
            egui::pos2(
                left_end - count_galley.size().x - 16.0,
                bar_r.center().y - count_galley.size().y * 0.5 + 1.0,
            ),
            count_galley,
            tokens.text_secondary,
        );

        let btn_w = 122.0;
        let btn_rect = Rect::from_min_size(
            egui::pos2(bar_r.right() - btn_w, bar_r.center().y - 16.0),
            Vec2::new(btn_w, 32.0),
        );
        let mut btn_ui = ui.new_child(egui::UiBuilder::new().max_rect(btn_rect));
        let show_all_btn = egui::Button::new(
            RichText::new("Show all library")
                .size(12.5)
                .color(tokens.text_secondary),
        )
        .fill(tokens.field_fill)
        .stroke(Stroke::new(1.0, tokens.divider))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(btn_w, 32.0));
        if btn_ui.add(show_all_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            state.library_subview = crate::shell_state::LibrarySubView::Category;
        }

        let avail_mid = (btn_rect.left() - 12.0 - left_end).max(200.0);
        let s_w = avail_mid.min(440.0);
        search_rect = Rect::from_min_size(
            egui::pos2(left_end, bar_r.center().y - 18.0),
            Vec2::new(s_w, 36.0),
        );
    } else {
        ui.allocate_ui_with_layout(Vec2::new(hdr_w, 34.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(hdr_w);
            ui.label(
                RichText::new("Favourites")
                    .size(20.0)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{} item{}",
                    fav_cards.len(),
                    if fav_cards.len() == 1 { "" } else { "s" }
                ))
                .size(13.0)
                .color(tokens.text_secondary),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let show_all_btn = egui::Button::new(
                    RichText::new("Show all library")
                        .size(12.5)
                        .color(tokens.text_secondary),
                )
                .fill(tokens.field_fill)
                .stroke(Stroke::new(1.0, tokens.divider))
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(0.0, 32.0));
                if ui.add(show_all_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    state.library_subview = crate::shell_state::LibrarySubView::Category;
                }
            });
        });
        ui.add_space(10.0);
        let search_w = hdr_w.min(480.0).max(220.0);
        search_rect = ui.allocate_exact_size(Vec2::new(search_w, 36.0), Sense::hover()).0;
    }

    let has_focus = ui.memory(|m| m.has_focus(search_id));
    let pointer_in_search = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| search_rect.contains(p));
    if has_focus {
        ui.painter().rect_stroke(
            search_rect.expand(1.5),
            CornerRadius::same(11),
            Stroke::new(2.0, tokens.accent.gamma_multiply(0.28)),
            StrokeKind::Outside,
        );
    }
    ui.painter().rect(
        search_rect,
        CornerRadius::same(10),
        tokens.field_fill,
        Stroke::new(
            if has_focus { 1.4 } else { 1.0 },
            if has_focus {
                tokens.accent
            } else if pointer_in_search {
                tokens.divider_strong
            } else {
                tokens.card_border
            },
        ),
        StrokeKind::Inside,
    );
    let mag_c = egui::pos2(search_rect.left() + 18.0, search_rect.center().y);
    ui.painter().circle_stroke(
        egui::pos2(mag_c.x - 1.5, mag_c.y - 1.5),
        5.0,
        Stroke::new(1.5, tokens.text_tertiary),
    );
    ui.painter().line_segment(
        [
            egui::pos2(mag_c.x + 2.0, mag_c.y + 2.0),
            egui::pos2(mag_c.x + 5.5, mag_c.y + 5.5),
        ],
        Stroke::new(1.6, tokens.text_tertiary),
    );

    let has_clear = !state.favourites_search.is_empty();
    let clear_reserve = if has_clear { 32.0 } else { 10.0 };
    let edit_rect = Rect::from_min_max(
        egui::pos2(search_rect.left() + 34.0, search_rect.top() + 4.0),
        egui::pos2(search_rect.right() - clear_reserve, search_rect.bottom() - 4.0),
    );
    let mut edit_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(edit_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let prev_query = state.favourites_search.clone();
    let edit_resp = edit_ui.add_sized(
        edit_rect.size(),
        egui::TextEdit::singleline(&mut state.favourites_search)
            .id(search_id)
            .hint_text(RichText::new("Search your library to add favourites…").color(tokens.text_tertiary))
            .font(crate::cnx_theme::font_outfit_regular(13.0))
            .text_color(tokens.text_primary)
            .margin(egui::Margin::ZERO)
            .align(Align2::LEFT_CENTER)
            .frame(egui::Frame::NONE),
    );
    if edit_resp.gained_focus() || (state.favourites_search != prev_query) {
        state.favourites_dropdown_open = true;
    }
    if has_clear {
        let clr_rect = Rect::from_center_size(
            egui::pos2(search_rect.right() - 16.0, search_rect.center().y),
            Vec2::new(22.0, 22.0),
        );
        let clr_resp = ui.interact(
            clr_rect,
            ui.make_persistent_id("fav_search_clear_btn"),
            Sense::click(),
        );
        if clr_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(clr_rect, CornerRadius::same(6), tokens.hover_fill);
        }
        crate::cnx_kit::draw_cnx_icon(
            ui.painter(),
            Rect::from_center_size(clr_rect.center(), Vec2::new(10.0, 10.0)),
            crate::cnx_kit::CnxIcon::CloseX,
            tokens.text_secondary,
            1.6,
        );
        if clr_resp.clicked() {
            state.favourites_search.clear();
            state.favourites_dropdown_open = false;
        }
    }

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.favourites_dropdown_open = false;
    }

    ui.add_space(14.0);

    if fav_cards.is_empty() {
        let total_starred = state.favourites.len();
        let card_wrap_w = (ui.available_width() - right_pad).max(200.0);
        ui.allocate_ui_with_layout(Vec2::new(card_wrap_w, 0.0), Layout::top_down(Align::Min), |ui| {
            egui::Frame::new()
                .fill(tokens.chrome_bg)
                .stroke(Stroke::new(1.0, tokens.divider))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(28.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(if total_starred == 0 {
                            "No favourites yet"
                        } else {
                            "No favourites match your active search or filters"
                        })
                        .size(17.0)
                        .strong()
                        .color(tokens.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if total_starred == 0 {
                            "Search your library above or select the heart on a card to add a favourite."
                        } else {
                            "Try clearing filters or add more videos to Favourites above."
                        })
                        .size(13.5)
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(16.0);
                    let browse_btn = egui::Button::new(
                        RichText::new("Browse Library")
                            .size(13.0)
                            .color(tokens.text_primary),
                    )
                    .fill(tokens.field_fill)
                    .stroke(Stroke::new(1.0, tokens.divider))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(124.0, 36.0));
                    if ui.add(browse_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        state.library_subview = crate::shell_state::LibrarySubView::Category;
                    }
                });
        });
    } else {
        render_movie_grid(ui, &fav_cards, right_pad, state, tokens, textures, action);
    }

    let typed = state.favourites_search.trim().to_lowercase();
    if state.favourites_dropdown_open && !typed.is_empty() {
        let matches: Vec<&MediaItem> = catalog
            .iter()
            .copied()
            .filter(|it| {
                it.title.to_lowercase().contains(&typed)
                    || it.file_path.to_lowercase().contains(&typed)
            })
            .collect();

        let pop_w = search_rect.width().max(420.0).min(hdr_w);
        let pop_pos = egui::pos2(
            search_rect.left().min((ui.max_rect().right() - pop_w - 8.0).max(search_rect.left())),
            search_rect.bottom() + 6.0,
        );
        let pop_area = egui::Area::new(egui::Id::new("fav_search_dropdown"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(tokens.chrome_bg)
                    .stroke(Stroke::new(1.0, tokens.card_border))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(150),
                    })
                    .inner_margin(egui::Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.set_width((pop_w - 16.0).max(220.0));
                        if matches.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("No library videos matching \"{}\"", state.favourites_search.trim()))
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                            );
                            ui.add_space(6.0);
                        } else {
                            let orig_vis = ui.visuals().clone();
                            crate::ui_helpers::apply_slim_dark_scrollbar_style(ui.style_mut());
                            egui::ScrollArea::vertical()
                                .id_salt("fav_search_dropdown_scroll")
                                .max_height(320.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    *ui.visuals_mut() = orig_vis;
                                    let row_w = ui.available_width();
                                    for (idx, it) in matches.iter().enumerate() {
                                        let starred = state.favourites.contains(&it.fingerprint);
                                        let (rr, r_resp) = ui.allocate_exact_size(
                                            Vec2::new(row_w, 54.0),
                                            Sense::hover(),
                                        );
                                        if r_resp.hovered() {
                                            ui.painter().rect_filled(
                                                rr,
                                                CornerRadius::same(8),
                                                tokens.hover_fill,
                                            );
                                        }

                                        let thumb_r = Rect::from_min_size(
                                            egui::pos2(rr.left() + 6.0, rr.center().y - 18.0),
                                            Vec2::new(64.0, 36.0),
                                        );
                                        ui.painter().rect_filled(
                                            thumb_r,
                                            CornerRadius::same(6),
                                            tokens.field_fill,
                                        );
                                        if let Some(tex) = thumbnail_path(&it.fingerprint)
                                            .as_ref()
                                            .and_then(|p| textures.get_or_request(ui.ctx(), &it.fingerprint, Some(p)))
                                        {
                                            crate::design_tokens::paint_cover_image(
                                                ui,
                                                tex,
                                                thumb_r,
                                                CornerRadius::same(6),
                                            );
                                        } else {
                                            ui.painter().text(
                                                thumb_r.center(),
                                                Align2::CENTER_CENTER,
                                                it.title.chars().next().unwrap_or('▶').to_string(),
                                                FontId::proportional(14.0),
                                                tokens.text_secondary,
                                            );
                                        }

                                        let btn_w = 88.0;
                                        let btn_r = Rect::from_min_size(
                                            egui::pos2(rr.right() - btn_w - 6.0, rr.center().y - 15.0),
                                            Vec2::new(btn_w, 30.0),
                                        );
                                        let btn_resp = ui.interact(
                                            btn_r,
                                            ui.make_persistent_id(("fav_drop_btn", &it.fingerprint)),
                                            Sense::click(),
                                        );
                                        if btn_resp.hovered() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let (btn_bg, btn_border, btn_fg, btn_lbl) = if starred {
                                            (
                                                if btn_resp.hovered() {
                                                    tokens.accent.gamma_multiply(0.28)
                                                } else {
                                                    tokens.soft_accent
                                                },
                                                tokens.accent.gamma_multiply(0.55),
                                                tokens.accent,
                                                "Added",
                                            )
                                        } else {
                                            (
                                                if btn_resp.hovered() {
                                                    tokens.accent
                                                } else {
                                                    tokens.control_track
                                                },
                                                if btn_resp.hovered() {
                                                    tokens.accent
                                                } else {
                                                    tokens.card_border
                                                },
                                                if btn_resp.hovered() {
                                                    crate::ui_kit::contrast_on_accent(tokens.accent)
                                                } else {
                                                    tokens.text_primary
                                                },
                                                "Add",
                                            )
                                        };
                                        ui.painter().rect(
                                            btn_r,
                                            CornerRadius::same(8),
                                            btn_bg,
                                            Stroke::new(1.0, btn_border),
                                            StrokeKind::Inside,
                                        );
                                        ui.painter().text(
                                            btn_r.center(),
                                            Align2::CENTER_CENTER,
                                            btn_lbl,
                                            crate::cnx_theme::font_outfit_semibold(12.0),
                                            btn_fg,
                                        );
                                        if btn_resp.clicked() {
                                            *action = ShellAction::ToggleFavourite(
                                                it.fingerprint.clone(),
                                            );
                                        }

                                        let text_left = thumb_r.right() + 10.0;
                                        let text_w = (btn_r.left() - 10.0 - text_left).max(60.0);
                                        let disp_title = crate::shell::format_home_title(it);
                                        let title_g = crate::ui_kit::layout_single_line_ellipsis(
                                            ui.ctx(),
                                            &disp_title,
                                            crate::cnx_theme::font_outfit_semibold(13.0),
                                            tokens.text_primary,
                                            text_w,
                                        );
                                        ui.painter().galley(
                                            egui::pos2(text_left, rr.top() + 8.0),
                                            title_g,
                                            tokens.text_primary,
                                        );
                                        let folder_str = std::path::Path::new(&it.file_path)
                                            .parent()
                                            .map(|p| p.display().to_string())
                                            .unwrap_or_default();
                                        let size_str = crate::shell::format_file_size(it.size_bytes);
                                        let sub = if !folder_str.is_empty() && !size_str.is_empty() {
                                            format!("{folder_str} · {size_str}")
                                        } else if !size_str.is_empty() {
                                            size_str
                                        } else {
                                            folder_str
                                        };
                                        let sub_g = crate::ui_kit::layout_single_line_ellipsis(
                                            ui.ctx(),
                                            &sub,
                                            crate::cnx_theme::font_outfit_regular(11.5),
                                            tokens.text_secondary,
                                            text_w,
                                        );
                                        ui.painter().galley(
                                            egui::pos2(text_left, rr.top() + 28.0),
                                            sub_g,
                                            tokens.text_secondary,
                                        );

                                        if idx + 1 < matches.len() {
                                            ui.painter().hline(
                                                (rr.left() + 6.0)..=(rr.right() - 6.0),
                                                rr.bottom(),
                                                Stroke::new(1.0, tokens.row_divider),
                                            );
                                        }
                                    }
                                });
                        }
                    });
            });

        if ui.input(|i| i.pointer.any_click())
            && !pop_area.response.contains_pointer()
            && !ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| search_rect.contains(p))
        {
            state.favourites_dropdown_open = false;
        }
    }

    fav_cards.len()
}

pub(crate) fn render_explorer_table_header(
    ui: &mut Ui,
    id_prefix: &str,
    titles: &[&str],
    widths: &mut [f32],
    sort_col: &mut usize,
    sort_asc: &mut bool,
    total_table_w: f32,
    tokens: &ShellTokens,
) {
    let (header_rect, _) = ui.allocate_exact_size(Vec2::new(total_table_w, 28.0), Sense::hover());
    if id_prefix == "pc_det_col" {
        ui.painter().hline(header_rect.x_range(), header_rect.bottom(), Stroke::new(1., tokens.divider));
    } else {
        ui.painter().rect_filled(header_rect, CornerRadius::same(4), tokens.field_fill);
    }

    let mut col_x = header_rect.left();
    for (i, &header_text) in titles.iter().enumerate() {
        let col_w = widths[i];
        let cell_rect = Rect::from_min_size(
            egui::pos2(col_x, header_rect.top()),
            Vec2::new((col_w - 6.0).max(20.0), header_rect.height()),
        );
        let cell_resp = ui.interact(
            cell_rect,
            ui.scope_id().with((id_prefix, "sort", i)),
            Sense::click(),
        );
        let is_active = *sort_col == i;
        if cell_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter()
                .rect_filled(cell_rect, CornerRadius::ZERO, tokens.hover_fill);
        } else if is_active && id_prefix != "pc_det_col" {
            ui.painter()
                .rect_filled(cell_rect, CornerRadius::ZERO, tokens.selected_fill);
        }

        let galley = ui.painter().layout_no_wrap(
            header_text.to_string(),
            FontId::proportional(11.5),
            if is_active {
                tokens.text_primary
            } else {
                tokens.text_tertiary
            },
        );
        let t_pos = egui::pos2(col_x + 10.0, header_rect.center().y - galley.size().y * 0.5);
        let icon_x = t_pos.x + galley.size().x + 8.0;
        ui.painter().galley(t_pos, galley, tokens.text_tertiary);
        if is_active {
            let cy = header_rect.center().y;
            let dir = if *sort_asc { -1.0 } else { 1.0 };
            ui.painter().line_segment(
                [egui::pos2(icon_x - 3.5, cy - 1.5 * dir), egui::pos2(icon_x, cy + 2.0 * dir)],
                Stroke::new(1.5, tokens.accent),
            );
            ui.painter().line_segment(
                [egui::pos2(icon_x, cy + 2.0 * dir), egui::pos2(icon_x + 3.5, cy - 1.5 * dir)],
                Stroke::new(1.5, tokens.accent),
            );
        }
        if cell_resp.clicked() {
            if *sort_col == i {
                *sort_asc = !*sort_asc;
            } else {
                *sort_col = i;
                *sort_asc = true;
            }
        }

        let right_x = col_x + col_w;
        ui.painter()
            .vline(right_x, header_rect.y_range(), Stroke::new(1.0, tokens.divider));
        let handle_rect =
            Rect::from_x_y_ranges((right_x - 5.0)..=(right_x + 5.0), header_rect.y_range());
        let handle_resp = ui.interact(
            handle_rect,
            ui.scope_id().with((id_prefix, "res", i)),
            Sense::drag(),
        );
        if handle_resp.hovered() || handle_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            ui.painter()
                .vline(right_x, header_rect.y_range(), Stroke::new(2.0, tokens.accent));
        }
        if handle_resp.dragged() {
            widths[i] = (widths[i] + handle_resp.drag_delta().x).max(40.0);
        }
        col_x = right_x;
    }
}

fn render_movie_grid(
    ui: &mut Ui,
    movies: &[MovieCardViewModel],
    right_pad: f32,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    if movies.is_empty() {
        render_library_empty_state(ui, state, tokens, action);
        return;
    }

    if state.library_view == crate::view_models::ViewMode::List {
        let avail_w = (ui.available_width() - right_pad).max(260.0);
        let total_table_w: f32 = state.movie_list_col_widths.iter().sum::<f32>().max(avail_w);
        let header_titles = [
            "Name",
            "Date",
            "Type",
            "Size",
            "Length",
            "Quality",
            "Last Played",
            "Time Spent",
            "Skips",
        ];

        let mut sorted_movies: Vec<&MovieCardViewModel> = movies.iter().collect();
        sorted_movies.sort_by(|a, b| {
            let ord = match state.list_sort_col {
                0 => valor_core::path_utils::natural_cmp(&a.display_title, &b.display_title),
                1 => a.created_at.cmp(&b.created_at),
                2 => {
                    let ea = std::path::Path::new(&a.primary_file_path)
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let eb = std::path::Path::new(&b.primary_file_path)
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    ea.cmp(&eb)
                }
                3 => a
                    .versions
                    .first()
                    .map(|v| v.size_bytes)
                    .unwrap_or(0)
                    .cmp(&b.versions.first().map(|v| v.size_bytes).unwrap_or(0)),
                4 => a.duration_secs.total_cmp(&b.duration_secs),
                5 => a.height.unwrap_or(0).cmp(&b.height.unwrap_or(0)),
                6 => {
                    let ta = state
                        .media_telemetry
                        .get(&a.primary_fingerprint)
                        .and_then(|t| t.last_played_at);
                    let tb = state
                        .media_telemetry
                        .get(&b.primary_fingerprint)
                        .and_then(|t| t.last_played_at);
                    ta.cmp(&tb)
                }
                7 => {
                    let sa = state
                        .media_telemetry
                        .get(&a.primary_fingerprint)
                        .map(|t| t.time_spent_secs)
                        .unwrap_or(0.0);
                    let sb = state
                        .media_telemetry
                        .get(&b.primary_fingerprint)
                        .map(|t| t.time_spent_secs)
                        .unwrap_or(0.0);
                    sa.total_cmp(&sb)
                }
                8 => {
                    let ka = state
                        .media_telemetry
                        .get(&a.primary_fingerprint)
                        .map(|t| t.skips_used)
                        .unwrap_or(0);
                    let kb = state
                        .media_telemetry
                        .get(&b.primary_fingerprint)
                        .map(|t| t.skips_used)
                        .unwrap_or(0);
                    ka.cmp(&kb)
                }
                _ => std::cmp::Ordering::Equal,
            };
            if state.list_sort_asc { ord } else { ord.reverse() }
        });

        egui::ScrollArea::horizontal()
            .id_salt("library_movie_list_hscroll")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.set_min_width(total_table_w);
                render_explorer_table_header(
                    ui,
                    "lib_movie_col",
                    &header_titles,
                    &mut state.movie_list_col_widths,
                    &mut state.list_sort_col,
                    &mut state.list_sort_asc,
                    total_table_w,
                    tokens,
                );
                ui.add_space(2.0);
                crate::ui_helpers::slim_vscroll_rows(
                    ui,
                    "library_movie_list_table",
                    32.0,
                    sorted_movies.len(),
                    |ui, visible| {
                        let w = &state.movie_list_col_widths;
                        for (idx, movie) in sorted_movies
                            .iter()
                            .enumerate()
                            .skip(visible.start)
                            .take(visible.len())
                        {
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(total_table_w, 30.0),
                                Sense::click(),
                            );
                            let hover = row_resp.hovered();
                            if hover {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(3), tokens.hover_fill);
                            } else if idx % 2 == 1 {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::same(3),
                                    Color32::from_white_alpha(4),
                                );
                            }

                            let mut rx = row_rect.left();
                            let ext = std::path::Path::new(&movie.primary_file_path)
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("MKV")
                                .to_ascii_uppercase();
                            let size_bytes = movie.versions.first().map(|v| v.size_bytes).unwrap_or(0);
                            let size_str = if size_bytes > 0 {
                                crate::shell::format_file_size(size_bytes)
                            } else {
                                "-".into()
                            };
                            let dur_str = if movie.duration_secs > 1.0 {
                                crate::shell::format_gallery_duration(movie.duration_secs)
                            } else {
                                "-".into()
                            };
                            let (qual, qual_col) = match movie.height.unwrap_or(0) {
                                h if h >= 2160 => ("4K", Color32::from_rgb(251, 191, 36)),
                                h if h >= 1080 => ("1080p", Color32::from_rgb(96, 165, 250)),
                                h if h >= 720 => ("720p", Color32::from_rgb(45, 212, 191)),
                                h if h > 0 => ("SD", tokens.text_secondary),
                                _ => ("-", tokens.text_tertiary),
                            };
                            let type_col = match ext.as_str() {
                                "MKV" => Color32::from_rgb(96, 165, 250),
                                "MP4" | "M4V" => Color32::from_rgb(74, 222, 128),
                                "AVI" | "WMV" | "MOV" => Color32::from_rgb(251, 191, 36),
                                _ => tokens.text_secondary,
                            };
                            let tele = state.media_telemetry.get(&movie.primary_fingerprint);
                            let last_played = tele
                                .and_then(|t| t.last_played_at)
                                .map(|dt| dt.format("%Y-%m-%d").to_string())
                                .unwrap_or_else(|| "-".to_string());
                            let time_secs = tele.map(|t| t.time_spent_secs as u64).unwrap_or(0);
                            let time_spent = if time_secs >= 60 {
                                format!("{}m", time_secs / 60)
                            } else if time_secs > 0 {
                                format!("{time_secs}s")
                            } else {
                                "-".to_string()
                            };
                            let skips_cnt = tele.map(|t| t.skips_used).unwrap_or(0);
                            let skips = skips_cnt.to_string();
                            let date_str = movie.created_at.format("%Y-%m-%d").to_string();

                            let icon_rect = Rect::from_center_size(
                                egui::pos2(rx + 15.0, row_rect.center().y),
                                Vec2::splat(17.0),
                            );
                            ui.painter().rect_filled(
                                icon_rect,
                                CornerRadius::same(3),
                                title_color(&movie.display_title, tokens),
                            );
                            ui.painter().text(
                                icon_rect.center(),
                                Align2::CENTER_CENTER,
                                title_letter(&movie.display_title),
                                FontId::proportional(9.5),
                                Color32::WHITE,
                            );
                            let disp_title = truncate_text(
                                ui,
                                &movie.display_title,
                                FontId::proportional(13.0),
                                (w[0] - 40.0).max(16.0),
                            );
                            ui.painter().text(
                                egui::pos2(rx + 32.0, row_rect.center().y),
                                Align2::LEFT_CENTER,
                                disp_title,
                                FontId::proportional(13.0),
                                if hover { tokens.accent } else { tokens.text_primary },
                            );
                            rx += w[0];

                            let cells: [(&str, Color32); 8] = [
                                (&date_str, tokens.text_secondary),
                                (&ext, type_col),
                                (&size_str, tokens.text_secondary),
                                (&dur_str, tokens.text_secondary),
                                (qual, qual_col),
                                (&last_played, tokens.text_secondary),
                                (
                                    &time_spent,
                                    if time_secs > 0 {
                                        Color32::from_rgb(74, 222, 128)
                                    } else {
                                        tokens.text_tertiary
                                    },
                                ),
                                (
                                    &skips,
                                    if skips_cnt > 0 {
                                        Color32::from_rgb(251, 191, 36)
                                    } else {
                                        tokens.text_tertiary
                                    },
                                ),
                            ];
                            for (ci, (val, col)) in cells.iter().enumerate() {
                                let cw = w[ci + 1];
                                ui.painter().vline(
                                    rx,
                                    row_rect.y_range(),
                                    Stroke::new(1.0, tokens.divider.gamma_multiply(0.35)),
                                );
                                let txt = truncate_text(
                                    ui,
                                    val,
                                    FontId::proportional(12.0),
                                    (cw - 14.0).max(10.0),
                                );
                                ui.painter().text(
                                    egui::pos2(rx + 9.0, row_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    txt,
                                    FontId::proportional(12.0),
                                    *col,
                                );
                                rx += cw;
                            }
                            ui.painter().hline(
                                row_rect.x_range(),
                                row_rect.bottom(),
                                Stroke::new(1.0, tokens.divider.gamma_multiply(0.35)),
                            );

                            if row_resp.clicked() {
                                if state.library_tab == LibraryTab::Movies {
                                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("library_movie"), movie.primary_fingerprint.clone()));
                                } else {
                                    *action = ShellAction::PlayMedia(movie.primary_file_path.clone().into());
                                }
                            }
                            attach_media_context_menu(
                                &row_resp,
                                &movie.primary_file_path,
                                &movie.primary_fingerprint,
                                &mut state.selected_media_info,
                                action,
                            );
                        }
                    },
                );
            });
        return;
    }

    let avail_w = ui.available_width();
    let grid_w = (avail_w - right_pad).max(190.0);
    if state.library_tab == LibraryTab::Videos {
        let active = state.library_cache.active_items.clone();
        let items: Vec<_> = movies.iter().filter_map(|m| {
            state.library_cache.path_index.get(&m.primary_file_path).and_then(|&i| active.get(i))
        }).collect();
        crate::ui_helpers::slim_vscroll(ui, "library_videos", |ui| {
            crate::video_grid::show(ui, &items, grid_w, 168., state, tokens, textures, action, None, "videos");
        });
        return;
    }
    let gap = 16.0;
    let tiles = state.series_tiles && !state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let min_w = if tiles { 152. } else { 190. };
    let columns = (((grid_w + gap) / (min_w + gap)).floor() as usize).max(1);
    let card_w = ((grid_w - (columns - 1) as f32 * gap) / columns as f32).min(if tiles {240.} else {400.});
    let poster_h = (card_w * if tiles { 1.5 } else { 0.5625 }).round();
    let row_h=poster_h+if state.settings.skin_id.eq_ignore_ascii_case("netflix"){22.}else{74.};
    let rows = movies.len().div_ceil(columns);
    let total_rows = if rows > 0 { rows + 1 } else { 0 };

    crate::ui_helpers::slim_vscroll_rows(
        ui,
        "library_movie_grid",
        row_h + gap,
        total_rows,
        |ui, visible| {
            let page_rows = visible.len().max(1);
            let prefetch_end_row = (visible.end + page_rows).min(rows);
            let prefetch_start_row = visible.start.saturating_sub(page_rows);
            for row in visible.clone() {
                if row >= rows {
                    ui.allocate_space(Vec2::new(grid_w, 48.0));
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for movie in movies.iter().skip(row * columns).take(columns) {
                        let (_, card_rect) = ui.allocate_space(Vec2::new(card_w, row_h));
                        let size = movie
                            .versions
                            .first()
                            .map(|v| crate::shell::format_file_size(v.size_bytes))
                            .unwrap_or_default();
                        let res = movie.height.map(|h| format!("{h}p")).unwrap_or_default();
                        let mut parts = Vec::new();
                        if let Some(y) = state.tmdb_library_details.get(&movie.primary_fingerprint)
                            .and_then(|info| info.release_year.parse::<u32>().ok()).or(movie.year).filter(|&y| y > 0) {
                            parts.push(y.to_string());
                        }
                        if !res.is_empty() {
                            parts.push(res);
                        }
                        if let Some(ext) = std::path::Path::new(&movie.primary_file_path).extension().and_then(|e| e.to_str()).filter(|s| s.len() <= 5) {
                            parts.push(ext.to_uppercase());
                        }
                        if !size.is_empty() {
                            parts.push(size);
                        }
                        let meta_line = parts.join(" · ");
                        let card = UnifiedMediaCard {
                            id: &movie.primary_fingerprint,
                            title: &movie.display_title,
                            file_path: &movie.primary_file_path,
                            fingerprint: &movie.primary_fingerprint,
                            meta_line: &meta_line,
                            duration_secs: movie.duration_secs,
                            is_hdr: movie.is_hdr,
                            episode_tag: None,
                            progress: movie.progress,
                            resume_pos_secs: movie.resume_pos_secs,
                            is_watched: movie.is_watched,
                            tooltip: None,
                            is_remote: card_is_remote(&movie.primary_file_path),
                        };
                        render_unified_media_card(
                            ui,
                            card_rect,
                            poster_h,
                            &card,
                            state,
                            tokens,
                            textures,
                            action,
                            "lib_movie",
                        );
                    }
                });
                ui.add_space(gap);
            }
            let mut prefetch_list: Vec<(&str, PathBuf)> = Vec::new();
            for row in (visible.end..prefetch_end_row).chain((prefetch_start_row..visible.start).rev()) {
                for movie in movies.iter().skip(row * columns).take(columns) {
                    if let Some(p) = thumbnail_path(&movie.primary_fingerprint) {
                        prefetch_list.push((movie.primary_fingerprint.as_str(), p));
                    }
                }
            }
            if !prefetch_list.is_empty() {
                textures.prefetch(ui.ctx(), &prefetch_list);
            }
        });
}

fn render_series_grid(
    ui: &mut Ui,
    series: &[SeriesCardViewModel],
    positions: &HashMap<String, PlaybackPosition>,
    right_pad: f32,
    tokens: &ShellTokens,
    state: &mut ShellState,
    textures: &mut LruTextureCache,
    _action: &mut ShellAction,
) {
    if series.is_empty() {
        render_library_empty_state(ui, state, tokens, _action);
        return;
    }

    if state.library_view == crate::view_models::ViewMode::List {
        let avail_w = (ui.available_width() - right_pad).max(260.0);
        let total_table_w: f32 = state.series_list_col_widths.iter().sum::<f32>().max(avail_w);
        let header_titles = ["Name", "Seasons", "Episodes", "Status", "Year"];

        let mut sorted_series: Vec<&SeriesCardViewModel> = series.iter().collect();
        sorted_series.sort_by(|a, b| {
            let ord = match state.list_sort_col {
                1 => a.season_count.cmp(&b.season_count),
                2 => a.episode_count.cmp(&b.episode_count),
                3 => a
                    .episode_count
                    .saturating_sub(a.watched_count)
                    .cmp(&b.episode_count.saturating_sub(b.watched_count)),
                4 => a.year.unwrap_or(0).cmp(&b.year.unwrap_or(0)),
                _ => valor_core::path_utils::natural_cmp(&a.title, &b.title),
            };
            if state.list_sort_asc { ord } else { ord.reverse() }
        });

        egui::ScrollArea::horizontal()
            .id_salt("library_series_list_hscroll")
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.set_min_width(total_table_w);
                render_explorer_table_header(
                    ui,
                    "lib_series_col",
                    &header_titles,
                    &mut state.series_list_col_widths,
                    &mut state.list_sort_col,
                    &mut state.list_sort_asc,
                    total_table_w,
                    tokens,
                );
                ui.add_space(2.0);
                crate::ui_helpers::slim_vscroll_rows(
                    ui,
                    "library_series_list_table",
                    32.0,
                    sorted_series.len(),
                    |ui, visible| {
                        let w = &state.series_list_col_widths;
                        for (idx, item) in sorted_series
                            .iter()
                            .enumerate()
                            .skip(visible.start)
                            .take(visible.len())
                        {
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(total_table_w, 30.0),
                                Sense::click(),
                            );
                            let hover = row_resp.hovered();
                            if hover {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(3), tokens.hover_fill);
                            } else if idx % 2 == 1 {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::same(3),
                                    Color32::from_white_alpha(4),
                                );
                            }

                            let mut rx = row_rect.left();
                            let icon_rect = Rect::from_center_size(
                                egui::pos2(rx + 15.0, row_rect.center().y),
                                Vec2::splat(17.0),
                            );
                            ui.painter().rect_filled(
                                icon_rect,
                                CornerRadius::same(3),
                                title_color(&item.title, tokens),
                            );
                            ui.painter().text(
                                icon_rect.center(),
                                Align2::CENTER_CENTER,
                                title_letter(&item.title),
                                FontId::proportional(9.5),
                                Color32::WHITE,
                            );
                            let disp_title = truncate_text(
                                ui,
                                &item.title,
                                FontId::proportional(13.0),
                                (w[0] - 40.0).max(16.0),
                            );
                            ui.painter().text(
                                egui::pos2(rx + 32.0, row_rect.center().y),
                                Align2::LEFT_CENTER,
                                disp_title,
                                FontId::proportional(13.0),
                                if hover { tokens.accent } else { tokens.text_primary },
                            );
                            rx += w[0];

                            let seasons_str = format!(
                                "{} Season{}",
                                item.season_count,
                                if item.season_count == 1 { "" } else { "s" }
                            );
                            let eps_str = format!("{} Eps", item.episode_count);
                            let unwatched = item.episode_count.saturating_sub(item.watched_count);
                            let status_str = if item.is_completed {
                                "Completed".into()
                            } else if unwatched > 0 {
                                format!("{unwatched} left")
                            } else {
                                "All watched".into()
                            };
                            let year_str = item
                                .year
                                .filter(|&y| y > 0)
                                .map(|y| y.to_string())
                                .unwrap_or_else(|| "-".into());

                            let cells: [(&str, Color32); 4] = [
                                (&seasons_str, tokens.text_secondary),
                                (&eps_str, tokens.text_secondary),
                                (&status_str, if unwatched > 0 { tokens.accent } else { tokens.success }),
                                (&year_str, tokens.text_tertiary),
                            ];
                            for (ci, (val, col)) in cells.iter().enumerate() {
                                let cw = w[ci + 1];
                                ui.painter().vline(
                                    rx,
                                    row_rect.y_range(),
                                    Stroke::new(1.0, tokens.divider.gamma_multiply(0.35)),
                                );
                                let txt = truncate_text(
                                    ui,
                                    val,
                                    FontId::proportional(12.0),
                                    (cw - 14.0).max(10.0),
                                );
                                ui.painter().text(
                                    egui::pos2(rx + 9.0, row_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    txt,
                                    FontId::proportional(12.0),
                                    *col,
                                );
                                rx += cw;
                            }
                            ui.painter().hline(
                                row_rect.x_range(),
                                row_rect.bottom(),
                                Stroke::new(1.0, tokens.divider.gamma_multiply(0.35)),
                            );

                            if row_resp.clicked() {
                                state.selected_series = Some(item.series_key.clone());
                            }
                            if let Some(ep) = item.next_episode_item.as_ref().or_else(|| item.episodes.first()) {
                                attach_media_context_menu(
                                    &row_resp,
                                    &ep.file_path,
                                    &ep.fingerprint,
                                    &mut state.selected_media_info,
                                    _action,
                                );
                            }
                        }
                    },
                );
            });
        return;
    }

    let tiles = state.series_tiles && !state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let grid_w = (ui.available_width() - right_pad).max(1.);
    let gap = if tiles { 18. } else { 16. };
    let min_w = if tiles { 152. } else { 206. };
    let columns = (((grid_w + gap) / (min_w + gap)).floor() as usize).max(1);
    let card_w = ((grid_w + gap) / columns as f32 - gap).min(if tiles { 240. } else { 400. });
    let card_h = (card_w * if tiles { 1.5 } else { 9. / 16. }).round();
    let rows = series.len().div_ceil(columns);
    let total_rows = if rows > 0 { rows + 1 } else { 0 };
    let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let row_pitch = card_h + if netflix { 22. } else { 84. };

    crate::ui_helpers::slim_vscroll_rows(
        ui,
        "library_series_grid",
        row_pitch,
        total_rows,
        |ui, visible| {
            let page_rows = visible.len().max(1);
            let prefetch_end_row = (visible.end + page_rows).min(rows);
            let prefetch_start_row = visible.start.saturating_sub(page_rows);
            for row in visible.clone() {
                if row >= rows {
                    ui.allocate_space(Vec2::new(grid_w, 48.0));
                    continue;
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for item in series.iter().skip(row * columns).take(columns) {
                        ui.allocate_ui_with_layout(Vec2::new(card_w, row_pitch - 10.0), Layout::top_down(Align::Min), |ui| {
                let (surface, response) = ui.allocate_exact_size(
                    Vec2::new(card_w, card_h + if netflix { 0. } else { 64. }), Sense::click());
                let rect = Rect::from_min_size(surface.min, Vec2::new(card_w, card_h));
                let hovered = ui.rect_contains_pointer(surface);
                ui.painter().rect_filled(surface, 10, if hovered { tokens.hover_fill } else { tokens.card_fill });
                            if response.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if let Some(ep) = item.next_episode_item.as_ref().or_else(|| item.episodes.first()) {
                                if state.settings.skin_id.eq_ignore_ascii_case("netflix"){
                                    attach_media_context_menu(&response,&ep.file_path,&ep.fingerprint,&mut state.selected_media_info,_action);
                                    if crate::showcase::resume(ui,state,textures,ep,Some(&item.series_key),&item.title,rect,&response,positions.get(&ep.fingerprint).filter(|p| !p.completed).map_or(0., |p| p.position_secs),ep.duration,_action){
                                        state.selected_series=Some(item.series_key.clone());
                                        state.selected_series_season=None;
                                    }
                                    return;
                                }
                                attach_media_context_menu(
                                    &response,
                                    &ep.file_path,
                                    &ep.fingerprint,
                                    &mut state.selected_media_info,
                                    _action,
                                );
                            }

                            let tmdb_poster = state
                                .tmdb_info_for(&item.series_key)
                                .and_then(|i| if tiles {
                                    i.poster_path.clone().or_else(|| i.backdrop_path.clone())
                                } else {
                                    i.backdrop_path.clone().or_else(|| i.poster_path.clone())
                                });
                            let (tex_key, thumb_path) = if let Some(p) = tmdb_poster {
                                (p.to_string_lossy().into_owned(), Some(p))
                            } else if let Some(p) = thumbnail_path(&item.primary_fingerprint) {
                                (item.primary_fingerprint.clone(), Some(p))
                            } else if let Some((fp, p)) = item.episodes.iter().find_map(|e| {
                                thumbnail_path(&e.fingerprint).map(|p| (e.fingerprint.clone(), p))
                            }) {
                                (fp, Some(p))
                            } else {
                                (item.primary_fingerprint.clone(), None)
                            };

                            let mut drew_image = false;
                            if let Some(texture) = textures.get_or_request(ui.ctx(), &tex_key, thumb_path.as_ref()) {
                                let tile_radius = CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 };
                                ui.painter().rect_filled(rect, tile_radius, tokens.content_surface);
                                crate::design_tokens::paint_cover_image(ui, texture, rect, tile_radius);
                                if item.progress > 0.0 {
                                    let track = Rect::from_min_size(
                                        egui::pos2(rect.left() + 8.0, rect.bottom() - 7.0),
                                        Vec2::new((rect.width() - 16.0).max(4.0), 3.0),
                                    );
                                    ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(65));
                                    let bar = Rect::from_min_size(
                                        track.min,
                                        Vec2::new(track.width() * item.progress.clamp(0.0, 1.0), 3.0),
                                    );
                                    ui.painter().rect_filled(bar, CornerRadius::same(2), tokens.accent);
                                }
                                drew_image = true;
                            }
                            if !drew_image {
                                render_named_poster_card(
                                    ui,
                                    rect,
                                    &item.title,
                                    None,
                                    Some(item.progress),
                                    response.hovered(),
                                    tokens,
                                );
                            }
                            if item.episodes.iter().any(|e| e.is_hdr) {
                                let hdr_badge = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(34.0, 18.0));
                                ui.painter().rect_filled(hdr_badge, CornerRadius::same(4), Color32::from_black_alpha(188));
                                ui.painter().text(hdr_badge.center(), Align2::CENTER_CENTER, "HDR", FontId::proportional(10.0), Color32::WHITE);
                            }
                            if card_is_remote(&item.primary_file_path) {
                                let remote_badge = Rect::from_min_size(
                                    egui::pos2(rect.min.x + 8.0, rect.bottom() - 26.0),
                                    Vec2::new(52.0, 18.0),
                                );
                                ui.painter().rect_filled(remote_badge, CornerRadius::same(4), Color32::from_rgba_unmultiplied(20, 24, 40, 225));
                                ui.painter().text(remote_badge.center(), Align2::CENTER_CENTER, "REMOTE", FontId::proportional(10.0), Color32::from_rgb(140, 180, 255));
                            }

                if response.clicked() {
                    state.selected_series = Some(item.series_key.clone());
                    state.selected_series_season = None;
                }
                ui.painter().rect_stroke(surface, 10, Stroke::new(1.,
                    if hovered { tokens.accent } else { tokens.divider }), StrokeKind::Inside);
                let origin = rect.left_bottom() + Vec2::new(12., 18.);
                let font = FontId::proportional(14.);
                let title = truncate_text(ui, &item.title, font.clone(), (card_w - 60.).max(1.));
                ui.painter().text(origin, Align2::LEFT_CENTER, title, font, tokens.text_primary);
                let menu = Rect::from_min_size(rect.right_bottom() + Vec2::new(-42., 6.), Vec2::new(38., 26.));
                ui.scope_builder(egui::UiBuilder::new().max_rect(menu), |ui| {
                                    ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                                    ui.menu_button(RichText::new("•••").size(11.).color(tokens.text_secondary), |ui| {
                                        if ui.button("Change TMDB ID…").clicked() {
                                            *_action = ShellAction::ChangeTmdb(item.primary_fingerprint.clone());
                                            ui.close();
                                        }
                                    });
                                });
                            let tmdb_info = state.tmdb_info_for(&item.series_key);
                            let sub_text = if let Some(info) = tmdb_info {
                                let missing = (info.total_episodes as usize).saturating_sub(item.episode_count);
                                if missing > 0 {
                                    format!(
                                        "{} episodes · {} missing",
                                        item.episode_count, missing
                                    )
                                } else {
                                    format!("{} episodes · Complete", item.episode_count)
                                }
                            } else {
                                format!(
                                    "{} season{}, {} episode{}",
                                    item.season_count,
                                    if item.season_count == 1 { "" } else { "s" },
                                    item.episode_count,
                                    if item.episode_count == 1 { "" } else { "s" }
                                )
                            };
                let font = FontId::proportional(12.);
                let meta = truncate_text(ui, &sub_text, font.clone(), (card_w - 24.).max(1.));
                ui.painter().text(origin + Vec2::new(0., 23.), Align2::LEFT_CENTER, meta, font, tokens.text_secondary);
                        });
                    }
                });
                ui.add_space(gap);
            }
            let mut prefetch_list: Vec<(&str, PathBuf)> = Vec::new();
            for row in (visible.end..prefetch_end_row).chain((prefetch_start_row..visible.start).rev()) {
                for item in series.iter().skip(row * columns).take(columns) {
                    if let Some(p) = thumbnail_path(&item.primary_fingerprint) {
                        prefetch_list.push((item.primary_fingerprint.as_str(), p));
                    } else if let Some((fp, p)) = item.episodes.iter().find_map(|e| {
                        thumbnail_path(&e.fingerprint).map(|p| (e.fingerprint.as_str(), p))
                    }) {
                        prefetch_list.push((fp, p));
                    }
                }
            }
            if !prefetch_list.is_empty() {
                textures.prefetch(ui.ctx(), &prefetch_list);
            }
        });
}

fn sort_movie_cards(filtered: &mut Vec<MovieCardViewModel>, sort: crate::view_models::SortOption) {
    match sort {
        crate::view_models::SortOption::TitleAsc => filtered.sort_by(|a, b| {
            a.display_title
                .to_lowercase()
                .cmp(&b.display_title.to_lowercase())
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::TitleDesc => filtered.sort_by(|a, b| {
            b.display_title
                .to_lowercase()
                .cmp(&a.display_title.to_lowercase())
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::DateAddedDesc
        | crate::view_models::SortOption::RecentlyAdded => filtered.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| {
                    a.display_title
                        .to_lowercase()
                        .cmp(&b.display_title.to_lowercase())
                })
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::YearDesc => filtered.sort_by(|a, b| {
            b.year
                .unwrap_or(0)
                .cmp(&a.year.unwrap_or(0))
                .then_with(|| {
                    a.display_title
                        .to_lowercase()
                        .cmp(&b.display_title.to_lowercase())
                })
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::YearAsc => filtered.sort_by(|a, b| {
            a.year
                .unwrap_or(u32::MAX)
                .cmp(&b.year.unwrap_or(u32::MAX))
                .then_with(|| {
                    a.display_title
                        .to_lowercase()
                        .cmp(&b.display_title.to_lowercase())
                })
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::DurationDesc => filtered.sort_by(|a, b| {
            b.duration_secs
                .total_cmp(&a.duration_secs)
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::LastWatched => filtered.sort_by(|a, b| {
            b.last_watched_at
                .cmp(&a.last_watched_at)
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::Progress => filtered.sort_by(|a, b| {
            b.progress
                .unwrap_or(0.0)
                .total_cmp(&a.progress.unwrap_or(0.0))
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
        crate::view_models::SortOption::FileSizeDesc => filtered.sort_by(|a, b| {
            let sa = a.versions.first().map(|v| v.size_bytes).unwrap_or(0);
            let sb = b.versions.first().map(|v| v.size_bytes).unwrap_or(0);
            sb.cmp(&sa)
                .then_with(|| a.primary_fingerprint.cmp(&b.primary_fingerprint))
        }),
    }
}

pub fn render_library(
    outer_ui: &mut Ui,
    state: &mut ShellState,
    items: &[MediaItem],
    positions: &HashMap<String, PlaybackPosition>,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
) -> ShellAction {
    let available = outer_ui.max_rect();
    let pad_x = if available.width() >= 1100.0 {
        28.0
    } else {
        20.0
    };
    let page_rect = Rect::from_min_max(
        egui::pos2(available.left()+pad_x,available.top()+if state.settings.skin_id.eq_ignore_ascii_case("netflix"){16.}else{10.}),
        egui::pos2(available.right(), available.bottom()),
    );
    let mut page = outer_ui.new_child(egui::UiBuilder::new().max_rect(page_rect));
    page.set_clip_rect(page_rect);
    let ui = &mut page;
    state.ensure_library_models(items, positions);
    let active_items = std::sync::Arc::clone(&state.library_cache.active_items);
    let movies = std::sync::Arc::clone(&state.library_cache.movies);
    let series = std::sync::Arc::clone(&state.library_cache.series);
    let other_videos = std::sync::Arc::clone(&state.library_cache.other_videos);
    let mut action = ShellAction::None;
    if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        if let Some(series) = state.selected_series.as_ref().and_then(|k|series.iter().find(|s| &s.series_key==k)) {
            return render_series_detail_page(ui,series,state,positions,textures);
        }
    }
    {
        let id = egui::Id::new("library_movie");
        if let Some(movie) = ui.ctx().data(|d|d.get_temp::<String>(id)).and_then(|fp|active_items.iter().find(|m|m.fingerprint==fp)) {
            let start = positions.get(&movie.fingerprint).filter(|p|!p.completed).map_or(0.,|p|p.position_secs);
            crate::ui_helpers::slim_vscroll(ui,"movie_feature",|ui|{
                let info = state.tmdb_library_details.get(&movie.fingerprint);
                let tex = crate::showcase::art(ui,state,textures,&movie.fingerprint,None,true);
                crate::showcase::ambient(ui,tex.as_ref(),false);
                let width = ui.available_width() - 24.;
                let poster = (width * 0.28).clamp(100., 290.);
                ui.add_space(8.);
                ui.horizontal_top(|ui| {
                    let (r,_) = ui.allocate_exact_size(Vec2::new(poster,poster*1.5),Sense::hover());
                    ui.painter().rect_filled(r,14,tokens.field_fill);
                    if let Some(t) = tex { crate::design_tokens::paint_cover_image(ui,&t,r,CornerRadius::same(14)); }
                    ui.add_space(18.);
                    ui.vertical(|ui| {
                        ui.set_width((width-poster-36.).max(120.));
                        if detail_back(ui,"← All movies") || (!state.settings_modal_open && !ui.ctx().egui_wants_keyboard_input()
                            && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                            ui.ctx().data_mut(|d| d.remove::<String>(id));
                        }
                        ui.add_space(14.);
                        let title = info.map(|i|i.name.as_str()).filter(|t|!t.is_empty()).unwrap_or(&movie.title);
                        ui.label(RichText::new(title).size((width*0.036).clamp(26.,42.)).color(tokens.text_primary));
                        ui.add_space(12.);
                        let mut tags = vec![];
                        if let Some(i) = info {
                            if !i.release_year.is_empty() { tags.push(i.release_year.clone()); }
                            tags.extend(i.genres.iter().take(3).cloned());
                            if let Some(rating) = state.display_rating(i) { tags.push(format!("★ {rating:.1}")); }
                        }
                        if movie.duration > 0. { tags.push(crate::view_models::format_duration_compact(movie.duration)); }
                        ui.label(RichText::new(tags.join("  ·  ")).color(tokens.text_secondary));
                        if let Some(i) = info {
                            ui.add_space(14.);
                            ui.label(RichText::new(&i.overview).size(15.));
                            if !i.directors.is_empty() { ui.add_space(8.); ui.weak(format!("Directed by {}",i.directors.join(", "))); }
                        }
                        ui.add_space(20.);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(10.);
                            ui.spacing_mut().button_padding = Vec2::new(18., 10.);
                            let label = if start > 0. { "▶   Resume".to_owned() } else { "▶  Play".into() };
                            if ui.add(egui::Button::new(RichText::new(label).color(Color32::BLACK)).fill(Color32::WHITE).corner_radius(22).min_size(Vec2::new(108.,42.))).clicked() {
                                action=ShellAction::PlayMediaFromMiniBar { path:movie.file_path.clone().into(),start_secs:start,audio_only:false };
                            }
                            let fav = state.favourites.contains(&movie.fingerprint);
                            if crate::icons::love_button(ui, fav, tokens.text_primary).clicked() {
                                action=ShellAction::ToggleFavourite(movie.fingerprint.clone());
                            }
                            detail_menu(ui,&movie.fingerprint,&mut action);
                        });
                    });
                });
                if let Some(info) = info { cast_strip(ui,textures,info); }
            });
            return action;
        }
    }

    let accent_container = tokens.accent;
    let on_accent_container = crate::ui_kit::contrast_on_accent(tokens.accent);
    let playlist_count = state
        .playlists
        .iter()
        .filter(|c| c.collection_type == "playlist")
        .count();

    let render_left_controls = |ui: &mut Ui, state: &mut ShellState| {
        egui::Frame::new()
            .fill(tokens.field_fill)
            .stroke(Stroke::new(1.0, tokens.divider))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(3))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut slots: Vec<(LibraryTab, &str, Rect, egui::Response, bool)> = Vec::with_capacity(4);
                let mut active_tab_key = None;
                let mut active_tab_rect = None;
                for (tab, label, count) in [
                    (LibraryTab::Movies, "Movies", movies.len()),
                    (LibraryTab::Series, "Series", series.len()),
                    (LibraryTab::Playlists, "Playlists", playlist_count),
                    (LibraryTab::Videos, "Videos", other_videos.len()),
                ] {
                    let active = state.library_tab == tab
                        && state.library_subview == crate::shell_state::LibrarySubView::Category;
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(66.0, 26.0), Sense::click());
                    let resp = resp.on_hover_text(format!("{label} ({count})"));
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if active {
                        active_tab_key = Some(tab);
                        active_tab_rect = Some(r);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(8), tokens.hover_fill);
                    }
                    slots.push((tab, label, r, resp, active));
                }

                if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
                    ui,
                    egui::Id::new("valor_fallback_lib_tabs_glide"),
                    active_tab_key,
                    active_tab_rect,
                    state.settings_reduce_motion,
                ) {
                    ui.painter().rect_filled(glide_r, CornerRadius::same(8), accent_container);
                }

                for (tab, label, r, resp, active) in slots {
                    let text_col = if active { on_accent_container } else { tokens.text_secondary };
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.5),
                        text_col,
                    );
                    if resp.clicked() {
                        state.library_subview = crate::shell_state::LibrarySubView::Category;
                        state.library_tab = tab;
                        state.selected_series = None;
                    }
                }
            });
    };

    let titlebar_has_tabs: bool = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::new("valor_titlebar_has_lib_tabs")))
        .unwrap_or(false);
    if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        let width = ui.available_width();
        let (header, _) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::hover());
        let slot = ((width - 100.) / 4.).clamp(28., 94.);
        let tabs = Rect::from_center_size(header.center() - Vec2::new(44.,0.), Vec2::new(slot*4.+8., 40.));
        ui.painter().rect_filled(tabs, 20.0, Color32::from_rgb(13, 12, 18));
        let netflix_tabs = [
            (LibraryTab::Movies, "Movies"),
            (LibraryTab::Series, "Shows"),
            (LibraryTab::Videos, "Videos"),
            (LibraryTab::Playlists, "Playlists"),
        ];
        let mut nf_slots: Vec<(LibraryTab, &str, Rect, egui::Response, bool)> = Vec::with_capacity(4);
        let mut nf_active_key = None;
        let mut nf_active_rect = None;
        for (idx, (tab, label)) in netflix_tabs.into_iter().enumerate() {
            let r = Rect::from_min_size(tabs.min + Vec2::new(4.0 + idx as f32 * slot, 4.0), Vec2::new(slot-2., 32.0));
            let response = ui.interact(r, ui.id().with(("netflix_library_tab", idx)), Sense::click());
            let selected = state.library_tab == tab && state.library_subview == crate::shell_state::LibrarySubView::Category;
            if selected {
                nf_active_key = Some(tab);
                nf_active_rect = Some(r);
            } else if response.hovered() {
                ui.painter().rect_filled(r, 17.0, Color32::from_gray(42));
            }
            nf_slots.push((tab, label, r, response, selected));
        }
        // Same sliding pill as the default library tabs (purple fill kept).
        if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
            ui,
            egui::Id::new("valor_netflix_lib_tabs_glide"),
            nf_active_key,
            nf_active_rect,
            state.settings_reduce_motion,
        ) {
            ui.painter().rect_filled(glide_r, 17., Color32::from_rgb(46, 37, 72));
            ui.painter().rect_stroke(glide_r,17.,Stroke::new(1.,Color32::from_rgb(145,115,249)),StrokeKind::Inside);
        }
        for (tab, label, r, response, _selected) in nf_slots {
            let font = FontId::proportional(13.);
            let label_width = ui.painter().layout_no_wrap(label.into(), font.clone(), tokens.text_primary).size().x;
            let c = r.center() - Vec2::new(if slot >= 86. { (label_width + 6.) * 0.5 } else { 0. }, 0.);
            let stroke = Stroke::new(1.4, tokens.text_primary);
            match tab {
                LibraryTab::Movies => {
                    ui.painter().circle_stroke(c, 7., stroke);
                    for (x,y) in [(-3.,-2.), (2.,-3.), (3.,2.),(-2.,3.)] {
                        ui.painter().circle_filled(c + Vec2::new(x,y), 1.5, stroke.color);
                    }
                }
                LibraryTab::Series | LibraryTab::Videos => {
                    ui.painter().rect_stroke(Rect::from_center_size(c, Vec2::new(15.,11.)),2.,stroke,StrokeKind::Inside);
                    if tab == LibraryTab::Series {
                        ui.painter().line_segment([c + Vec2::new(-4.,-9.), c + Vec2::new(0.,-5.)],stroke);
                        ui.painter().line_segment([c + Vec2::new(4.,-9.), c + Vec2::new(0.,-5.)],stroke);
                    } else { ui.painter().text(c,Align2::CENTER_CENTER,"▶",FontId::proportional(8.),stroke.color); }
                }
                LibraryTab::Playlists => for y in [-4.,0.,4.] {
                    ui.painter().line_segment([c + Vec2::new(-5.,y),c + Vec2::new(5.,y)],stroke);
                }
            }
            if slot >= 86. {
                ui.painter().text(c + Vec2::new(14.,0.), Align2::LEFT_CENTER, label, font, tokens.text_primary);
            } else {
                response.clone().on_hover_text(label);
            }
            if response.clicked() {
                state.library_tab = tab;
                state.library_subview = crate::shell_state::LibrarySubView::Category;
                state.selected_series = None;
            }
        }
        let popup = crate::shell_state::ActivePopupMenu::Filter;
        let r = Rect::from_center_size(tabs.right_center() + Vec2::new(27., 0.), Vec2::splat(38.));
        let stream = r.translate(Vec2::new(40.,0.));
        if crate::shell::stream_button(ui, stream, tokens) {
            action = ShellAction::OpenNetworkStreamDialog;
        }
        let response = ui.interact(r, ui.scope_id().with("library_filter"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Filters and sorting");
        let active = state.filter_choice.is_active() || state.active_popup == Some(popup);
        if active || response.hovered() { ui.painter().rect_filled(r, 19, tokens.hover_fill); }
        crate::icons::paint_asset(ui.painter(), r.shrink(9.), "sliders",
            if active || response.hovered() { tokens.accent } else { tokens.text_primary });
        if response.clicked() {
            state.titlebar_popup_anchor = Pos2::new(r.left(), r.bottom() + 6.);
            state.toggle_popup(popup);
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("valor_popup_opened_this_frame"), true));
        }
        ui.add_space(12.0);
    } else if !titlebar_has_tabs {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            render_left_controls(ui, state);
        });
        ui.add_space(spacing::PAD_8);
    }

    #[derive(Clone, PartialEq, Eq)]
    struct LibraryCueKey {
        fav_only: bool,
        tab: LibraryTab,
        series: Option<String>,
    }
    let fav_only = state.library_subview == crate::shell_state::LibrarySubView::Favourites;
    let cue_key = LibraryCueKey {
        fav_only,
        tab: state.library_tab,
        series: if fav_only { None } else { state.selected_series.clone() },
    };
    let (cue_opacity, cue_dy) = crate::ui_helpers::arke_cue_transition(
        ui,
        egui::Id::new("valor_lib_content_cue"),
        cue_key,
        state.settings_reduce_motion,
    );

    if let Some(series_key) = state.selected_series.clone() {
        if let Some(item) = state
            .library_cache
            .series_index
            .get(&series_key)
            .and_then(|&idx| series.get(idx))
        {
            let clip_r = ui.available_rect_before_wrap();
            let anim_r = clip_r.translate(Vec2::new(0.0, cue_dy));
            let mut series_ui = ui.new_child(egui::UiBuilder::new().max_rect(anim_r));
            series_ui.set_clip_rect(clip_r);
            if cue_opacity < 0.999 {
                series_ui.set_opacity(cue_opacity);
            }
            action = render_series_detail_page(&mut series_ui, item, state, positions, textures);
        } else {
            state.selected_series = None;
            state.selected_series_season = None;
        }
    } else {
        #[derive(Clone, PartialEq, Eq)]
        struct TabFilterKey {
            sig: Option<crate::shell_state::LibraryModelSig>,
            fav_only: bool,
            tab: LibraryTab,
            filter: FilterPill,
            choice: crate::shell_state::FilterChoice,
            search: String,
            sort: crate::view_models::SortOption,
            fav_count: usize,
        }
        #[derive(Clone)]
        struct TabFilterCache {
            key: TabFilterKey,
            movies: std::sync::Arc<Vec<MovieCardViewModel>>,
            series: std::sync::Arc<Vec<SeriesCardViewModel>>,
            videos: std::sync::Arc<Vec<MovieCardViewModel>>,
        }

        let fav_only = state.library_subview == crate::shell_state::LibrarySubView::Favourites;
        let cur_key = TabFilterKey {
            sig: state.library_cache.sig.clone(),
            fav_only,
            tab: state.library_tab,
            filter: state.library_filter,
            choice: state.filter_choice.clone(),
            search: String::new(),
            sort: state.library_sort,
            fav_count: state.favourites.len(),
        };
        let cache_id = egui::Id::new("valor_lib_tab_filter_cache");
        let cached_opt: Option<TabFilterCache> = ui
            .ctx()
            .data(|d| d.get_temp::<TabFilterCache>(cache_id))
            .filter(|c| c.key == cur_key);

        let cached = if let Some(c) = cached_opt {
            c
        } else {
            let mut f_movies = Vec::new();
            let mut f_series = Vec::new();
            let mut f_videos = Vec::new();
            if !fav_only {
                match state.library_tab {
                    LibraryTab::Movies => {
                        f_movies = movies
                            .iter()
                            .filter(|m| {
                                movie_matches(m, state.library_filter, &state.filter_choice, "") && library_facets_match(state, &m.primary_fingerprint, &m.primary_file_path, m.year, m.duration_secs)
                            })
                            .cloned()
                            .collect();
                        sort_movie_cards(&mut f_movies, state.library_sort);
                    }
                    LibraryTab::Series => {
                        f_series = series
                            .iter()
                            .filter(|s| {
                                series_matches(s, state.library_filter, &state.filter_choice, "") && library_facets_match(state, &s.primary_fingerprint, &s.primary_file_path, s.year, s.episodes.first().map_or(0., |e| e.duration))
                            })
                            .cloned()
                            .collect();
                        match state.library_sort {
                            crate::view_models::SortOption::TitleAsc => f_series.sort_by(|a, b| {
                                a.title
                                    .to_lowercase()
                                    .cmp(&b.title.to_lowercase())
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::TitleDesc => f_series.sort_by(|a, b| {
                                b.title
                                    .to_lowercase()
                                    .cmp(&a.title.to_lowercase())
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::DateAddedDesc
                            | crate::view_models::SortOption::RecentlyAdded => f_series.sort_by(|a, b| {
                                b.created_at
                                    .cmp(&a.created_at)
                                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::YearDesc => f_series.sort_by(|a, b| {
                                b.year
                                    .unwrap_or(0)
                                    .cmp(&a.year.unwrap_or(0))
                                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::YearAsc => f_series.sort_by(|a, b| {
                                a.year
                                    .unwrap_or(u32::MAX)
                                    .cmp(&b.year.unwrap_or(u32::MAX))
                                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::DurationDesc => f_series.sort_by(|a, b| {
                                let da: f64 = a.episodes.iter().map(|e| e.duration).sum();
                                let db: f64 = b.episodes.iter().map(|e| e.duration).sum();
                                db.total_cmp(&da).then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::LastWatched => f_series.sort_by(|a, b| {
                                b.last_watched_at
                                    .cmp(&a.last_watched_at)
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::Progress => f_series.sort_by(|a, b| {
                                b.progress
                                    .total_cmp(&a.progress)
                                    .then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                            crate::view_models::SortOption::FileSizeDesc => f_series.sort_by(|a, b| {
                                let sa: u64 = a.episodes.iter().map(|e| e.size_bytes).sum();
                                let sb: u64 = b.episodes.iter().map(|e| e.size_bytes).sum();
                                sb.cmp(&sa).then_with(|| a.series_key.cmp(&b.series_key))
                            }),
                        }
                    }
                    LibraryTab::Videos => {
                        f_videos = other_videos
                            .iter()
                            .filter(|m| {
                                movie_matches(m, state.library_filter, &state.filter_choice, "") && library_facets_match(state, &m.primary_fingerprint, &m.primary_file_path, m.year, m.duration_secs)
                            })
                            .cloned()
                            .collect();
                        sort_movie_cards(&mut f_videos, state.library_sort);
                    }
                    LibraryTab::Playlists => {}
                }
            }
            let built = TabFilterCache {
                key: cur_key,
                movies: std::sync::Arc::new(f_movies),
                series: std::sync::Arc::new(f_series),
                videos: std::sync::Arc::new(f_videos),
            };
            ui.ctx().data_mut(|d| d.insert_temp(cache_id, built.clone()));
            built
        };

        let right_pad = pad_x;
        let content_right = ui.max_rect().max.x.max(ui.cursor().min.x + 200.0);
        let content_rect = Rect::from_min_max(
            ui.cursor().min,
            egui::pos2(content_right, ui.max_rect().bottom().max(ui.cursor().min.y + 100.0)),
        );
        let anim_content_rect = content_rect.translate(Vec2::new(0.0, cue_dy));
        let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(anim_content_rect));
        content_ui.set_clip_rect(content_rect);
        if cue_opacity < 0.999 {
            content_ui.set_opacity(cue_opacity);
        }

        let active_tab_count: usize;

        if fav_only {
            active_tab_count = render_favourites_view(
                &mut content_ui,
                &active_items,
                positions,
                right_pad,
                state,
                tokens,
                textures,
                &mut action,
            );
        } else {
            match state.library_tab {
                LibraryTab::Movies => {
                    active_tab_count = cached.movies.len();
                    render_movie_grid(
                        &mut content_ui,
                        &cached.movies,
                        right_pad,
                        state,
                        tokens,
                        textures,
                        &mut action,
                    );
                }
                LibraryTab::Series => {
                    active_tab_count = cached.series.len();
                    render_series_grid(
                        &mut content_ui,
                        &cached.series,
                        positions,
                        right_pad,
                        tokens,
                        state,
                        textures,
                        &mut action,
                    );
                }
                LibraryTab::Videos => {
                    active_tab_count = cached.videos.len();
                    render_movie_grid(
                        &mut content_ui,
                        &cached.videos,
                        right_pad,
                        state,
                        tokens,
                        textures,
                        &mut action,
                    );
                }
                LibraryTab::Playlists => {
                    active_tab_count = playlist_count;
                    crate::playlists_tab::render_playlists_view(
                        &mut content_ui,
                        state,
                        &active_items,
                        tokens,
                        textures,
                        &mut action,
                    );
                }
            }
        }
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("valor_library_active_count"), active_tab_count));

    }
    action
}

pub fn compute_history_summary(sessions: &[WatchSession]) -> (String, usize) {
    let display_sessions = if sessions.is_empty() {
        sample_history_sessions()
    } else {
        sessions.to_vec()
    };
    let total_watch_secs: f64 = display_sessions
        .iter()
        .map(|s| (s.end_pos_secs - s.start_pos_secs).abs())
        .sum();
    let total_hours = (total_watch_secs / 3600.0).floor() as u64;
    let total_mins = ((total_watch_secs % 3600.0) / 60.0).floor() as u64;
    let watch_time_str = if total_hours > 0 {
        format!("{}h {}m", total_hours, total_mins)
    } else {
        format!("{}m", total_mins.max(1))
    };
    (watch_time_str, display_sessions.len())
}

pub fn render_history(
    outer_ui: &mut Ui,
    state: &mut ShellState,
    entries: &[HistoryEntry],
    sessions: &[WatchSession],
    items: &[MediaItem],
    tokens: &ShellTokens,
    _textures: &mut LruTextureCache,
) -> ShellAction {
    let available = outer_ui.max_rect();
    let page_rect = Rect::from_min_max(
        egui::pos2(available.left(), available.top() + 8.0),
        egui::pos2(available.right(), available.bottom()),
    );
    let mut page = outer_ui.new_child(egui::UiBuilder::new().max_rect(page_rect));
    page.set_clip_rect(page_rect);
    let ui = &mut page;
    let mut action = ShellAction::None;

    let cf_bg = tokens.content_surface;
    let cf_surface = tokens.window_bg;
    let cf_surface_alt = tokens.field_fill;
    let cf_border = tokens.divider;
    let cf_border_subtle = tokens.divider;
    let cf_tick = tokens.text_tertiary;
    let cf_orange = tokens.accent;
    let cf_orange_soft = tokens.accent;
    let cf_text_primary = tokens.text_primary;
    let cf_text_muted = tokens.text_secondary;
    let cf_text_dim = tokens.text_tertiary;
    let cf_green = tokens.success;

    ui.painter().rect_filled(page_rect, CornerRadius::ZERO, cf_bg);

    let mouse_on_window = ui.ctx().input(|i| i.pointer.latest_pos().is_some());
    ui.style_mut().spacing.scroll = egui::style::ScrollStyle::floating();

    let container_w = (available.width() - 48.0).clamp(320.0, 980.0);
    let side_pad = ((page_rect.width() - container_w) * 0.5).max(16.0);

    egui::ScrollArea::vertical()
        .id_salt("history_page_scroll")
        .auto_shrink([false; 2])
        .scroll_bar_visibility(if mouse_on_window {
            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        } else {
            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(Vec2::new(container_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(container_w);
                    ui.add_space(spacing::PAD_16);

            let picker_open_id = ui.scope_id().with("gh_date_picker_open");
            let picker_month_id = ui.scope_id().with("gh_date_picker_ym");
            let mut picker_open: bool = ui.data(|d| d.get_temp(picker_open_id)).unwrap_or(false);
            let today_local = chrono::Local::now().date_naive();
            let (mut cal_year, mut cal_month): (i32, u32) = ui
                .data(|d| d.get_temp(picker_month_id))
                .unwrap_or((chrono::Datelike::year(&today_local), chrono::Datelike::month(&today_local)));

            let date_btn_rect_id = ui.scope_id().with("gh_date_btn_rect");
            let mut date_btn_rect: Rect = ui.data(|d| d.get_temp(date_btn_rect_id)).unwrap_or(Rect::NOTHING);

            if picker_open {
                let cal_w = 274.0;
                let cal_pos = Pos2::new(
                    (date_btn_rect.right() - cal_w).max(available.left() + 12.0),
                    date_btn_rect.bottom() + 6.0,
                );
                let mut active_dates: std::collections::HashSet<chrono::NaiveDate> = std::collections::HashSet::new();
                for s in sessions {
                    active_dates.insert(s.start_time.with_timezone(&chrono::Local).date_naive());
                }
                let cal_area = egui::Area::new(ui.scope_id().with("gh_date_picker_area"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(cal_pos)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(22, 27, 34))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(48, 54, 61)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.set_width(cal_w - 24.0);
                                let first_of_month = chrono::NaiveDate::from_ymd_opt(cal_year, cal_month, 1).unwrap_or(today_local);
                                ui.horizontal(|ui| {
                                    if ui.add(egui::Button::new("‹").min_size(Vec2::new(26.0, 24.0))).clicked() {
                                        if cal_month == 1 {
                                            cal_month = 12;
                                            cal_year -= 1;
                                        } else {
                                            cal_month -= 1;
                                        }
                                    }
                                    ui.with_layout(Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                                        ui.label(RichText::new(first_of_month.format("%B %Y").to_string()).size(13.0).strong().color(Color32::from_rgb(240, 246, 252)));
                                    });
                                    if ui.add(egui::Button::new("›").min_size(Vec2::new(26.0, 24.0))).clicked() {
                                        if cal_month == 12 {
                                            cal_month = 1;
                                            cal_year += 1;
                                        } else {
                                            cal_month += 1;
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                let cell_sz = 32.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for wd in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] {
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(cell_sz, 20.0), Sense::hover());
                                        ui.painter().text(r.center(), Align2::CENTER_CENTER, wd, FontId::proportional(11.0), Color32::from_rgb(139, 148, 158));
                                    }
                                });
                                let start_offset = chrono::Datelike::weekday(&first_of_month).num_days_from_sunday() as i64;
                                let next_month = if cal_month == 12 {
                                    chrono::NaiveDate::from_ymd_opt(cal_year + 1, 1, 1)
                                } else {
                                    chrono::NaiveDate::from_ymd_opt(cal_year, cal_month + 1, 1)
                                }.unwrap_or(today_local);
                                let days_in_month = next_month.signed_duration_since(first_of_month).num_days();
                                let total_cells = start_offset + days_in_month;
                                let rows = (total_cells + 6) / 7;
                                for row in 0..rows {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        for col in 0..7 {
                                            let idx = row * 7 + col;
                                            let day_num = idx - start_offset + 1;
                                            if day_num >= 1 && day_num <= days_in_month {
                                                let d = chrono::NaiveDate::from_ymd_opt(cal_year, cal_month, day_num as u32).unwrap_or(today_local);
                                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(cell_sz), Sense::click());
                                                let is_sel = state.history_selected_day == Some(d);
                                                let is_today = d == today_local;
                                                let has_data = active_dates.contains(&d);
                                                if resp.hovered() {
                                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                                }
                                                let bg = if is_sel {
                                                    Color32::from_rgb(31, 111, 235)
                                                } else if resp.hovered() {
                                                    Color32::from_rgb(48, 54, 61)
                                                } else if has_data {
                                                    Color32::from_rgb(14, 68, 41)
                                                } else {
                                                    Color32::TRANSPARENT
                                                };
                                                ui.painter().rect_filled(r, CornerRadius::same(6), bg);
                                                if is_today && !is_sel {
                                                    ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, Color32::from_rgb(88, 166, 255)), StrokeKind::Inside);
                                                }
                                                ui.painter().text(
                                                    r.center(),
                                                    Align2::CENTER_CENTER,
                                                    day_num.to_string(),
                                                    FontId::proportional(12.0),
                                                    if is_sel || has_data { Color32::WHITE } else { Color32::from_rgb(201, 209, 217) },
                                                );
                                                if resp.clicked() {
                                                    state.history_selected_day = Some(d);
                                                    picker_open = false;
                                                }
                                            } else {
                                                ui.allocate_exact_size(Vec2::splat(cell_sz), Sense::hover());
                                            }
                                        }
                                    });
                                    ui.add_space(2.0);
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("Today").clicked() {
                                        state.history_selected_day = Some(today_local);
                                        picker_open = false;
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.button("Clear").clicked() {
                                            state.history_selected_day = None;
                                            picker_open = false;
                                        }
                                    });
                                });
                            });
                    });
                if ui.input(|i| i.pointer.any_click()) {
                    if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                        if !cal_area.response.rect.contains(pos) && !date_btn_rect.contains(pos) {
                            picker_open = false;
                        }
                    }
                }
            }
            ui.data_mut(|d| {
                d.insert_temp(picker_open_id, picker_open);
                d.insert_temp(picker_month_id, (cal_year, cal_month));
            });

            if state.confirm_clear_history {
                egui::Window::new("Clear all watch history?")
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.label(
                            "Watch sessions will be cleared. Resume positions can be reset separately.",
                        );
                        ui.checkbox(
                            &mut state.clear_history_reset_positions,
                            "Also reset resume positions",
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Cancel").clicked() {
                                state.confirm_clear_history = false;
                            }
                            if ui.button("Clear").clicked() {
                                state.confirm_clear_history = false;
                                action = ShellAction::ClearHistory {
                                    reset_positions: state.clear_history_reset_positions,
                                };
                            }
                        });
                    });
            }

            let filtered: Vec<_> = entries
                .iter()
                .filter(|e| {
                    state.history_search.trim().is_empty()
                        || e.current_item_title
                            .to_lowercase()
                            .contains(&state.history_search.to_lowercase())
                })
                .collect();
            let display_sessions = sessions.to_vec();

            let _ = &filtered;
            let _ = cf_orange_soft;
            let _ = (cf_surface, cf_border, cf_tick, cf_border_subtle, cf_text_dim);

            ui.add_space(spacing::PAD_4);

            let current_year = chrono::Datelike::year(&chrono::Local::now().date_naive());
            let year_state_id = ui.scope_id().with("gh_selected_year");
            let mut selected_year: Option<i32> = ui.data(|d| d.get_temp(year_state_id)).unwrap_or(Some(current_year));

            let mut years: Vec<i32> = display_sessions
                .iter()
                .map(|s| chrono::Datelike::year(&s.start_time.with_timezone(&chrono::Local).date_naive()))
                .collect();
            for offset in 0..4 {
                years.push(current_year - offset);
            }
            years.sort_unstable_by(|a, b| b.cmp(a));
            years.dedup();

            let mut day_counts: HashMap<chrono::NaiveDate, (usize, f64)> = HashMap::new();
            for s in &display_sessions {
                let d = s.start_time.with_timezone(&chrono::Local).date_naive();
                let dur = (s.end_pos_secs - s.start_pos_secs).abs().max(1.0);
                let entry = day_counts.entry(d).or_insert((0, 0.0));
                entry.0 += 1;
                entry.1 += dur;
            }
            let aggregates: Vec<(chrono::NaiveDate, usize, f64)> = day_counts
                .into_iter()
                .map(|(d, (c, dur))| (d, c, dur))
                .collect();

            let today = chrono::Local::now().date_naive();
            let heatmap_layout = crate::view_models::calculate_heatmap_layout(&aggregates, today);

            let count_label = if heatmap_layout.total_sessions_365 == 1 {
                "1 session in the last year".to_string()
            } else {
                format!("{} sessions in the last year", heatmap_layout.total_sessions_365)
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(count_label)
                        .size(15.0)
                        .strong()
                        .color(cf_text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for &yr in years.iter().rev() {
                        let is_active = selected_year == Some(yr);
                        let (yr_rect, yr_resp) = ui.allocate_exact_size(Vec2::new(52.0, 24.0), Sense::click());
                        if yr_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let bg = if is_active {
                            cf_orange
                        } else if yr_resp.hovered() {
                            cf_surface_alt
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(yr_rect, CornerRadius::same(8), bg);
                        ui.painter().text(
                            yr_rect.center(),
                            Align2::CENTER_CENTER,
                            yr.to_string(),
                            FontId::proportional(12.0),
                            if is_active { Color32::from_rgb(18, 18, 20) } else { cf_text_muted },
                        );
                        if yr_resp.clicked() {
                            selected_year = if is_active { None } else { Some(yr) };
                            state.history_selected_day = None;
                        }
                    }
                });
            });
            ui.add_space(8.0);

            let gh_card_bg = tokens.window_bg;
            let gh_card_border = tokens.divider;
            let gh_text_muted = tokens.text_secondary;
            let gh_text_label = tokens.text_primary;
            let gh_level_0 = tokens.field_fill;
            let gh_level_0_border = tokens.divider;
            let gh_level_1 = tokens.accent.gamma_multiply(0.32);
            let gh_level_2 = tokens.accent.gamma_multiply(0.55);
            let gh_level_3 = tokens.accent.gamma_multiply(0.78);
            let gh_level_4 = tokens.accent;

            let total_weeks = heatmap_layout.total_weeks.max(53);
            let label_w = 26.0;
            let card_target_w = ui.available_width().min(620.0);
            let avail_for_grid = (card_target_w - 28.0 - label_w).max(150.0);
            let step_x = avail_for_grid / total_weeks as f32;
            let col_spacing = (step_x * 0.18).clamp(1.0, 2.5);
            let sq_size = (step_x - col_spacing).clamp(2.2, 9.5);
            let actual_step_x = sq_size + col_spacing;
            let grid_total_w = label_w + total_weeks as f32 * actual_step_x;

            let mut hovered_cell: Option<(Rect, String)> = None;

            Frame::new()
                .fill(gh_card_bg)
                .stroke(Stroke::new(1.0, gh_card_border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(grid_total_w);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_exact_size(Vec2::new(label_w, 18.0), Sense::hover());
                        let start_x = ui.cursor().min.x;
                        for ml in &heatmap_layout.month_labels {
                            let x_offset = ml.col_index as f32 * actual_step_x;
                            ui.painter().text(
                                Pos2::new(start_x + x_offset, ui.cursor().min.y + 7.0),
                                Align2::LEFT_CENTER,
                                ml.name,
                                FontId::proportional(11.5),
                                gh_text_label,
                            );
                        }
                        ui.allocate_exact_size(Vec2::new(total_weeks as f32 * actual_step_x, 18.0), Sense::hover());
                    });
                    ui.add_space(3.0);

                    let mut day_cell_map = HashMap::new();
                    for day in &heatmap_layout.days {
                        day_cell_map.insert((day.col_index, day.row_index), day);
                    }

                    let days = ["", "Mon", "", "Wed", "", "Fri", ""];
                    for (day_idx, day_name) in days.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_spacing;
                            let (lbl_rect, _) = ui.allocate_exact_size(Vec2::new(label_w - col_spacing, sq_size), Sense::hover());
                            if !day_name.is_empty() {
                                ui.painter().text(
                                    Pos2::new(lbl_rect.left(), lbl_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    *day_name,
                                    FontId::proportional(11.5),
                                    gh_text_label,
                                );
                            }

                            for col in 0..total_weeks {
                                if let Some(day) = day_cell_map.get(&(col, day_idx)) {
                                    let cell_tint = match day.intensity {
                                        0 => gh_level_0,
                                        1 => gh_level_1,
                                        2 => gh_level_2,
                                        3 => gh_level_3,
                                        _ => gh_level_4,
                                    };

                                    let (cell_rect, resp) = ui.allocate_exact_size(Vec2::splat(sq_size), egui::Sense::click());
                                    ui.painter().rect_filled(cell_rect, CornerRadius::same(2), cell_tint);
                                    if day.intensity == 0 {
                                        ui.painter().rect_stroke(
                                            cell_rect,
                                            CornerRadius::same(2),
                                            Stroke::new(1.0, gh_level_0_border),
                                            StrokeKind::Inside,
                                        );
                                    }

                                    let is_selected = state.history_selected_day == Some(day.date);
                                    if is_selected {
                                        ui.painter().rect_stroke(
                                            cell_rect,
                                            CornerRadius::same(2),
                                            Stroke::new(1.5, cf_text_primary),
                                            StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_stroke(
                                            cell_rect,
                                            CornerRadius::same(2),
                                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(240, 246, 252, 180)),
                                            StrokeKind::Inside,
                                        );
                                    }

                                    if resp.clicked() {
                                        if is_selected {
                                            state.history_selected_day = None;
                                        } else {
                                            state.history_selected_day = Some(day.date);
                                        }
                                    }

                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        let day_num = chrono::Datelike::day(&day.date);
                                        let suffix = match day_num {
                                            1 | 21 | 31 => "st",
                                            2 | 22 => "nd",
                                            3 | 23 => "rd",
                                            _ => "th",
                                        };
                                        let month_name = day.date.format("%B");
                                        let date_str = format!("{month_name} {day_num}{suffix}");
                                        let hover_text = if day.session_count == 0 {
                                            format!("No sessions on {date_str}.")
                                        } else if day.session_count == 1 {
                                            format!("1 session on {date_str} ({}).", crate::view_models::format_duration_compact(day.total_duration_secs))
                                        } else {
                                            format!("{} sessions on {date_str} ({}).", day.session_count, crate::view_models::format_duration_compact(day.total_duration_secs))
                                        };
                                        hovered_cell = Some((cell_rect, hover_text));
                                    }
                                } else {
                                    ui.allocate_exact_size(Vec2::splat(sq_size), egui::Sense::hover());
                                }
                            }
                        });
                        ui.add_space(3.0);
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(label_w);
                        ui.label(
                            RichText::new("Each square is a day. Click one to filter what you watched.")
                                .size(11.5)
                                .color(gh_text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            ui.label(RichText::new("More").size(11.5).color(gh_text_muted));
                            for (idx, color) in [gh_level_4, gh_level_3, gh_level_2, gh_level_1, gh_level_0].into_iter().enumerate() {
                                let (rect, _) = ui.allocate_exact_size(Vec2::splat(11.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, CornerRadius::same(2), color);
                                if idx == 4 {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(2),
                                        Stroke::new(1.0, gh_level_0_border),
                                        StrokeKind::Inside,
                                    );
                                }
                            }
                            ui.label(RichText::new("Less").size(11.5).color(gh_text_muted));
                        });
                    });
                });

            if let Some((cell_rect, tip_text)) = hovered_cell {
                let tip_font = FontId::proportional(12.0);
                let tip_galley = ui.painter().layout_no_wrap(
                    tip_text,
                    tip_font,
                    Color32::from_rgb(240, 246, 252),
                );
                let pad_x = 10.0;
                let pad_y = 6.0;
                let tip_w = tip_galley.size().x + pad_x * 2.0;
                let tip_h = tip_galley.size().y + pad_y * 2.0;
                let tip_pos = Pos2::new(
                    (cell_rect.center().x - tip_w * 0.5).max(page_rect.left() + 4.0),
                    cell_rect.top() - tip_h - 6.0,
                );
                egui::Area::new(ui.scope_id().with("gh_heatmap_tooltip"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(tip_pos)
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        let (tip_rect, _) = ui.allocate_exact_size(Vec2::new(tip_w, tip_h), Sense::hover());
                        ui.painter().rect(
                            tip_rect,
                            CornerRadius::same(6),
                            Color32::from_rgb(45, 51, 59),
                            Stroke::new(1.0, Color32::from_rgb(68, 76, 86)),
                            StrokeKind::Inside,
                        );
                        ui.painter().galley(
                            Pos2::new(tip_rect.left() + pad_x, tip_rect.top() + pad_y),
                            tip_galley,
                            Color32::from_rgb(240, 246, 252),
                        );
                    });
            }

            let filtered_sessions: Vec<_> = display_sessions
                .iter()
                .filter(|s| {
                    let s_low = s.item_title.to_lowercase();
                    !s_low.contains("$recycle.bin") && !s_low.starts_with("$r")
                })
                .filter(|s| {
                    state.history_search.trim().is_empty()
                        || s.item_title.to_lowercase().contains(&state.history_search.to_lowercase())
                })
                .filter(|s| {
                    if let Some(target_day) = state.history_selected_day {
                        let local_day = s.start_time.with_timezone(&chrono::Local).date_naive();
                        local_day == target_day
                    } else {
                        true
                    }
                })
                .filter(|s| {
                    match state.history_filter {
                        crate::view_models::HistoryFilterPill::All => true,
                        crate::view_models::HistoryFilterPill::Local => true,
                        crate::view_models::HistoryFilterPill::Remote => false,
                        crate::view_models::HistoryFilterPill::Online => false,
                        crate::view_models::HistoryFilterPill::StoppedEarly => s.stopped_early,
                        crate::view_models::HistoryFilterPill::Finished => s.completed,
                        crate::view_models::HistoryFilterPill::NeedsTraktSync => false,
                    }
                })
                .cloned()
                .collect();

            ui.add_space(spacing::PAD_16);

            let year_filtered_sessions: Vec<_> = filtered_sessions
                .iter()
                .filter(|s| {
                    if state.history_selected_day.is_some() {
                        true
                    } else if let Some(yr) = selected_year {
                        chrono::Datelike::year(&s.start_time.with_timezone(&chrono::Local).date_naive()) == yr
                    } else {
                        true
                    }
                })
                .cloned()
                .collect();

            let gh_blue = cf_orange;
            let gh_link = cf_orange_soft;
            let gh_green_bar = cf_green;
            let gh_track = cf_surface_alt;
            let gh_node_bg = cf_surface_alt;

            let left_col_w = ui.available_width().max(320.0);

            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(left_col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_col_w);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        ui.label(
                            RichText::new("Watch activity")
                                .size(15.0)
                                .strong()
                                .color(cf_text_primary),
                        );
                        if let Some(selected_day) = state.history_selected_day {
                            let pill_text = format!("Day: {} ✕", selected_day.format("%d %b %Y"));
                            let pill_btn = egui::Button::new(
                                RichText::new(pill_text).size(11.5).color(gh_link),
                            )
                            .fill(gh_track)
                            .stroke(Stroke::new(1.0, gh_card_border))
                            .corner_radius(CornerRadius::same(12));
                            if ui.add(pill_btn).clicked() {
                                state.history_selected_day = None;
                            }
                        }

                        let date_label = if let Some(d) = state.history_selected_day {
                            format!("{} ✕", d.format("%d %b %Y"))
                        } else {
                            "Pick date".to_string()
                        };
                        let date_btn = egui::Button::new(
                            RichText::new(date_label)
                                .size(11.5)
                                .strong()
                                .color(Color32::from_rgb(18, 18, 20)),
                        )
                        .fill(cf_orange)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(82.0, 26.0));
                        let date_resp = ui.add(date_btn);
                        date_btn_rect = date_resp.rect;
                        ui.data_mut(|d| d.insert_temp(date_btn_rect_id, date_btn_rect));
                        if date_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if date_resp.clicked() {
                            if state.history_selected_day.is_some() && !picker_open {
                                state.history_selected_day = None;
                            } else {
                                picker_open = !picker_open;
                                ui.data_mut(|d| d.insert_temp(picker_open_id, picker_open));
                            }
                        }

                        let clear_btn = egui::Button::new(
                            RichText::new("Clear history")
                                .size(11.5)
                                .color(cf_text_primary),
                        )
                        .fill(cf_surface_alt)
                        .stroke(Stroke::new(1.0, cf_border))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(88.0, 26.0));
                        if ui.add(clear_btn).clicked() {
                            state.confirm_clear_history = true;
                        }

                        ui.add_sized(
                            [160.0, 26.0],
                            egui::TextEdit::singleline(&mut state.history_search).hint_text("Search title..."),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            for (filter, label) in [
                                (crate::view_models::HistoryFilterPill::Finished, "Finished"),
                                (crate::view_models::HistoryFilterPill::StoppedEarly, "Stopped early"),
                                (crate::view_models::HistoryFilterPill::All, "All"),
                            ] {
                                let is_active = state.history_filter == filter;
                                let btn = egui::Button::new(
                                    RichText::new(label)
                                        .size(12.0)
                                        .color(if is_active { cf_text_primary } else { gh_text_muted }),
                                )
                                .fill(if is_active { cf_surface_alt } else { Color32::TRANSPARENT })
                                .stroke(Stroke::new(1.0, if is_active { cf_border } else { Color32::TRANSPARENT }))
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(52.0, 26.0));
                                let resp = ui.add(btn);
                                if is_active {
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(resp.rect.left() + 4.0, resp.rect.bottom() - 1.0),
                                            Pos2::new(resp.rect.right() - 4.0, resp.rect.bottom() - 1.0),
                                        ],
                                        Stroke::new(2.0, cf_orange),
                                    );
                                }
                                if resp.clicked() {
                                    state.history_filter = filter;
                                }
                            }
                        });
                    });

                    ui.add_space(14.0);

                    let date_groups = crate::view_models::group_watch_sessions(&year_filtered_sessions);
                    if date_groups.is_empty() {
                        Frame::new()
                            .fill(gh_card_bg)
                            .stroke(Stroke::new(1.0, gh_card_border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(20, 24))
                            .show(ui, |ui| {
                                ui.set_width(left_col_w - 40.0);
                                ui.label(
                                    RichText::new("No watch activity recorded for this selection.")
                                        .size(13.0)
                                        .color(gh_text_muted),
                                );
                            });
                    } else {
                        for group in date_groups.into_iter() {
                            let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(left_col_w, 22.0), Sense::hover());
                            let date_galley = ui.painter().layout_no_wrap(
                                group.date_label.clone(),
                                FontId::proportional(12.5),
                                Color32::from_rgb(240, 246, 252),
                            );
                            let date_w = date_galley.size().x;
                            ui.painter().galley(
                                Pos2::new(hdr_rect.left(), hdr_rect.center().y - date_galley.size().y * 0.5),
                                date_galley,
                                Color32::from_rgb(240, 246, 252),
                            );

                            let agg_galley = ui.painter().layout_no_wrap(
                                group.aggregate_label.clone(),
                                FontId::proportional(11.5),
                                gh_text_muted,
                            );
                            let agg_w = agg_galley.size().x;
                            ui.painter().galley(
                                Pos2::new(hdr_rect.right() - agg_w, hdr_rect.center().y - agg_galley.size().y * 0.5),
                                agg_galley,
                                gh_text_muted,
                            );

                            let line_start_x = hdr_rect.left() + date_w + 12.0;
                            let line_end_x = hdr_rect.right() - agg_w - 12.0;
                            if line_end_x > line_start_x {
                                ui.painter().line_segment(
                                    [Pos2::new(line_start_x, hdr_rect.center().y), Pos2::new(line_end_x, hdr_rect.center().y)],
                                    Stroke::new(1.0, gh_card_border),
                                );
                            }

                            let mut merged_sessions: Vec<(valor_core::models::WatchSession, usize, f64)> = Vec::new();
                            for s in &group.sessions {
                                let s_dur = (s.end_pos_secs - s.start_pos_secs).abs().max(1.0);
                                if let Some(existing) = merged_sessions.iter_mut().find(|(es, _, _)| es.fingerprint == s.fingerprint) {
                                    existing.1 += 1;
                                    existing.2 += s_dur;
                                } else {
                                    merged_sessions.push((s.clone(), 1, s_dur));
                                }
                            }

                            let item_count = merged_sessions.len();
                            let row_h = 42.0;
                            let summary_h = 30.0;
                            let body_h = summary_h + item_count as f32 * row_h + 12.0;
                            let (body_rect, _) = ui.allocate_exact_size(Vec2::new(left_col_w, body_h), Sense::hover());

                            let timeline_x = body_rect.left() + 16.0;
                            ui.painter().line_segment(
                                [Pos2::new(timeline_x, body_rect.top()), Pos2::new(timeline_x, body_rect.bottom())],
                                Stroke::new(2.0, gh_card_border),
                            );

                            let node_center = Pos2::new(timeline_x, body_rect.top() + 16.0);
                            ui.painter().circle_filled(node_center, 14.0, gh_node_bg);
                            ui.painter().circle_stroke(node_center, 14.0, Stroke::new(1.0, gh_card_border));
                            ui.painter().text(
                                Pos2::new(node_center.x + 1.0, node_center.y),
                                Align2::CENTER_CENTER,
                                "▶",
                                FontId::proportional(10.0),
                                gh_text_muted,
                            );

                            let content_left = body_rect.left() + 42.0;
                            let summary_text = if item_count == 1 {
                                "Watched 1 video".to_string()
                            } else {
                                format!("Watched {} videos", item_count)
                            };
                            ui.painter().text(
                                Pos2::new(content_left, node_center.y),
                                Align2::LEFT_CENTER,
                                summary_text,
                                FontId::proportional(14.0),
                                Color32::from_rgb(240, 246, 252),
                            );

                            let mut max_dur = 1.0_f64;
                            for (_, _, d) in &merged_sessions {
                                if *d > max_dur {
                                    max_dur = *d;
                                }
                            }

                            for (idx, (session, access_count, total_session_dur)) in merged_sessions.iter().enumerate() {
                                let row_y = body_rect.top() + summary_h + idx as f32 * row_h;
                                let row_rect = Rect::from_min_size(
                                    Pos2::new(content_left, row_y),
                                    Vec2::new((body_rect.right() - content_left).max(120.0), row_h),
                                );
                                let top_center_y = row_rect.top() + 12.0;

                                let del_rect = Rect::from_center_size(
                                    Pos2::new(row_rect.right() - 12.0, top_center_y),
                                    Vec2::splat(20.0),
                                );
                                let del_resp = ui.interact(del_rect, ui.scope_id().with(("gh_del", session.id.as_str())), Sense::click());
                                if del_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(del_rect, CornerRadius::same(4), Color32::from_rgba_unmultiplied(239, 68, 68, 40));
                                }
                                {
                                    let x_col = if del_resp.hovered() { Color32::from_rgb(248, 113, 113) } else { Color32::from_rgb(239, 68, 68) };
                                    let xc = del_rect.center();
                                    let xr = 4.0;
                                    ui.painter().line_segment([Pos2::new(xc.x - xr, xc.y - xr), Pos2::new(xc.x + xr, xc.y + xr)], Stroke::new(1.6, x_col));
                                    ui.painter().line_segment([Pos2::new(xc.x - xr, xc.y + xr), Pos2::new(xc.x + xr, xc.y - xr)], Stroke::new(1.6, x_col));
                                }
                                if del_resp.clicked() {
                                    action = ShellAction::DeleteHistorySession(session.id.clone());
                                }

                                let play_rect = Rect::from_center_size(
                                    Pos2::new(del_rect.left() - 34.0, top_center_y),
                                    Vec2::new(56.0, 20.0),
                                );
                                let play_resp = ui.interact(play_rect, ui.scope_id().with(("gh_play", session.id.as_str())), Sense::click());
                                if play_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let is_resume = !session.completed;
                                ui.painter().rect(
                                    play_rect,
                                    CornerRadius::same(4),
                                    if play_resp.hovered() {
                                        if is_resume { gh_blue } else { Color32::from_rgb(48, 54, 61) }
                                    } else {
                                        gh_track
                                    },
                                    Stroke::new(1.0, gh_card_border),
                                    StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    play_rect.center(),
                                    Align2::CENTER_CENTER,
                                    if is_resume { "Resume" } else { "Replay" },
                                    FontId::proportional(10.5),
                                    Color32::from_rgb(240, 246, 252),
                                );

                                let bar_w = (row_rect.width() * 0.22).clamp(60.0, 140.0);
                                let bar_right = play_rect.left() - 14.0;
                                let bar_left = bar_right - bar_w;
                                let session_dur = *total_session_dur;
                                let media_item = items.iter().find(|i| i.fingerprint == session.fingerprint);
                                let fill_frac = if session.completed {
                                    1.0
                                } else if let Some(mi) = media_item {
                                    if mi.duration > 0.0 { (session.end_pos_secs / mi.duration).clamp(0.15, 0.95) as f32 } else { (session_dur / max_dur).clamp(0.15, 0.95) as f32 }
                                } else {
                                    (session_dur / max_dur).clamp(0.15, 0.95) as f32
                                };

                                let track_rect = Rect::from_min_size(
                                    Pos2::new(bar_left, top_center_y - 4.0),
                                    Vec2::new(bar_w, 8.0),
                                );
                                ui.painter().rect_filled(track_rect, CornerRadius::same(4), gh_track);
                                let fill_rect = Rect::from_min_size(
                                    track_rect.min,
                                    Vec2::new(bar_w * fill_frac, 8.0),
                                );
                                ui.painter().rect_filled(
                                    fill_rect,
                                    CornerRadius::same(4),
                                    if session.completed { gh_green_bar } else { gh_blue },
                                );

                                let title_area_max_w = (bar_left - row_rect.left() - 14.0).max(60.0);
                                let dur_str = format_time(session_dur).unwrap_or_else(|| "1s".into());
                                let total_media_secs = media_item.map(|m| m.duration).filter(|&d| d > 0.0).unwrap_or(session.end_pos_secs.max(session_dur));
                                let total_str = format_time(total_media_secs).unwrap_or_else(|| "1s".into());
                                let count_prefix = if *access_count > 1 {
                                    format!("×{access_count} · ")
                                } else {
                                    String::new()
                                };
                                let ep_prefix = if let Some(mi) = media_item {
                                    match (mi.season_number, mi.episode_number) {
                                        (Some(s), Some(e)) => format!("S{s:02}E{e:02} · "),
                                        _ => String::new(),
                                    }
                                } else {
                                    String::new()
                                };
                                let status_suffix = if session.completed {
                                    format!("{ep_prefix}{count_prefix}Watched {dur_str} of {total_str} · ★ Rated")
                                } else {
                                    let paused_at = format_time(session.end_pos_secs).unwrap_or_else(|| "0:00".into());
                                    format!("{ep_prefix}{count_prefix}Watched {dur_str} of {total_str} · paused at {paused_at}")
                                };
                                let suffix_galley = ui.painter().layout_no_wrap(
                                    status_suffix,
                                    FontId::proportional(11.5),
                                    gh_text_muted,
                                );
                                let suffix_w = suffix_galley.size().x;
                                let title_max_w = (title_area_max_w - suffix_w - 10.0).max(40.0);
                                let disp_title = truncate_text(ui, &session.item_title, FontId::proportional(13.0), title_max_w);
                                let title_galley = ui.painter().layout_no_wrap(
                                    disp_title,
                                    FontId::proportional(13.0),
                                    gh_link,
                                );
                                let title_w = title_galley.size().x;
                                let link_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.left(), top_center_y - 9.0),
                                    Vec2::new(title_w, 18.0),
                                );
                                let parent_loc = media_item
                                    .and_then(|m| std::path::Path::new(&m.file_path).parent())
                                    .or_else(|| {
                                        session
                                            .fingerprint
                                            .strip_prefix("file:")
                                            .and_then(|p| std::path::Path::new(p).parent())
                                    })
                                    .map(|p| {
                                        let s = p.to_string_lossy();
                                        s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
                                    })
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| "Local library".to_string());
                                let link_resp = ui
                                    .interact(link_rect, ui.scope_id().with(("gh_link", session.id.as_str())), Sense::click())
                                    .on_hover_text(&parent_loc);
                                if link_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    ui.painter().line_segment(
                                        [Pos2::new(link_rect.left(), link_rect.bottom() - 1.0), Pos2::new(link_rect.right(), link_rect.bottom() - 1.0)],
                                        Stroke::new(1.0, gh_link),
                                    );
                                }
                                ui.painter().galley(link_rect.min, title_galley, gh_link);
                                ui.painter().galley(
                                    Pos2::new(link_rect.right() + 8.0, top_center_y - suffix_galley.size().y * 0.5),
                                    suffix_galley,
                                    gh_text_muted,
                                );

                                let disp_file = truncate_text(
                                    ui,
                                    &parent_loc,
                                    FontId::proportional(10.5),
                                    (row_rect.width() - 36.0).max(120.0),
                                );
                                ui.painter().text(
                                    Pos2::new(row_rect.left() + 24.0, row_rect.top() + 28.0),
                                    Align2::LEFT_CENTER,
                                    disp_file,
                                    FontId::proportional(10.5),
                                    cf_text_dim,
                                );

                                if link_resp.clicked() || play_resp.clicked() {
                                    if let Some(item) = items.iter().find(|item| item.fingerprint == session.fingerprint) {
                                        action = ShellAction::PlayMedia(std::path::PathBuf::from(&item.file_path));
                                    } else if let Some(first_item) = items.first() {
                                        action = ShellAction::PlayMedia(std::path::PathBuf::from(&first_item.file_path));
                                    }
                                }
                            }

                            ui.add_space(12.0);
                        }
                    }
                });

            });

            ui.data_mut(|d| {
                d.insert_temp(year_state_id, selected_year);
            });
            ui.add_space(spacing::PAD_16);
                });
            });
        });

    action
}

fn parse_sxxexx_from_filename(file_path: &str) -> Option<(u32, u32)> {
    let stem = std::path::Path::new(file_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_path);
    let bytes = stem.as_bytes();
    let len = bytes.len();
    for i in 0..len {
        if (bytes[i] == b's' || bytes[i] == b'S') && i + 3 < len && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            while j < len && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j < len && (bytes[j] == b'e' || bytes[j] == b'E') && j + 1 < len && bytes[j + 1].is_ascii_digit() {
                let mut k = j + 1;
                while k < len && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if let (Ok(s), Ok(e)) = (
                    stem[i + 1..j].parse::<u32>(),
                    stem[j + 1..k].parse::<u32>(),
                ) {
                    return Some((s, e));
                }
            }
        }
    }
    None
}

fn is_air_date_future(air_date: &str) -> bool {
    let trimmed = air_date.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Ok(parsed) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let today = chrono::Local::now().date_naive();
        return parsed > today;
    }
    false
}

fn render_two_line_synopsis(ui: &mut Ui, text: &str) {
    use crate::design_tokens::colors;
    let max_w = 520.0_f32.min(ui.available_width().max(220.0));
    let font = FontId::proportional(14.0);
    let make_job = |s: &str| {
        let mut job = egui::text::LayoutJob::simple(s.to_string(), font.clone(), colors::MUTED, max_w);
        job.wrap.max_rows = 2;
        job
    };
    let mut display = text.trim().to_string();
    let mut galley = ui.painter().layout_job(make_job(&display));
    if galley.rows.len() > 2 || galley.rows.last().is_some_and(|r| r.ends_with_newline) {
        let mut chars: Vec<char> = display.chars().collect();
        while chars.len() > 10 {
            chars.pop();
            let candidate: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            let g = ui.painter().layout_job(make_job(&candidate));
            if g.rows.len() <= 2 {
                display = candidate;
                galley = g;
                break;
            }
        }
    }
    let _ = &display;
    let size = galley.size();
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().galley(rect.min, galley, colors::MUTED);
}

#[allow(clippy::too_many_arguments)]
fn detail_back(ui: &mut Ui, text: &str) -> bool {
    use crate::design_tokens::{colors, paint_focus_ring, radii};
    let font = FontId::proportional(13.5);
    let label = ui.painter().layout_no_wrap(text.into(), font.clone(), colors::MUTED);
    let (r, response) = ui.allocate_exact_size(Vec2::new(label.size().x + 12., 28.), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() { paint_focus_ring(ui.painter(), r, radii::BTN); }
    let color = if response.hovered() || response.has_focus() { colors::ACCENT } else { colors::MUTED };
    ui.painter().text(r.left_center() + Vec2::new(2.,0.), Align2::LEFT_CENTER, text, font, color);
    response.clicked() || (response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
}

fn detail_menu(ui: &mut Ui, fp: &str, action: &mut ShellAction) {
    egui::containers::menu::MenuButton::from_button(egui::Button::new(RichText::new("•••").size(18.).color(ui.visuals().text_color())).frame(false).min_size(Vec2::splat(38.)))
        .config(egui::containers::menu::MenuConfig::default())
        .ui(ui, |ui| {
            ui.set_min_width(190.);
            ui.spacing_mut().button_padding = Vec2::new(12., 9.);
            if ui.add_sized([190., 40.], egui::Button::new("Change TMDB ID").frame(false)).clicked() {
                *action = ShellAction::ChangeTmdb(fp.to_owned());
                ui.close();
            }
        }).0.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("More options");
}

fn cast_strip(ui: &mut Ui, textures: &mut LruTextureCache, info: &crate::shell_state::TmdbSeriesInfo) {
    if info.cast.is_empty() { return; }
    ui.add_space(24.);
    ui.heading("Cast");
    ui.add_space(12.);
    egui::ScrollArea::horizontal().id_salt(("cast",info.tmdb_id)).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.;
            for person in &info.cast {
                ui.vertical(|ui| {
                    ui.set_width(112.);
                    let (r,_) = ui.allocate_exact_size(Vec2::new(112.,150.),Sense::hover());
                    if ui.is_rect_visible(r) {
                        let path = person.photo_path.clone().filter(|p|p.is_file()).or_else(||still(ui,person.profile_url.as_deref()));
                        if let Some(tex) = path.as_ref().and_then(|p| textures.get_or_request(ui.ctx(), &p.to_string_lossy(),Some(p))) {
                            crate::design_tokens::paint_cover_image(ui,tex,r,CornerRadius::same(12));
                        } else {
                            ui.painter().rect_filled(r,12,Color32::from_rgb(44,39,54));
                            let initials: String = person.name.split_whitespace().filter_map(|n|n.chars().next()).take(2).collect();
                            ui.painter().text(r.center(),Align2::CENTER_CENTER,initials,FontId::proportional(24.),Color32::WHITE);
                        }
                    }
                    ui.add_space(5.);
                    ui.label(RichText::new(&person.name).strong());
                    ui.weak(&person.role);
                });
            }
        });
    });
}

fn render_series_detail_page(
    ui: &mut Ui,
    item: &SeriesCardViewModel,
    state: &mut ShellState,
    positions: &HashMap<String, PlaybackPosition>,
    textures: &mut LruTextureCache,
) -> ShellAction {
    use crate::components::{
        ActionButton, ButtonIcon, Chip, EpisodeRow, EpisodeRowData, EpisodeRowOutcome, IMDbBadge,
        Poster,
    };
    use crate::design_tokens::{
        clean_episode_title_fallback, colors, format_air_countdown, metrics, paint_cover_image,
        paint_focus_ring, radii, section_label,
    };

    let mut action = ShellAction::None;
    let play_target = crate::view_models::series_play_target(&item.episodes, positions);
    let tmdb_info = state.tmdb_info_for(&item.series_key).or_else(|| state.tmdb_library_details.get(&item.primary_fingerprint)).cloned();

    let full_rect = ui.max_rect();
    if !state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        ui.painter().rect_filled(full_rect, CornerRadius::ZERO, colors::BG);
    }

    crate::ui_helpers::slim_vscroll(
        ui,
        ("series_hero_detail_scroll", &item.series_key),
        |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    right: 24,
                    bottom: 16,
                    ..Default::default()
                })
                .show(ui, |ui| {
                    ui.add_space(6.0);
            let avail_w = ui.available_width().max(340.0);
            let next_ep_air = tmdb_info.as_ref().and_then(|info| {
                let ended = info.status.eq_ignore_ascii_case("ended")
                    || info.status.eq_ignore_ascii_case("canceled")
                    || info.status.eq_ignore_ascii_case("cancelled");
                if ended {
                    return None;
                }
                info.next_episode_to_air
                    .as_ref()
                    .filter(|n| !n.air_date.trim().is_empty())
                    .cloned()
            });

            let stack_hero = avail_w < 660.;
            let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
            let key = egui::Id::unique(("episode_layout", netflix));
            let mut tiles = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(netflix);
            ui.horizontal_wrapped(|ui| {
                if detail_back(ui, "← All series") {
                    state.selected_series = None;
                    state.selected_series_season = None;
                }
                ui.add_space(8.);
                ui.spacing_mut().item_spacing.x = 2.;
                for (mode, label) in [(false,"List"), (true,"Tiles")] {
                    let selected = tiles == mode;
                    let button = egui::Button::new(RichText::new(label).size(13.)
                        .color(if selected {colors::ACCENT_TEXT} else {colors::TEXT}))
                        .fill(if selected {colors::ACCENT} else {colors::BTN})
                        .corner_radius(8).min_size(Vec2::new(62.,30.));
                    if ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        tiles = mode;
                    }
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(key, tiles));
            ui.add_space(12.);
            let wide = next_ep_air.is_some() && avail_w >= 970.;
            let next_width = if wide {
                (avail_w * 0.22).clamp(200., metrics::NEXT_EP_CARD_WIDTH)
            } else { metrics::NEXT_EP_CARD_WIDTH.min(avail_w) };
            let poster_limit = if wide { avail_w - 48. - next_width - 540. } else { avail_w * 0.3 };
            let poster_w = if netflix { (avail_w * 0.265).clamp(140.,400.) } else { metrics::HERO_POSTER_WIDTH };
            let poster_w = poster_w.min(poster_limit);
            let poster_h = poster_w * 1.5;
            // Only stack on narrow screens or when the upcoming episode needs its own row.
            let layout = if stack_hero {
                Layout::top_down(Align::Min)
            } else {
                Layout::left_to_right(Align::Min).with_main_wrap(next_ep_air.is_some() && !wide)
            };
            ui.allocate_ui_with_layout(Vec2::new(avail_w, 0.), layout, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(24.0, 16.0);

                let poster_path = tmdb_info
                    .as_ref()
                    .and_then(|i| i.poster_path.as_ref())
                    .filter(|p| p.is_file())
                    .cloned()
                    .or_else(|| thumbnail_path(&item.primary_fingerprint));
                let poster_cache_key = poster_path.as_ref()
                    .map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                if netflix {
                    let poster = poster_path.as_ref().and_then(|path|
                        textures.get_or_request(ui.ctx(), &poster_cache_key, Some(path)));
                    crate::showcase::ambient(ui, poster, false);
                }
                Poster::show(
                    ui,
                    &item.title,
                    &poster_cache_key,
                    poster_path.as_ref(),
                    Vec2::new(poster_w, poster_h),
                    radii::THUMB_LG,
                    textures,
                );

                let next_col_w = if wide {
                    next_width + 24.0
                } else {
                    0.0
                };
                // The poster can snap to a fractional pixel. Use the actual remaining
                // row width so rounding cannot push the whole description below it.
                let middle_w = if stack_hero {
                    avail_w
                } else {
                    (ui.available_size_before_wrap().x - next_col_w).floor()
                };

                ui.allocate_ui_with_layout(
                    Vec2::new(middle_w, poster_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(middle_w);
                        let title = tmdb_info.as_ref().map(|i| i.name.as_str())
                            .filter(|name| !name.is_empty()).unwrap_or(&item.title);
                        if let Some(logo) = tmdb_info.as_ref().and_then(|i| i.logo_path.as_ref())
                            .and_then(|path| textures.get_or_request(ui.ctx(), &path.to_string_lossy(), Some(path))) {
                            ui.add(egui::Image::new(egui::load::SizedTexture::from_handle(logo))
                                .max_size(Vec2::new(middle_w.min(320.0), 80.0))).on_hover_text(title);
                        } else {
                            ui.label(RichText::new(title).size(40.0).strong().color(colors::TEXT));
                        }
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            // TMDB's own vote is the primary rating; IMDb is
                            // only shown when TMDB has none, Trakt last.
                            let rating = tmdb_info
                                .as_ref()
                                .and_then(|i| {
                                    (i.vote_average > 0.0)
                                        .then_some(i.vote_average)
                                        .or_else(|| i.imdb_rating.filter(|r| *r > 0.0))
                                        .or_else(|| state.display_rating(i))
                                });
                            if let Some(r) = rating.filter(|&v| v > 0.0) {
                                IMDbBadge::show(ui, r);
                            }
                            if let Some(yr) = tmdb_info
                                .as_ref()
                                .map(|i| i.release_year.clone())
                                .filter(|s| !s.is_empty())
                                .or_else(|| item.year.map(|y| y.to_string()))
                            {
                                Chip::show(ui, &yr);
                            }
                            let n_seasons = tmdb_info
                                .as_ref()
                                .map(|i| i.total_seasons.max(item.season_count as u32))
                                .unwrap_or(item.season_count as u32);
                            Chip::show(
                                ui,
                                &format!(
                                    "{n_seasons} {}",
                                    if n_seasons == 1 { "season" } else { "seasons" }
                                ),
                            );
                            let total_known = tmdb_info
                                .as_ref()
                                .map(|i| (i.total_episodes as usize).max(item.episode_count))
                                .unwrap_or(item.episode_count);
                            Chip::show_colored(
                                ui,
                                &format!("{} of {} local", item.episode_count, total_known),
                                colors::BTN,
                                if item.episode_count >= total_known && total_known > 0 {
                                    colors::SUCCESS
                                } else {
                                    colors::TEXT
                                },
                                colors::BORDER,
                            );
                            Chip::show_muted(ui, &format!("{} watched", item.watched_count));
                        });

                        ui.add_space(12.0);
                        let has_tmdb_key = !state.settings.tmdb_api_key.trim().is_empty();
                        let is_syncing = state.tmdb_pending.contains(&item.series_key);
                        let synopsis = tmdb_info
                            .as_ref()
                            .map(|i| i.overview.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| {
                                if tmdb_info.is_some() {
                                    "TMDB has no synopsis for this series.".to_string()
                                } else if is_syncing {
                                    "Syncing series details from TMDB...".to_string()
                                } else if !has_tmdb_key {
                                    "Add a TMDB key in Settings to see series and episode details.".to_string()
                                } else {
                                    use crate::shell::ApiConnectionStatus;
                                    match state.api_connection_status.get("tmdb") {
                                        Some(ApiConnectionStatus::Invalid(_)) => "TMDB rejected the key. Check Settings > Integrations.",
                                        Some(ApiConnectionStatus::Unreachable(_)) => "Could not reach TMDB. Check your connection and retry.",
                                        _ => "Series details unavailable. Check the title and TMDB connection, then retry.",
                                    }.to_string()
                                }
                            });
                        render_two_line_synopsis(ui, &synopsis);
                        if let Some(info) = &tmdb_info {
                            if !info.directors.is_empty() { ui.label(format!("Director: {}", info.directors.iter().take(4).cloned().collect::<Vec<_>>().join(", "))); }
                        }

                        ui.add_space(18.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.set_max_width(middle_w);
                            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                            if let Some(ep) = play_target {
                                let ep_num = ep
                                    .episode_number
                                    .or_else(|| parse_sxxexx_from_filename(&ep.file_path).map(|(_, e)| e))
                                    .unwrap_or(1);
                                let season = ep.season_number.unwrap_or(1);
                                let start = positions.get(&ep.fingerprint).filter(|p|!p.completed).map_or(0.,|p|p.position_secs.max(0.));
                                let play_lbl = if start > 0. {
                                    format!("Resume S{season} E{ep_num}")
                                } else { format!("Play S{season} E{ep_num}") };
                                if ActionButton::primary(
                                    ui.scope_id().with("series_hero_play"),
                                    Some(ButtonIcon::Play),
                                    &play_lbl,
                                )
                                .show(ui)
                                .clicked()
                                {
                                    action = ShellAction::PlayMediaFromMiniBar { path:ep.file_path.clone().into(), start_secs:start, audio_only:false };
                                }
                            }
                            if !item.episodes.is_empty()
                                && ActionButton::secondary(
                                    ui.scope_id().with("series_hero_queue_all"),
                                    Some(ButtonIcon::Plus),
                                    "Queue all",
                                )
                                .show(ui)
                                .clicked()
                            {
                                let mut eps = item.episodes.clone();
                                eps.sort_by_key(|e| (e.season_number.unwrap_or(0), e.episode_number.unwrap_or(0)));
                                action = ShellAction::EnqueueMedia(
                                    eps.into_iter()
                                        .map(|e| std::path::PathBuf::from(e.file_path))
                                        .collect(),
                                );
                            }
                            if !item.episodes.is_empty() {
                                let mark_lbl = if item.is_completed {
                                    "Watched"
                                } else {
                                    "Mark watched"
                                };
                                if ActionButton::secondary(
                                    ui.scope_id().with("series_hero_mark_watched"),
                                    Some(ButtonIcon::Check),
                                    mark_lbl,
                                )
                                .show(ui)
                                .clicked()
                                {
                                    action = ShellAction::MarkSeriesWatched {
                                        series_key: item.series_key.clone(),
                                        mark_watched: !item.is_completed,
                                    };
                                }
                            }
                            if has_tmdb_key && tmdb_info.is_none() {
                                let sync_lbl = if is_syncing {
                                    "Syncing TMDB…"
                                } else {
                                    "Sync TMDB"
                                };
                                if ActionButton::secondary(
                                    ui.scope_id().with("series_hero_sync_tmdb"),
                                    None,
                                    sync_lbl,
                                )
                                .show(ui)
                                .clicked()
                                {
                                    action = ShellAction::RefreshSeriesTmdb(item.series_key.clone());
                                }
                            }
                            if let Some(fav_fp) = state
                                .favourites
                                .contains(&item.primary_fingerprint)
                                .then_some(item.primary_fingerprint.as_str())
                                .or_else(|| {
                                    item.episodes
                                        .iter()
                                        .find(|e| state.favourites.contains(&e.fingerprint))
                                        .map(|e| e.fingerprint.as_str())
                                })
                                .or_else(|| {
                                    (!item.primary_fingerprint.is_empty())
                                        .then_some(item.primary_fingerprint.as_str())
                                })
                            {
                                let is_fav = state.favourites.contains(fav_fp);
                                if crate::icons::love_button(ui, is_fav, colors::TEXT).clicked() {
                                    action = ShellAction::ToggleFavourite(fav_fp.to_string());
                                }
                            }
                            detail_menu(ui,&item.primary_fingerprint,&mut action);
                        });
                    },
                );

                if let Some(ref next_ep) = next_ep_air {
                    {
                        let reminded = state.series_reminders.contains(&item.series_key);
                        ui.allocate_ui_with_layout(
                            Vec2::new(next_width, 180.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                Frame::new()
                                    .fill(colors::ACCENT_TINT_BG)
                                    .stroke(Stroke::new(1.0, colors::ACCENT_TINT_BORDER))
                                    .corner_radius(radii::CARD)
                                    .inner_margin(16.0)
                                    .show(ui, |ui| {
                                        ui.set_width(next_width - 34.0);
                                        section_label(ui, "Next episode");
                                        ui.add_space(6.0);
                                        let next_title = if next_ep.title.trim().is_empty() {
                                            format!("S{:02}E{:02}", next_ep.season, next_ep.episode)
                                        } else {
                                            format!(
                                                "S{:02}E{:02} · {}",
                                                next_ep.season, next_ep.episode, next_ep.title
                                            )
                                        };
                                        ui.label(
                                            RichText::new(next_title)
                                                .size(15.5)
                                                .strong()
                                                .color(colors::TEXT),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format_air_countdown(&next_ep.air_date))
                                                .size(13.0)
                                                .color(colors::MUTED),
                                        );
                                        ui.add_space(14.0);
                                        let rem_lbl = if reminded { "Reminded" } else { "Remind me" };
                                        let rem_ico = if reminded {
                                            ButtonIcon::Check
                                        } else {
                                            ButtonIcon::Bell
                                        };
                                        if ActionButton::secondary(
                                            ui.scope_id().with("series_remind_btn"),
                                            Some(rem_ico),
                                            rem_lbl,
                                        )
                                        .show(ui)
                                        .clicked()
                                        {
                                            action = ShellAction::ToggleSeriesReminder(
                                                item.series_key.clone(),
                                            );
                                        }
                                    });
                            },
                        );
                    }
                }
            });

            let cast = |ui: &mut Ui, textures: &mut LruTextureCache| {
                if let Some(info) = &tmdb_info { cast_strip(ui,textures,info); }
            };
            if !netflix { cast(ui,textures); }

            ui.add_space(24.0);

            let mut local_by_se: HashMap<(u32, u32), MediaItem> = HashMap::new();
            let mut seasons_present: Vec<u32> = Vec::new();
            for ep in &item.episodes {
                let parsed = parse_sxxexx_from_filename(&ep.file_path);
                let s_num = ep
                    .season_number
                    .or_else(|| parsed.map(|(s, _)| s))
                    .unwrap_or(1);
                let e_num = ep
                    .episode_number
                    .or_else(|| parsed.map(|(_, e)| e))
                    .unwrap_or(1);
                if !seasons_present.contains(&s_num) {
                    seasons_present.push(s_num);
                }
                local_by_se.entry((s_num, e_num)).or_insert_with(|| ep.clone());
            }
            if let Some(ref info) = tmdb_info {
                for &s_num in info.season_episode_counts.keys() {
                    if s_num > 0 && !seasons_present.contains(&s_num) {
                        seasons_present.push(s_num);
                    }
                }
            }
            seasons_present.sort_unstable();
            seasons_present.dedup();
            if seasons_present.is_empty() {
                seasons_present.push(1);
            }

            let default_season = play_target
                .and_then(|e| {
                    e.season_number
                        .or_else(|| parse_sxxexx_from_filename(&e.file_path).map(|(s, _)| s))
                })
                .filter(|s| seasons_present.contains(s))
                .unwrap_or(seasons_present[0]);

            let active_season = state
                .selected_series_season
                .filter(|s| seasons_present.contains(s))
                .unwrap_or(default_season);

            if seasons_present.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    for &s_num in &seasons_present {
                        let is_active = s_num == active_season;
                        let lbl = if s_num == 0 {
                            "Specials".to_string()
                        } else {
                            format!("Season {s_num}")
                        };
                        let font = FontId::proportional(13.5);
                        let col = if is_active { colors::ACCENT_TEXT } else { colors::TEXT };
                        let g = ui.painter().layout_no_wrap(lbl, font, col);
                        let size = Vec2::new((g.size().x + 28.0).max(88.0), metrics::MIN_BUTTON_HEIGHT);
                        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.painter().rect(
                            r,
                            radii::BTN,
                            if is_active {
                                colors::ACCENT
                            } else if resp.hovered() {
                                colors::BTN_HOVER
                            } else {
                                colors::BTN
                            },
                            if is_active {
                                Stroke::NONE
                            } else {
                                Stroke::new(1.0, colors::BORDER)
                            },
                            StrokeKind::Inside,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(ui.painter(), r, radii::BTN);
                        }
                        ui.painter().galley(
                            Pos2::new(r.center().x - g.size().x * 0.5, r.center().y - g.size().y * 0.5),
                            g,
                            col,
                        );
                        if resp.clicked()
                            || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            state.selected_series_season = Some(s_num);
                            state.tmdb_attempted_at.remove(&item.series_key);
                        }
                    }
                });
                ui.add_space(16.0);
            }

            let tmdb_season_cnt = tmdb_info
                .as_ref()
                .and_then(|i| i.season_episode_counts.get(&active_season).copied())
                .unwrap_or(0);
            let local_max_ep = local_by_se
                .keys()
                .filter(|&&(s, _)| s == active_season)
                .map(|&(_, e)| e)
                .max()
                .unwrap_or(0);
            let max_ep = tmdb_season_cnt.max(local_max_ep).max(1);
            if tiles && seasons_present.len() == 1 {
                ui.strong(format!("Season {active_season}"));
                ui.add_space(12.);
            }
            if tiles {
                let cols = (((ui.available_width()+14.)/234.).floor() as usize).max(1);
                let width = ((ui.available_width()+14.)/cols as f32-14.).min(380.);
                let range = if netflix {
                    crate::showcase::lane_range(ui,ui.id().with(("episodes",&item.series_key,active_season)),max_ep as usize,cols,width*0.5625)
                } else { 0..max_ep as usize };
                for start in (range.start..range.end).step_by(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x=14.;
                    for idx in start..range.end.min(start+cols) {
                        let n=idx as u32+1;
                            let ep=local_by_se.get(&(active_season,n)).filter(|e| !e.is_missing);
                            let detail=tmdb_info.as_ref().and_then(|i|i.episode_details.get(&(active_season,n)));
                        let future = ep.is_none() && detail.is_some_and(|d| is_air_date_future(&d.air_date));
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            let sense = if future { Sense::hover() } else { Sense::click() };
                            let (surface,resp) = ui.allocate_exact_size(Vec2::new(width,width*0.5625+58.),sense);
                            let r = Rect::from_min_size(surface.min, Vec2::new(width,width*0.5625));
                            if !future && resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                            ui.painter().rect_filled(surface,12,ui.visuals().faint_bg_color);
                            ui.painter().rect_filled(r,12,colors::BTN);
                                if ui.is_rect_visible(r) {
                                    let path=still(ui,detail.and_then(|d|d.still_path.as_deref()))
                                        .or_else(||ep.and_then(|e|thumbnail_path(&e.fingerprint)));
                                    if let Some(t)=path.as_ref().and_then(|p|textures.get_or_request(ui.ctx(),&p.to_string_lossy(),Some(p))) {
                                        paint_cover_image(ui,t,r,CornerRadius::same(12));
                                    } else {
                                        ui.painter().text(r.center(),Align2::CENTER_CENTER,format!("Episode {n}"),FontId::proportional(16.),colors::TEXT);
                                    }
                                }
                                let progress=ep.and_then(|e|positions.get(&e.fingerprint));
                                let minutes=detail.and_then(|d|d.runtime_mins).unwrap_or_else(||ep.map_or(0,|e|(e.duration/60.).round() as u32));
                            if let Some(e)=ep.filter(|_|netflix) {
                                    crate::showcase::tile(ui,state,e,Some(&item.series_key),&item.title,r,&resp,progress.filter(|p|!p.completed).map_or(0.,|p|p.position_secs));
                                }
                            if !future && resp.hovered() {ui.painter().rect_stroke(surface,12,Stroke::new(1.,ui.visuals().selection.bg_fill),StrokeKind::Inside);}
                                if resp.clicked() {
                                    if let Some(e)=ep {action=ShellAction::PlayMedia(e.file_path.clone().into());}
                                    else {action=ShellAction::LocateEpisodeFile{series_key:item.series_key.clone(),season:active_season,episode:n};}
                                }
                                if let Some(e)=ep {attach_media_context_menu(&resp,&e.file_path,&e.fingerprint,&mut state.selected_media_info,&mut action);}
                            let name=detail.map(|d|d.title.clone()).filter(|t|!t.is_empty()).unwrap_or_else(||format!("Episode {n}"));
                            let runtime=if minutes>0 {format!(" · {minutes}m")}else{String::new()};
                            let status=if future {"Unaired"} else if ep.is_none() {"Locate file"} else if progress.is_some_and(|p|p.completed) {"Watched"}else{"Play"};
                            let origin = r.left_bottom()+Vec2::new(10.,17.);
                            for (offset,text,size,color) in [
                                (0.,name,14.,ui.visuals().strong_text_color()),
                                (22.,format!("S{active_season:02}E{n:02}{runtime} · {status}"),12.,ui.visuals().text_color())
                            ] {
                                let font = FontId::proportional(size);
                                let label = truncate_text(ui,&text,font.clone(),width-20.);
                                ui.painter().text(origin+Vec2::new(0.,offset),Align2::LEFT_CENTER,label,font,color);
                            }
                            });
                        }
                    });
                ui.add_space(12.);
                }
                if netflix { cast(ui,textures); }
                return;
            }

            let mut available_cnt = 0usize;
            let mut missing_cnt = 0usize;
            for ep_num in 1..=max_ep {
                let local = local_by_se.get(&(active_season, ep_num));
                let has_file = local.is_some_and(|m| !m.is_missing);
                let air_date = tmdb_info
                    .as_ref()
                    .and_then(|i| i.episode_details.get(&(active_season, ep_num)))
                    .map(|d| d.air_date.as_str())
                    .unwrap_or("");
                if has_file {
                    available_cnt += 1;
                } else if !is_air_date_future(air_date) {
                    missing_cnt += 1;
                }
            }

            section_label(
                ui,
                &format!(
                    "{} · {available_cnt} AVAILABLE · {missing_cnt} MISSING",
                    if active_season == 0 {
                        "SPECIALS".to_string()
                    } else {
                        format!("SEASON {active_season}")
                    }
                ),
            );
            ui.add_space(10.0);

            for ep_num in 1..=max_ep {
                let local = local_by_se.get(&(active_season, ep_num));
                let ep_detail = tmdb_info
                    .as_ref()
                    .and_then(|i| i.episode_details.get(&(active_season, ep_num)));
                let air_date_str = ep_detail
                    .map(|d| d.air_date.as_str())
                    .filter(|s| !s.trim().is_empty());
                let is_unaired = local.is_none() && air_date_str.is_some_and(is_air_date_future);

                let ep_title = ep_detail
                    .map(|d| d.title.trim())
                    .filter(|t| !t.is_empty())
                    .map(String::from)
                    .or_else(|| {
                        tmdb_info
                            .as_ref()
                            .and_then(|i| i.episode_titles.get(&(active_season, ep_num)))
                            .filter(|t| !t.trim().is_empty())
                            .cloned()
                    })
                    .or_else(|| local.map(|m| clean_episode_title_fallback(&m.file_path, ep_num)))
                    .unwrap_or_else(|| format!("Episode {ep_num}"));

                let runtime_mins = ep_detail
                    .and_then(|d| d.runtime_mins)
                    .or_else(|| {
                        local
                            .filter(|m| m.duration > 0.0)
                            .map(|m| (m.duration / 60.0).round() as u32)
                    });

                // TMDB episode vote_average is primary; Trakt fallback in display_rating path.
                let ep_rating = state.episode_display_rating(tmdb_info.as_ref(), active_season, ep_num);

                let progress_ratio = local.and_then(|m| {
                    positions.get(&m.fingerprint).and_then(|p| {
                        let d = m.duration.max(p.duration_secs).max(1.0);
                        (!p.completed && p.position_secs > 5.0).then_some((p.position_secs / d) as f32)
                    })
                });

                let row_data = EpisodeRowData {
                    season: active_season,
                    description: ep_detail.filter(|_| netflix).map(|d| d.overview.trim()).filter(|d| !d.is_empty()),
                    episode: ep_num,
                    title: &ep_title,
                    air_date: air_date_str,
                    runtime_mins,
                    imdb_rating: ep_rating,
                    local_file_path: local.map(|m| m.file_path.as_str()),
                    local_fingerprint: local.map(|m| m.fingerprint.as_str()),
                    local_size_bytes: local.map(|m| m.size_bytes).unwrap_or(0),
                    is_missing_file: local.is_some_and(|m| m.is_missing),
                    is_unaired,
                    progress_ratio,
                };

                match EpisodeRow::show(
                    ui,
                    &item.series_key,
                    &row_data,
                    &mut state.selected_media_info,
                    &mut action,
                ) {
                    EpisodeRowOutcome::None => {}
                    EpisodeRowOutcome::Play(path) => {
                        action = ShellAction::PlayMedia(path);
                    }
                    EpisodeRowOutcome::Locate { season, episode } => {
                        action = ShellAction::LocateEpisodeFile {
                            series_key: item.series_key.clone(),
                            season,
                            episode,
                        };
                    }
                }
                ui.add_space(8.0);
            }
            if netflix { cast(ui,textures); }
                });
        });

    action
}

#[cfg(test)]
mod series_detail_tests {
    use super::{is_air_date_future, parse_sxxexx_from_filename};

    #[test]
    fn parses_sxxexx_from_release_filename() {
        assert_eq!(
            parse_sxxexx_from_filename(
                "F:\\Shows\\Trinity.S01E01.The.Boat.Comes.First.2160p.WEB-DL.x265-4kHdHub.Com.mkv"
            ),
            Some((1, 1))
        );
        assert_eq!(
            parse_sxxexx_from_filename("Show.s2e14.1080p.mkv"),
            Some((2, 14))
        );
    }

    #[test]
    fn detects_future_vs_past_air_dates() {
        assert!(is_air_date_future("2099-01-15"));
        assert!(!is_air_date_future("2010-05-01"));
        assert!(!is_air_date_future(""));
    }

    #[test]
    fn series_actions_and_badges_fit_the_viewport() {
        let now = chrono::Utc::now();
        let items = vec![valor_core::models::MediaItem {
            peer_metadata: None,
            id: "m1".into(),
            file_path: "F:/TV/Test.S01E07.mkv".into(),
            title: "Test S01E07".into(),
            size_bytes: 4_900_000_000,
            duration: 6120.0,
            width: Some(1920),
            height: Some(1080),
            video_codec: None,
            audio_codec: None,
            is_hdr: false,
            fingerprint: "fp_m1".into(),
            series_id: None,
            season_number: Some(1),
            episode_number: Some(7),
            is_missing: false,
            created_at: now,
            updated_at: now,
        }];

        let positions = std::collections::HashMap::from([("fp_m1".into(), valor_core::models::PlaybackPosition {
            fingerprint: "fp_m1".into(), position_secs: 931., duration_secs: 6120.,
            completed: false, updated_at: now,
        })]);
        let cards = crate::view_models::build_series_card_view_models(&items, &positions, &Default::default());
        let mut state = crate::shell_state::ShellState::new();
        state.settings.skin_id = "netflix".into();
        let mut textures = crate::texture_cache::LruTextureCache::new();
        for (title, status, scale) in [
            ("The Perfect Lie", "Ended", 1.25),
            ("Made in Korea", "Returning Series", 1.5),
            ("The Husband", "Ended", 1.0),
        ] {
        state.tmdb_library_details.insert("fp_m1".into(), crate::shell_state::TmdbSeriesInfo {
            name: title.into(), status: status.into(), total_episodes: 12,
            total_seasons: 1, release_year: "2026".into(), imdb_rating: Some(7.8),
            ..Default::default()
        });
        for width in [420., 720., 1000., 1195., 1196., 1197., 1460.] {
            let ctx = egui::Context::default();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1100.))),
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
            let mut out = ctx.run_ui(input, |ui| {
                super::render_series_detail_page(ui, &cards[0], &mut state, &positions, &mut textures);
            });
            out.textures_delta.clear();
            let mut actions = Vec::new();
            let mut back = None;
            let mut view_modes = Vec::new();
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    match t.galley.text() {
                        "← All series" => back = Some(t.pos),
                        "List" | "Tiles" => view_modes.push(t.pos),
                        "Resume S1 E7" | "Queue all" | "Mark watched" => {
                            assert!(t.pos.x + t.galley.size().x <= width, "{title} {width} {:?} {}", t.pos, t.galley.text());
                            actions.push(t.pos.y);
                        }
                        "0 watched" => assert_eq!(t.galley.rows.len(), 1),
                        _ => {}
                    }
                }
            }
            let back = back.expect("missing series navigation");
            assert!(back.x < 100. && back.y < 80., "{title} {width}: {back:?}");
            assert_eq!(view_modes.len(), 2);
            assert!(view_modes.iter().all(|p| p.x > back.x && p.x < width && (p.y-back.y).abs() < 8.),
                "{title} {width}: {back:?} {view_modes:?}");
            assert_eq!(actions.len(), 3, "width {width}");
            if width >= 1000. { assert!((actions[0] - actions[2]).abs() < 2.); }
        }
        }
    }

    #[test]
    fn headless_library_grid_renders_with_and_without_years() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = crate::shell_state::ShellState::new();
        state.library_tab = crate::view_models::LibraryTab::Movies;
        let tokens = crate::shell_tokens::ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let positions = std::collections::HashMap::new();
        let now = chrono::Utc::now();

        let items = vec![valor_core::models::MediaItem {
            peer_metadata: None,
            id: "m1".into(),
            file_path: "F:/Movies/RiseOfAnEmpire.mkv".into(),
            title: "300: Rise of An Empire".into(),
            size_bytes: 4_900_000_000,
            duration: 6120.0,
            width: Some(1920),
            height: Some(1080),
            video_codec: None,
            audio_codec: None,
            is_hdr: false,
            fingerprint: "fp_m1".into(),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }];

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show_inside(ui, |ui| {
                super::render_library(ui, &mut state, &items, &positions, &tokens, &mut textures);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn headless_favourites_search_dropdown_opens_and_closes_on_escape() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = crate::shell_state::ShellState::new();
        state.selected_nav = crate::shell_state::NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Favourites;
        state.favourites_search = "Rise".into();
        state.favourites_dropdown_open = true;

        let tokens = crate::shell_tokens::ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let positions = std::collections::HashMap::new();
        let now = chrono::Utc::now();

        let items = vec![valor_core::models::MediaItem {
            peer_metadata: None,
            id: "m1".into(),
            file_path: "F:/Movies/RiseOfAnEmpire.mkv".into(),
            title: "300: Rise of An Empire".into(),
            size_bytes: 4_900_000_000,
            duration: 6120.0,
            width: Some(1920),
            height: Some(1080),
            video_codec: None,
            audio_codec: None,
            is_hdr: false,
            fingerprint: "fp_m1".into(),
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }];

        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show_inside(ui, |ui| {
                super::render_library(ui, &mut state, &items, &positions, &tokens, &mut textures);
            });
        });
        assert!(state.favourites_dropdown_open);
        out1.textures_delta.clear();

        let esc_input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut out2 = ctx.run_ui(esc_input, |ui| {
            egui::CentralPanel::default().show_inside(ui, |ui| {
                super::render_library(ui, &mut state, &items, &positions, &tokens, &mut textures);
            });
        });
        assert!(!state.favourites_dropdown_open);
        out2.textures_delta.clear();
    }
}

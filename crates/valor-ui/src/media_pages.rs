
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
use valor_core::models::{MediaItem, PlaybackPosition, WatchSession};

use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::shell_tokens::{spacing, ShellTokens};
use crate::texture_cache::LruTextureCache;
use crate::view_models::{
    FilterPill, LibraryTab, MovieCardViewModel, SeriesCardViewModel,
};

pub static STILL_FETCH: OnceLock<std::sync::mpsc::SyncSender<String>> = OnceLock::new();

pub fn still_path_for(image: &str) -> Option<PathBuf> {
    let name = image.strip_prefix('/')?;
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) { return None; }
    Some(cached_thumbnail_dir()?.join("tmdb").join(format!("episode-0-original-{name}")))
}

pub(crate) fn still(ui: &Ui, image: Option<&str>) -> Option<PathBuf> {
    let image = image?;
    let path = still_path_for(image)?;
    if path.is_file() { return Some(path); }
    request_still_fetch(ui, image);
    let legacy = path.with_file_name(format!("episode-0-w500-{}", image.strip_prefix('/')?));
    legacy.is_file().then_some(legacy)
}

pub fn request_still_fetch(ui: &Ui, image: &str) {
    let Some(path) = still_path_for(image) else { return };
    if path.is_file() { return; }
    let id = egui::Id::unique(("still_fetch_req", image));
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
    jobs: HashMap<String, usize>,
    during_scan: HashSet<String>,
    initialized: bool,
    last_refresh: Instant,
}

static THUMB_INDEX: LazyLock<RwLock<ThumbDirIndex>> = LazyLock::new(|| {
    RwLock::new(ThumbDirIndex {
        valid_stems: HashSet::new(),
        jobs: HashMap::new(),
        during_scan: HashSet::new(),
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
    stems.extend(guard.during_scan.drain());
    guard.valid_stems = stems;
    guard.initialized = true;
    guard.last_refresh = Instant::now();
    THUMB_SCAN_RUNNING.store(false, Ordering::Release);
}

pub fn register_thumbnail_ready(fingerprint: &str) {
    if fingerprint.is_empty() {
        return;
    }
    let mut index = THUMB_INDEX.write();
    if THUMB_SCAN_RUNNING.load(Ordering::Acquire) {
        index.during_scan.insert(fingerprint.to_owned());
    }
    index.valid_stems.insert(fingerprint.to_owned());
}

pub struct ThumbnailJob(String);

impl ThumbnailJob {
    pub fn new(fp: &str) -> Self {
        *THUMB_INDEX.write().jobs.entry(fp.to_owned()).or_default() += 1;
        Self(fp.to_owned())
    }
}

impl Drop for ThumbnailJob {
    fn drop(&mut self) {
        let mut index = THUMB_INDEX.write();
        if let Some(count) = index.jobs.get_mut(&self.0) {
            *count -= 1;
            if *count == 0 {
                index.jobs.remove(&self.0);
            }
        }
    }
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
        if std::thread::Builder::new()
            .name("valor-thumb-index".into())
            .spawn(move || scan_thumbnail_dir_into_index(&dir_clone)).is_err() {
            THUMB_SCAN_RUNNING.store(false, Ordering::Release);
        }
    }
    None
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

pub(crate) fn truncate_text(ui: &Ui, text: &str, font: FontId, max_width: f32) -> String {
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

fn library_facets_match(state: &ShellState, fp: &str, path: &str, duration: f64) -> bool {
    let f = &state.filter_choice.facets;
    if f == &Default::default() { return true; }
    let info = state.tmdb_library_details.get(fp);
    let length = if duration < 3600. { "Under 1 hour" } else if duration < 7200. { "1-2 hours" } else { "2+ hours" };
    let listed = || state.playlists.iter().any(|p| p.name.eq_ignore_ascii_case("Watchlist")
        && p.item_ids.iter().any(|id| id == fp || id == path));
    (f.genre.is_empty() || info.is_some_and(|i| i.genres.contains(&f.genre)))
        && (f.runtime.is_empty() || (duration > 0. && f.runtime == length))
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
        crate::view_models::ResolutionFilter::Res1080p => (1000..2100).contains(&h),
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
                (1000..2100).contains(&h)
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

pub fn paint_tile_media_icons(
    painter: &egui::Painter,
    top_right: Pos2,
    is_4k: bool,
    is_hdr: bool,
    is_remote: bool,
) -> f32 {
    let mut x = top_right.x;
    let cy = top_right.y + 7.0;
    let shadow = Color32::from_black_alpha(190);

    let layers = [(Vec2::new(0., 1.), shadow), (Vec2::ZERO, Color32::WHITE)];
    if is_remote {
        for (offset, color) in layers {
            let r = Rect::from_center_size(egui::pos2(x - 8., cy) + offset, Vec2::splat(17.));
            crate::icons::paint_asset(painter, r, "remote-wifi", color);
        }
        x -= 22.;
    }
    if is_hdr {
        for (offset, color) in layers {
            let c = egui::pos2(x - 6., cy) + offset;
            for (center, size) in [(c, 6.), (c - Vec2::new(5., 4.), 2.5)] {
                for dx in [-1., 1.] {
                    for dy in [-1., 1.] {
                        painter.add(egui::Shape::convex_polygon(
                            vec![center, center + Vec2::new(dx * size, 0.),
                                 center + Vec2::new(dx, dy) * size * 0.28,
                                 center + Vec2::new(0., dy * size)],
                            color, Stroke::NONE,
                        ));
                    }
                }
            }
        }
        x -= 20.;
    }
    if is_4k {
        for (offset, color) in layers {
            let r = Rect::from_center_size(egui::pos2(x - 12., cy) + offset, Vec2::new(24., 16.));
            crate::icons::paint_asset(painter, r, "4k", color);
        }
        x -= 28.;
    }
    top_right.x - x
}

pub const NETFLIX_RED: Color32 = Color32::from_rgb(229, 9, 20);

pub fn tile_art<'a>(
    ui: &Ui,
    textures: &mut LruTextureCache,
    artwork: Option<&PathBuf>,
    fingerprints: impl IntoIterator<Item = &'a str>,
) -> (Option<egui::TextureHandle>, bool) {
    let mut pending = false;
    if let Some(path) = artwork {
        let key = path.to_string_lossy();
        if let Some(tex) = textures.get_or_request(ui.ctx(), &key, Some(path)) {
            return (Some(tex.clone()), false);
        }
        pending = textures.pending_for(&key);
        if pending {
            return (None, true);
        }
    }
    for fp in fingerprints {
        if fp.is_empty() { continue; }
        if let Some(path) = thumbnail_path(fp) {
            if let Some(tex) = textures.get_or_request(ui.ctx(), fp, Some(&path)) {
                return (Some(tex.clone()), false);
            }
            if textures.pending_for(fp) {
                return (None, true);
            }
        } else {
            let index = THUMB_INDEX.read();
            pending |= index.jobs.contains_key(fp) || index.valid_stems.contains(fp)
                || (!index.initialized && THUMB_SCAN_RUNNING.load(Ordering::Acquire));
        }
    }
    if pending {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    (None, pending)
}

pub(crate) fn tile_placeholder(ui: &Ui, rect: Rect, pending: bool, reduced: bool) {
    if pending {
        crate::motion::skeleton(ui, rect, reduced || crate::motion::reduced(ui.ctx()));
    } else {
        ui.painter().rect_filled(rect, 4, Color32::from_gray(24));
        paint_play_triangle(ui.painter(), rect.center(), 9., Color32::from_white_alpha(80));
    }
}

pub const TRASH_LABEL: &str = if cfg!(windows) {
    "Move to Recycle Bin"
} else {
    "Move to Trash"
};

pub(crate) fn attach_media_context_menu(
    resp: &egui::Response,
    file_path: &str,
    fingerprint: &str,
    selected_media_info: &mut Option<String>,
    action: &mut ShellAction,
) {
    attach_file_menu(
        resp,
        file_path,
        fingerprint,
        selected_media_info,
        action,
        false,
    );
}

pub(crate) fn attach_file_menu(
    resp: &egui::Response,
    file_path: &str,
    fingerprint: &str,
    selected_media_info: &mut Option<String>,
    action: &mut ShellAction,
    this_pc: bool,
) {
    media_menu(
        resp,
        file_path,
        fingerprint,
        selected_media_info,
        action,
        this_pc,
        None,
    );
}

struct CardHeading<'a> {
    ui: &'a Ui,
    title: &'a str,
    metadata: &'a str,
    favourite: bool,
}

fn media_menu(
    resp: &egui::Response,
    file_path: &str,
    fingerprint: &str,
    selected_media_info: &mut Option<String>,
    action: &mut ShellAction,
    this_pc: bool,
    heading: Option<CardHeading<'_>>,
) {
    let palette = crate::ui_kit::palette(&resp.ctx);
    let frame = crate::more::menu_frame(&resp.ctx);
    let popup = if heading.is_some() {
        egui::Popup::menu(resp)
            .align(egui::RectAlign::BOTTOM_END)
            .gap(5.)
    } else {
        egui::Popup::context_menu(resp)
    };
    let attached = heading.as_ref().map(|h| h.ui).filter(|ui| crate::more::netflix(ui.ctx()));
    let content = |ui: &mut Ui| {
        if attached.is_none() { crate::more::begin(ui,220.,510.); }
        ui.spacing_mut().item_spacing.y = 2.;
        let local = !card_is_remote(file_path);
        let manage = local && this_pc && std::path::Path::new(file_path).is_absolute();
        let fav_label = match &heading {
            Some(h) if h.favourite => "Remove from Favourites",
            Some(_) => "Add to Favourites",
            None => "Toggle Favourite",
        };
        let separator = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(220., 9.), Sense::hover());
            ui.painter().hline(
                r.x_range().shrink(7.),
                r.center().y,
                Stroke::new(1., palette.line),
            );
        };
        let max_height = (ui.ctx().content_rect().height() - 40.).max(120.);
        let rows = |ui: &mut Ui| {
            if let Some(h) = heading {
                Frame::new()
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(200.);
                        ui.add(
                            egui::Label::new(
                                RichText::new(h.title)
                                    .strong()
                                    .size(14.)
                                    .color(palette.text),
                            )
                            .truncate(),
                        );
                        if !h.metadata.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(h.metadata).size(11.5).color(palette.text_2),
                                )
                                .truncate(),
                            );
                        }
                    });
                separator(ui);
            }
            let entry = |ui: &mut Ui, icon, label: &str| {
                crate::more::row(ui, icon, label)
            };
            let mut selected = None;
            if entry(ui, "play", "Play in Valor") {
                selected = Some(ShellAction::PlayMedia(file_path.into()));
            }
            if entry(ui, "queue", "Add to Queue") {
                selected = Some(ShellAction::EnqueueMedia(vec![file_path.into()]));
            }
            if entry(ui, "screencast", "Cast to device…") {
                selected = Some(ShellAction::CastMedia(file_path.into()));
            }
            if entry(ui, "squares-four", "Open with…") {
                selected = Some(ShellAction::OpenWithApp(file_path.into()));
            }
            separator(ui);
            if !fingerprint.is_empty() && entry(ui, "heart", fav_label) {
                selected = Some(ShellAction::ToggleFavourite(fingerprint.into()));
            }
            if entry(ui, "plus", "Add to Playlist…") {
                selected = Some(ShellAction::OpenAddToPlaylistModal(file_path.into()));
            }
            if local
                && entry(ui, "cloud", "Share to Network…")
            {
                selected = Some(ShellAction::QuickSharePath {
                    scope_kind: "item".into(),
                    target_path: file_path.into(),
                });
            }
            if !fingerprint.is_empty() && entry(ui, "fix-match", "Change TMDB…") {
                selected = Some(ShellAction::ChangeTmdb(fingerprint.into()));
            }
            separator(ui);
            if entry(ui, "info", "File information") {
                *selected_media_info = Some(fingerprint.into());
                ui.close();
            }
            let reveal = if cfg!(target_os = "macos") {
                "Show in Finder"
            } else if cfg!(windows) {
                "Show in Explorer"
            } else {
                "Show in folder"
            };
            if local && entry(ui, "folder-open", reveal) {
                selected = Some(ShellAction::OpenInExplorer(file_path.into()));
            }
            if manage {
                separator(ui);
                let danger = Color32::from_rgb(255, 112, 116);
                if crate::ui_kit::menu_action(
                    ui,
                    "trash",
                    TRASH_LABEL,
                    danger,
                    danger.gamma_multiply(0.14),
                    None,
                ) {
                    selected = Some(ShellAction::DeleteFile(file_path.into()));
                }
            }
            if let Some(op) = selected {
                *action = op;
                ui.close();
            }
        };
        if attached.is_none() && max_height < 530. {
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .show(ui, rows);
        } else {
            rows(ui);
        }
    };
    if let Some(ui) = attached {
        crate::more::actions(ui, resp, 220., 510., content);
    } else {
        popup.width(220.).frame(frame).show(content);
    }
}

#[test]
fn dots_menu_fits_and_requests_trash_confirmation() {
    use egui::{pos2, vec2, Event, PointerButton, RawInput};
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(960., 600.));
    let path = std::env::temp_dir().join("Example.mp4");
    let frame = |click: Option<(Pos2, bool)>| {
        let mut action = ShellAction::None;
        let events = click
            .map(|(pos, pressed)| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ]
            })
            .unwrap_or_default();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                let dots = ui.interact(
                    Rect::from_center_size(pos2(930., 565.), vec2(26., 20.)),
                    egui::Id::unique("test_more"),
                    Sense::click(),
                );
                media_menu(
                    &dots,
                    &path.to_string_lossy(),
                    "fp",
                    &mut None,
                    &mut action,
                    true,
                    Some(CardHeading { ui,
                        title: "Example",
                        metadata: "MP4",
                        favourite: false,
                    }),
                );
            },
        );
        out.textures_delta.clear();
        let labels = out
            .shapes
            .into_iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = shape.shape {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.))
                } else {
                    None
                }
            })
            .collect::<HashMap<_, _>>();
        (action, labels)
    };
    frame(None);
    frame(Some((pos2(930., 565.), true)));
    frame(Some((pos2(930., 565.), false)));
    for _ in 0..15 { frame(None); }
    let (_, labels) = frame(None);
    let trash = labels[TRASH_LABEL];
    assert!(
        screen.contains(trash) && screen.contains(labels["Example"]),
        "{labels:?}"
    );
    assert!(labels["Play in Valor"].y < trash.y);
    frame(Some((trash, true)));
    assert!(matches!(frame(Some((trash, false))).0, ShellAction::DeleteFile(p) if p == path));
}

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
    pub is_4k: bool,
    pub is_hdr: bool,
    pub episode_tag: Option<String>,
    pub progress: Option<f32>,
    pub resume_pos_secs: Option<f64>,
    pub is_watched: bool,
    pub tooltip: Option<String>,
    pub is_remote: bool,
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
        if scope_salt == "this_pc" { Sense::click_and_drag() } else { Sense::click() },
    );
    let netflix=state.settings.skin_id.eq_ignore_ascii_case("netflix");
    if netflix && scope_salt=="lib_movie" && !state.select_mode {
        if let Some(m) = state.library_cache.path_index.get(card.file_path).and_then(|&idx| state.library_cache.active_items.get(idx)) {
            attach_media_context_menu(&response,card.file_path,card.fingerprint,&mut state.selected_media_info,action);
            if crate::showcase::resume(
                ui,
                state,
                textures,
                crate::showcase::Entry(
                    m,
                    m.series_id.as_deref(),
                    card.title,
                    card.resume_pos_secs.unwrap_or_default(),
                    card.duration_secs,
                ),
                thumb_rect,
                &response,
                action,
            ){
                if state.library_tab == LibraryTab::Movies {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("library_movie"), m.fingerprint.clone()));
                } else { *action=ShellAction::PlayMedia(m.file_path.clone().into()); }
            }
            return;
        }
    }
    if netflix && scope_salt == "videos" && !state.select_mode {
        if let Some(m) = state.library_cache.path_index.get(card.file_path).and_then(|&idx| state.library_cache.active_items.get(idx)) {
            if ui.is_enabled() && !m.is_missing && crate::showcase::candidate(ui, &response) {
                let mut preview_item = m.clone();
                preview_item.duration = card.duration_secs;
                crate::showcase::tile(
                    ui,
                    state,
                    crate::showcase::Entry::new(
                        &preview_item,
                        None,
                        card.title,
                        card.resume_pos_secs.unwrap_or(0.0),
                    ),
                    thumb_rect,
                    &response,
                );
            }
        }
    }
    let thumb_rect = crate::motion::reveal(ui, thumb_rect);
    let gallery = matches!(scope_salt, "this_pc" | "videos" | "river");
    if let Some(tip)=card.tooltip.as_ref().filter(|_|gallery || !netflix){
        response = response.on_hover_text(tip);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let explorer = scope_salt == "this_pc";
    let style = crate::skin_layout::for_skin(&state.settings.skin_id);
    let tile_radius = CornerRadius::same(style.tile_radius);
    let title_font = FontId::proportional(if explorer { 14. } else { style.title_size });
    let focus = style.focus_color.unwrap_or(tokens.accent);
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
    let (texture, loading) = tile_art(ui, textures, artwork.as_ref(), [card.fingerprint]);
    let texture = texture.as_ref();
    if response.clicked() && !state.select_mode {
        crate::motion::origin(ui.ctx(), thumb_rect, texture);
    }
    let missing = texture.is_none();
    if let Some(tex) = texture {
        let surface = if explorer {
            tokens.card_fill.lerp_to_gamma(title_color(card.title, tokens), 0.13)
        } else { tokens.content_surface };
        ui.painter().rect_filled(thumb_rect, tile_radius, surface);
        let turn = if gallery {
            state.video_metadata.read().get(card.file_path).map_or(0, |m| m.rotate)
        } else { 0 };
        if gallery {
            crate::video_grid::paint_thumbnail(ui, tex, thumb_rect, turn);
        } else {
            crate::design_tokens::paint_cover_image(ui, tex, thumb_rect, tile_radius);
        }
        if netflix && details.is_some() {
            let background = tex.clone();
            let info = crate::title_art::info(state, card.fingerprint, None);
            let logo = crate::title_art::logo(ui.ctx(), state, textures, info);
            crate::title_art::paint(ui.painter(), thumb_rect, Some(&background), logo.as_ref(), "", 12.);
        }
    }
    if missing {
        tile_placeholder(ui, thumb_rect, loading, state.settings_reduce_motion);
    }
    if !loading {
        if let Some(p) = card.progress {
            if p > 0.0 {
                crate::ui_kit::tile_progress(ui.painter(), thumb_rect, style.tile_radius, p, if netflix { NETFLIX_RED } else { tokens.accent });
            }
        }
        crate::ui_kit::tile_stroke(
            ui.painter(),
            thumb_rect,
            style.tile_radius,
            style.border_width,
            if response.hovered() || response.has_focus() { focus } else { tokens.divider },
            StrokeKind::Inside,
        );
        if response.hovered() {
            ui.painter().circle_filled(thumb_rect.center(), 22., tokens.accent);
            paint_play_triangle(ui.painter(), thumb_rect.center(), 7.5, crate::ui_kit::contrast_on_accent(tokens.accent));
        }
    }

    let ep_offset = if let Some(ep) = &card.episode_tag {
        let ep_w = (ep.len() as f32 * 7.2 + 12.0).max(46.0);
        let badge = Rect::from_min_size(
            egui::pos2(thumb_rect.max.x - ep_w - 8.0, thumb_rect.min.y + 8.0),
            Vec2::new(ep_w, 18.0),
        );
        ui.painter().rect_filled(badge, CornerRadius::same(3), Color32::from_rgba_unmultiplied(16, 18, 26, 215));
        ui.painter().text(
            badge.center(),
            Align2::CENTER_CENTER,
            ep,
            FontId::proportional(10.5),
            Color32::from_rgb(205, 222, 255),
        );
        ep_w + 8.0
    } else {
        0.0
    };

    paint_tile_media_icons(
        ui.painter(),
        egui::pos2(thumb_rect.max.x - 8.0 - ep_offset, thumb_rect.min.y + 8.0),
        card.is_4k,
        card.is_hdr,
        card.is_remote,
    );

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

    attach_file_menu(
        &response,
        card.file_path,
        card.fingerprint,
        &mut state.selected_media_info,
        action,
        scope_salt == "this_pc",
    );

    let handled = scope_salt == "this_pc" && crate::pc_selection::interact(
        ui, &response, state, card.id, card.file_path, tokens.accent,
    );
    if response.clicked() && !handled {
        if state.select_mode {
            if selected {
                state.selected_media.remove(card.id);
            } else {
                state.selected_media.insert(card.id.to_string());
            }
        } else if scope_salt == "lib_movie" && state.library_tab == LibraryTab::Movies {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("library_movie"),card.fingerprint.to_owned()));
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
        );
    crate::more::action_help(&d_resp, "More options");
    d_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More options"));
    let active = d_resp.hovered() || d_resp.has_focus() || egui::Popup::menu(&d_resp).is_open();
    if active {
        ui.painter().rect_filled(dots_rect, 8, tokens.hover_fill);
    }
    if d_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !crate::more::netflix(ui.ctx()) {
        crate::icons::paint_asset(ui.painter(), Rect::from_center_size(dots_rect.center(), Vec2::splat(18.)),
            "more-horizontal", if active { tokens.text_primary } else { tokens.text_secondary });
    }

    let title_max_w = (card_rect.width() - if compact { 28. } else { 56. }).max(1.);
    let disp_title = crate::ui_helpers::truncate_text_exact(
        ui.painter(),
        card.title,
        title_font.clone(),
        title_max_w,
    );
    ui.painter().text(
        egui::pos2(card_rect.min.x, title_y + 9.0),
        Align2::LEFT_CENTER,
        disp_title,
        title_font,
        if response.hovered() { focus } else { style.title_color.unwrap_or(tokens.text_primary) },
    );

    media_menu(&d_resp, card.file_path, card.fingerprint, &mut state.selected_media_info,
        action, scope_salt == "this_pc", Some(CardHeading { ui,
            title: card.title, metadata: &metadata, favourite: is_fav,
        }));

    let meta_y = title_y + 22.0;
    if !metadata.is_empty() {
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
        || !state.library_search.trim().is_empty()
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
                        state.library_search.clear();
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
    (tokens, textures): (&ShellTokens, &mut LruTextureCache),
    action: &mut ShellAction,
) -> usize {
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
        .collect();
    let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    if netflix {
        let search_q = state.library_search.clone();
        fav_cards.retain(|m| {
            movie_matches(m, state.library_filter, &state.filter_choice, &search_q)
                && library_facets_match(state, &m.primary_fingerprint, &m.primary_file_path, m.duration_secs)
        });
    }
    sort_movie_cards(&mut fav_cards, state.library_sort);
    if fav_cards.is_empty() {
        let total_starred = state.favourites.len();
        let center=ui.available_rect_before_wrap().center()-Vec2::new(right_pad*0.5,0.);
        crate::icons::paint_asset(ui.painter(),Rect::from_center_size(center-Vec2::new(0.,74.),Vec2::splat(40.)),"heart",tokens.accent);
        ui.painter().text(center-Vec2::new(0.,26.),egui::Align2::CENTER_CENTER,
            if total_starred==0 {"No favourites yet"} else {"No matching favourites"},FontId::proportional(20.),tokens.text_primary);
        ui.painter().text(center+Vec2::new(0.,4.),egui::Align2::CENTER_CENTER,
            if total_starred==0 {"Select the heart on a video to save it here."} else {"Saved videos will appear when they are available."},
            FontId::proportional(14.),tokens.text_secondary);
    } else {
        render_movie_grid(ui, &fav_cards, right_pad, state, tokens, textures, action);
    }

    fav_cards.len()
}

pub(crate) fn render_explorer_table_header(
    ui: &mut Ui,
    id_prefix: &str,
    titles: &[&str],
    widths: &mut [f32],
    (sort_col, sort_asc): (&mut usize, &mut bool),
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

fn library_table_row(ui: &mut Ui, total_table_w: f32, idx: usize, tokens: &ShellTokens) -> (Rect, egui::Response) {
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
    (row_rect, row_resp)
}

fn paint_library_cells(
    ui: &Ui, row_rect: Rect, mut rx: f32, widths: &[f32], cells: &[(&str, Color32)], tokens: &ShellTokens,
) {
    for (ci, (val, col)) in cells.iter().enumerate() {
        let cw = widths[ci];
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
                    (&mut state.list_sort_col, &mut state.list_sort_asc),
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
                            let (row_rect, row_resp) = library_table_row(ui, total_table_w, idx, tokens);
                            let hover = row_resp.hovered();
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
                            paint_library_cells(ui, row_rect, rx, &w[1..], &cells, tokens);
                            if row_resp.clicked() {
                                if state.library_tab == LibraryTab::Movies {
                                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("library_movie"), movie.primary_fingerprint.clone()));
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
    let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let tiles = state.series_tiles;
    let media = crate::skin_layout::for_skin(&state.settings.skin_id).media;
    let (columns, card_w, gap) = media.grid(grid_w, tiles, false, netflix);
    let poster_h = (card_w * if tiles { 1.5 } else { 0.5625 }).round();
    let row_h = poster_h + if netflix { 50. } else { 74. };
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
                        if netflix {
                            crate::netflix_library::render_netflix_movie_card(
                                ui,
                                card_rect,
                                poster_h,
                                tiles,
                                true,
                                movie,
                                state,
                                tokens,
                                textures,
                                action,
                            );
                            continue;
                        }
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
                            is_4k: movie.height.unwrap_or_default() >= 2160,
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
    state: &mut ShellState,
    (tokens, textures): (&ShellTokens, &mut LruTextureCache),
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
                    (&mut state.list_sort_col, &mut state.list_sort_asc),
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
                            let (row_rect, row_resp) = library_table_row(ui, total_table_w, idx, tokens);
                            let hover = row_resp.hovered();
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
                            paint_library_cells(ui, row_rect, rx, &w[1..], &cells, tokens);
                            if row_resp.clicked() {
                                state.selected_series = Some(item.series_key.clone());
                            }
                            if let Some(ep) = item.next_episode_item.as_ref() {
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

    let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let tiles = state.series_tiles;
    let grid_w = (ui.available_width() - right_pad).max(1.);
    let media = crate::skin_layout::for_skin(&state.settings.skin_id).media;
    let (columns, card_w, gap) = media.grid(grid_w, tiles, true, netflix);
    let card_h = (card_w * if tiles { 1.5 } else { 9. / 16. }).round();
    let rows = series.len().div_ceil(columns);
    let total_rows = if rows > 0 { rows + 1 } else { 0 };
    let row_pitch = card_h + if netflix { 62. } else { 84. };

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
                        if netflix {
                            let (_, card_rect) = ui.allocate_space(Vec2::new(card_w, row_pitch - 10.0));
                            crate::netflix_library::render_netflix_series_card(
                                ui,
                                card_rect,
                                card_h,
                                tiles,
                                true,
                                item,
                                positions,
                                state,
                                tokens,
                                textures,
                                _action,
                            );
                            continue;
                        }
                        ui.allocate_ui_with_layout(Vec2::new(card_w, row_pitch - 10.0), Layout::top_down(Align::Min), |ui| {
                            let (surface, response) = ui.allocate_exact_size(
                                Vec2::new(card_w, card_h + 64.), Sense::click());
                            let rect = Rect::from_min_size(surface.min, Vec2::new(card_w, card_h));
                            if response.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if let Some(ep) = item.next_episode_item.as_ref().or_else(|| item.episodes.first()) {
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
                            let frames = std::iter::once(item.primary_fingerprint.as_str())
                                .chain(item.episodes.iter().map(|e| e.fingerprint.as_str()));
                            let (texture, pending) = tile_art(ui, textures, tmdb_poster.as_ref(), frames);
                            let tile_radius = CornerRadius::same(4);
                            if let Some(texture) = texture.as_ref() {
                                ui.painter().rect_filled(rect, tile_radius, tokens.content_surface);
                                crate::design_tokens::paint_cover_image(ui, texture, rect, tile_radius);
                                if item.progress > 0.0 {
                                    crate::ui_kit::tile_progress(ui.painter(), rect, 4, item.progress, tokens.accent);
                                }
                            } else {
                                tile_placeholder(ui, rect, pending, state.settings_reduce_motion);
                            }
                            if !pending {
                                ui.painter().rect_stroke(
                                    rect,
                                    tile_radius,
                                    Stroke::new(1.0, if response.hovered() { tokens.accent } else { tokens.divider }),
                                    StrokeKind::Inside,
                                );
                                if response.hovered() {
                                    ui.painter().circle_filled(rect.center(), 22., tokens.accent);
                                    paint_play_triangle(ui.painter(), rect.center(), 7.5, crate::ui_kit::contrast_on_accent(tokens.accent));
                                }
                            }
                            paint_tile_media_icons(
                                ui.painter(),
                                egui::pos2(rect.right() - 8.0, rect.top() + 8.0),
                                item.episodes.iter().any(|e| e.height.unwrap_or(0) >= 2160),
                                item.episodes.iter().any(|e| e.is_hdr),
                                card_is_remote(&item.primary_file_path),
                            );

                            if response.clicked() {
                                state.selected_series = Some(item.series_key.clone());
                                state.selected_series_season = None;
                            }

                            let title_y = rect.bottom() + 6.0;
                            let dots_rect = Rect::from_min_size(
                                egui::pos2(surface.max.x - 26.0, title_y - 1.0),
                                Vec2::new(26.0, 20.0),
                            );
                            let fav_key = &item.primary_fingerprint;
                            let is_fav = !fav_key.is_empty() && state.favourites.contains(fav_key);
                            let fav_rect = Rect::from_min_size(
                                egui::pos2(dots_rect.min.x - 24.0, title_y - 1.0),
                                Vec2::new(22.0, 20.0),
                            );
                            let f_resp = ui
                                .interact(
                                    fav_rect,
                                    ui.scope_id().with(("series_fav", &item.series_key)),
                                    Sense::click(),
                                )
                                .on_hover_text(if is_fav { "Remove from Favourites" } else { "Add to Favourites" });
                            if f_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            crate::icons::paint_asset(
                                ui.painter(),
                                Rect::from_center_size(fav_rect.center(), Vec2::splat(18.)),
                                crate::icons::love_icon(is_fav, f_resp.hovered(), f_resp.is_pointer_button_down_on()),
                                if is_fav {
                                    tokens.accent
                                } else if f_resp.hovered() || response.hovered() {
                                    tokens.text_primary
                                } else {
                                    tokens.text_muted
                                },
                            );
                            if f_resp.clicked() && !fav_key.is_empty() {
                                *_action = ShellAction::ToggleFavourite(fav_key.clone());
                            }

                            let d_resp = ui
                                .interact(
                                    dots_rect,
                                    ui.scope_id().with(("series_dots", &item.series_key)),
                                    Sense::click(),
                                );
                            crate::more::action_help(&d_resp, "More options");
                            if d_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let active = d_resp.hovered() || d_resp.has_focus() || egui::Popup::menu(&d_resp).is_open();
                            crate::icons::paint_asset(
                                ui.painter(),
                                Rect::from_center_size(dots_rect.center(), Vec2::splat(18.)),
                                "more-horizontal",
                                if active { tokens.text_primary } else { tokens.text_secondary },
                            );
                            egui::Popup::menu(&d_resp).gap(7.).frame(crate::more::menu_frame(ui.ctx())).show(|ui| {
                                crate::more::begin(ui, 224., 36.);
                                if crate::more::row(ui, "fix-match", "Change TMDB…") {
                                    *_action = ShellAction::ChangeTmdb(item.primary_fingerprint.clone());
                                    ui.close();
                                }
                            });

                            let font = FontId::proportional(13.);
                            let title = truncate_text(ui, &item.title, font.clone(), (card_w - 56.).max(1.));
                            ui.painter().text(
                                egui::pos2(surface.min.x, title_y + 9.0),
                                Align2::LEFT_CENTER,
                                title,
                                font,
                                if response.hovered() { tokens.accent } else { tokens.text_primary },
                            );

                            let tmdb_info = state.tmdb_info_for(&item.series_key);
                            let ep_text = if tmdb_info.is_some() {
                                format!(
                                    "{} episode{}",
                                    item.episode_count,
                                    if item.episode_count == 1 { "" } else { "s" }
                                )
                            } else {
                                format!(
                                    "{} season{}, {} episode{}",
                                    item.season_count,
                                    if item.season_count == 1 { "" } else { "s" },
                                    item.episode_count,
                                    if item.episode_count == 1 { "" } else { "s" }
                                )
                            };
                            let meta_font = FontId::proportional(11.5);
                            let meta = truncate_text(ui, &ep_text, meta_font.clone(), card_w.max(1.));
                            ui.painter().text(
                                egui::pos2(surface.min.x, title_y + 22.0),
                                Align2::LEFT_TOP,
                                meta,
                                meta_font,
                                tokens.text_muted,
                            );
                            if let Some(info) = tmdb_info {
                                let missing = (info.total_episodes as usize).saturating_sub(item.episode_count);
                                let (status_txt, status_col) = if missing > 0 {
                                    (format!("{missing} missing"), tokens.accent)
                                } else {
                                    ("Complete".to_string(), tokens.success)
                                };
                                ui.painter().text(
                                    egui::pos2(surface.min.x, title_y + 37.0),
                                    Align2::LEFT_TOP,
                                    status_txt,
                                    FontId::proportional(11.0),
                                    status_col,
                                );
                            }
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

fn sort_movie_cards(filtered: &mut [MovieCardViewModel], sort: crate::view_models::SortOption) {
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
    let pad_x = crate::skin_layout::for_skin(&state.settings.skin_id).media.page_inset(available.width());
    let page_rect = Rect::from_min_max(
        egui::pos2(available.left()+pad_x,available.top()+if state.settings.skin_id.eq_ignore_ascii_case("netflix"){16.}else{10.}),
        egui::pos2(available.right(), available.bottom()),
    );
    let mut page = outer_ui.new_child(egui::UiBuilder::new().max_rect(page_rect));
    page.set_clip_rect(page_rect);
    let ui = &mut page;
    state.ensure_library_models(items, positions);
    if state.library_subview == crate::shell_state::LibrarySubView::Category
        && state.selected_series.is_none()
        && state.selected_folder.is_none()
    {
        state.apply_default_library_tab();
    }
    let active_items = std::sync::Arc::clone(&state.library_cache.active_items);
    let movies = std::sync::Arc::clone(&state.library_cache.movies);
    let series = std::sync::Arc::clone(&state.library_cache.series);
    let other_videos = std::sync::Arc::clone(&state.library_cache.other_videos);
    let mut action = ShellAction::None;
    if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        crate::netflix_library::details::capture(ui.ctx(), state);
    } else {
        let id = egui::Id::unique("library_movie");
        if let Some(movie) = ui.ctx().data(|d|d.get_temp::<String>(id)).and_then(|fp|active_items.iter().find(|m|m.fingerprint==fp)) {
            if let Some(sc) = series.iter().find(|s| s.episodes.iter().any(|e| e.fingerprint == movie.fingerprint)
                || movie.series_id.as_deref().is_some_and(|sid| s.series_key == sid.to_lowercase().trim()))
            {
                ui.ctx().data_mut(|d| d.remove::<String>(id));
                state.selected_series = Some(sc.series_key.clone());
                return render_series_detail_page(ui, sc, state, positions, textures);
            }
            let start = positions.get(&movie.fingerprint).filter(|p|!p.completed).map_or(0.,|p|p.position_secs);
            let mut file_info = None;
            crate::ui_helpers::slim_vscroll(ui,"movie_feature",|ui|{
                if state.settings.skin_id == "vlc" {
                    let label = match state.library_tab {
                        LibraryTab::Videos => "All videos",
                        LibraryTab::Series => "All series",
                        _ => "All movies",
                    };
                    if crate::shell::vlc::page_back(ui, label) {
                        ui.ctx().data_mut(|d| d.remove::<String>(id));
                    }
                }
                let info = state.tmdb_library_details.get(&movie.fingerprint);
                let cinematic = state.settings.skin_id == "vlc";
                let tex = crate::showcase::hero_art(ui,state,textures,&movie.fingerprint,None,!cinematic);
                if cinematic {
                    if let Some(tex) = &tex {
                        crate::netflix_library::paint_full_bleed_hero_bg(ui,tex,ui.cursor().top());
                    }
                } else { crate::showcase::ambient(ui,tex.as_ref(),false); }
                let width = ui.available_width() - 24.;
                let poster = (width * 0.28).clamp(100., 290.);
                ui.add_space(8.);
                ui.horizontal_top(|ui| {
                    if !cinematic {
                    let (r,_) = ui.allocate_exact_size(Vec2::new(poster,poster*1.5),Sense::hover());
                    ui.painter().rect_filled(r,14,tokens.field_fill);
                    if let Some(t) = tex { crate::design_tokens::paint_cover_image(ui,&t,r,CornerRadius::same(14)); }
                    }
                    ui.add_space(if cinematic { width * 0.04 } else { 18. });
                    ui.vertical(|ui| {
                        ui.set_width(if cinematic { (width * 0.86).min(620.) } else { (width-poster-36.).max(120.) });
                        if cinematic { ui.add_space((ui.ctx().content_rect().height()*0.23).clamp(42.,240.)); }
                        let back_label = match state.library_tab {
                            LibraryTab::Videos => "← All videos",
                            LibraryTab::Series => "← All series",
                            _ => "← All movies",
                        };
                        if (!cinematic && detail_back(ui, back_label)) || (!state.in_settings() && !ui.ctx().egui_wants_keyboard_input()
                            && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                            ui.ctx().data_mut(|d| d.remove::<String>(id));
                        }
                        ui.add_space(14.);
                        let title = info.map(|i|i.name.as_str()).filter(|t|!t.is_empty()).unwrap_or(&movie.title);
                        if let Some(logo) = crate::title_art::logo(ui.ctx(), state, textures, info) {
                            ui.add(egui::Image::new(egui::load::SizedTexture::from_handle(&logo))
                                .max_size(Vec2::new(ui.available_width().min(320.), 80.))).on_hover_text(title);
                        } else {
                            ui.label(RichText::new(title).size((width*0.036).clamp(26.,42.)).color(tokens.text_primary));
                        }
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
                            if cinematic {
                                let tk = crate::skins::vlc::palette(ui).tokens;
                                let (r, play) = ui.allocate_exact_size(Vec2::new(114., 36.), Sense::click());
                                ui.painter().rect_filled(r, 5, if play.hovered() {tk.accent_bright} else {tk.accent_main});
                                crate::skins::vlc::icons::draw_svg_icon(ui.painter(),r.left_center()+Vec2::new(24.,0.),18.,tk.bg_b2,"play");
                                ui.painter().text(r.center()+Vec2::new(8.,0.),Align2::CENTER_CENTER, if start>0. {crate::tr("Resume")} else {crate::tr("Play")},FontId::proportional(14.),tk.bg_b2);
                                if play.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    action=ShellAction::PlayMediaFromMiniBar{path:movie.file_path.clone().into(),start_secs:start,audio_only:false};
                                }
                                let fav = state.favourites.contains(&movie.fingerprint);
                                for (icon,tip) in [("playlist","Add to playlist"),("queue",crate::tr("Add to queue")),(if fav {"favorite-active"}else{"favorite"},"Toggle favourite")] {
                                    let (r,resp)=ui.allocate_exact_size(Vec2::splat(36.),Sense::click());
                                    ui.painter().rect_filled(r,5,if resp.hovered(){tk.bg_a1}else{tk.bg_a4});
                                    crate::skins::vlc::icons::draw_svg_icon(ui.painter(),r.center(),20.,if icon=="favorite-active"{tk.accent_main}else{tk.fg_2},icon);
                                    if crate::more::action_tip(resp, tip).clicked() {
                                        action=match icon {
                                            "playlist"=>ShellAction::OpenAddToPlaylistModal(movie.file_path.clone()),
                                            "queue"=>ShellAction::EnqueueMedia(vec![movie.file_path.clone().into()]),
                                            _=>ShellAction::ToggleFavourite(movie.fingerprint.clone()),
                                        };
                                    }
                                }
                            } else {
                            let label = if start > 0. { "▶   Resume".to_owned() } else { "▶  Play".into() };
                            if ui.add(egui::Button::new(RichText::new(label).color(Color32::BLACK)).fill(Color32::WHITE).corner_radius(22).min_size(Vec2::new(108.,42.))).clicked() {
                                action=ShellAction::PlayMediaFromMiniBar { path:movie.file_path.clone().into(),start_secs:start,audio_only:false };
                            }
                            if crate::icons::round_action(ui, "folder-plus", "Add to playlist", false, tokens.text_primary).clicked() {
                                action = ShellAction::OpenAddToPlaylistModal(movie.file_path.clone());
                            }
                            if crate::icons::round_action(ui, "queue", crate::tr("Add to queue"), false, tokens.text_primary).clicked() {
                                action = ShellAction::EnqueueMedia(vec![movie.file_path.clone().into()]);
                            }
                            let fav = state.favourites.contains(&movie.fingerprint);
                            if crate::icons::love_button(ui, fav, tokens.text_primary).clicked() {
                                action=ShellAction::ToggleFavourite(movie.fingerprint.clone());
                            }
                            }
                            detail_menu(ui, &movie.fingerprint, Some((movie, positions.get(&movie.fingerprint).is_some_and(|p| p.completed))), &mut file_info, &mut action);
                        });
                    });
                });
                if cinematic { ui.add_space(32.); }
                if let Some(info) = info { cast_strip(ui,textures,info); }
            });
            if file_info.is_some() { state.selected_media_info = file_info; }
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
                    (LibraryTab::Movies, crate::tr("Movies"), movies.len()),
                    (LibraryTab::Series, crate::tr("Series"), series.len()),
                    (LibraryTab::Playlists, crate::tr("Playlists"), playlist_count),
                    (LibraryTab::Videos, crate::tr("Videos"), other_videos.len()),
                ] {
                    let active = state.library_tab == tab
                        && state.library_subview == crate::shell_state::LibrarySubView::Category;
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(76.0, 28.0), Sense::click());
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
                    egui::Id::unique("valor_fallback_lib_tabs_glide"),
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
                        state.library_tab_user_picked = true;
                        state.selected_series = None;
                        ui.ctx().data_mut(|d| d.remove::<String>(egui::Id::unique("library_movie")));
                    }
                }
            });
    };

    let is_netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let titlebar_has_tabs: bool = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::unique("valor_titlebar_has_lib_tabs")))
        .unwrap_or(false);
    let favourites = state.library_subview == crate::shell_state::LibrarySubView::Favourites;
    let fav_only = state.library_subview == crate::shell_state::LibrarySubView::Favourites;
    let (cue_opacity, cue_dy, nf_cross) = if is_netflix && state.selected_series.is_none() {
        let cross = crate::netflix_library::tab_cross_transition(
            ui,
            crate::netflix_library::TabContentKey {
                fav_only,
                tab: state.library_tab,
                portrait: state.series_tiles,
            },
            state.settings_reduce_motion,
        );
        (1.0, 0.0, Some(cross))
    } else {
        #[derive(Clone, PartialEq, Eq)]
        struct LibraryCueKey {
            fav_only: bool,
            tab: LibraryTab,
            series: Option<String>,
        }
        let cue_key = LibraryCueKey {
            fav_only,
            tab: state.library_tab,
            series: if fav_only { None } else { state.selected_series.clone() },
        };
        let (op, dy) = crate::ui_helpers::arke_cue_transition(
            ui,
            egui::Id::unique("valor_lib_content_cue"),
            cue_key,
            state.settings_reduce_motion,
        );
        (op, dy, None)
    };
    let video_filter = egui::Id::unique("tissuepaper_video_filter");
    let mut duration_group = 0u8;
    let mut play_visible = false;
    if state.settings.skin_id == "tissuepaper" && !favourites && state.selected_series.is_none() {
        let tab = state.library_tab;
        let title = match tab {
            LibraryTab::Movies => crate::tr("Movies"),
            LibraryTab::Series => crate::tr("Series"),
            LibraryTab::Videos => crate::tr("Videos"),
            LibraryTab::Playlists => crate::tr("Playlists"),
        };
        let feature = match tab {
            LibraryTab::Movies => movies.first().and_then(|m| active_items.iter()
                .find(|item| item.fingerprint == m.primary_fingerprint)
                .map(|item|(item, None, m.display_title.as_str()))),
            LibraryTab::Series => series.first().and_then(|show| show.next_episode_item.as_ref()
                .or_else(||show.episodes.first())
                .map(|item|(item,Some(show.series_key.as_str()),show.title.as_str()))),
            _ => None,
        };
        if let Some((item,key,name)) = feature.filter(|_| available.height() >= 480.) {
            let start = positions.get(&item.fingerprint).filter(|p| !p.completed).map_or(0., |p|p.position_secs);
            if crate::showcase::feature(ui,state,textures,crate::showcase::Entry::new(item,key,name,start),true,None) {
                action = ShellAction::PlayMediaFromMiniBar {path:item.file_path.clone().into(),start_secs:start,audio_only:false};
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(title).size(crate::shell_tokens::typography::PAGE_TITLE).color(tokens.text_primary));
            if tab == LibraryTab::Videos {
                ui.with_layout(Layout::right_to_left(Align::Center),|ui| {
                    play_visible = ui.add_enabled_ui(!other_videos.is_empty(),|ui| {
                        crate::skins::tissuepaper::pill(ui,tokens,"▶  Play all",true).clicked()
                    }).inner;
                });
            }
        });
        if tab == LibraryTab::Videos {
            duration_group = ui.data(|d|d.get_temp(video_filter)).unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                for (i,label) in ["All videos","Downloads","Clips","Short films"].into_iter().enumerate() {
                    if crate::skins::tissuepaper::pill(ui,tokens,label,duration_group == i as u8).clicked() {
                        if i == 1 {
                            action = state.root_folders.iter().find(|f| f.name.eq_ignore_ascii_case("Downloads"))
                                .map_or(ShellAction::AddFolderPicker, |f|ShellAction::SelectFolder(f.path.clone()));
                        } else {
                            duration_group = i as u8;
                            ui.data_mut(|d|d.insert_temp(video_filter,duration_group));
                        }
                    }
                }
                use crate::view_models::SortOption;
                egui::ComboBox::from_id_salt("paper_sort").selected_text(match state.library_sort {
                    SortOption::TitleAsc => "Name",
                    SortOption::DurationDesc => "Duration",
                    SortOption::FileSizeDesc => "File size",
                    _ => "Date added",
                }).show_ui(ui,|ui| {
                    for (key,label) in [(SortOption::RecentlyAdded,"Date added"),(SortOption::TitleAsc,"Name"),
                        (SortOption::DurationDesc,"Duration"),(SortOption::FileSizeDesc,"File size")] {
                        ui.selectable_value(&mut state.library_sort,key,label);
                    }
                });
            });
        }
        ui.add_space(spacing::PAD_12);
    } else if is_netflix {
        if state.selected_series.is_none() {
            crate::netflix_library::paint_ambient_wash(ui, available);
            if let Some(cross) = nf_cross.as_ref().filter(|c| c.incoming.reveal_t < 1.0) {
                crate::motion::page(ui.ctx(), cross.incoming.reveal_t, state.settings_reduce_motion);
            }
            let header_count = ui
                .ctx()
                .data(|d| d.get_temp::<usize>(egui::Id::unique("valor_library_active_count")))
                .unwrap_or(match (favourites, state.library_tab) {
                    (true, _) => state.favourites.len(),
                    (false, LibraryTab::Movies) => movies.len(),
                    (false, LibraryTab::Series) => series.len(),
                    (false, LibraryTab::Videos) => other_videos.len(),
                    (false, LibraryTab::Playlists) => playlist_count,
                });
            crate::netflix_library::render_header(ui, state, tokens, pad_x, header_count, &mut action);
        }
    } else if !favourites && !titlebar_has_tabs && state.settings.skin_id != "vlc" {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
            render_left_controls(ui, state);
        });
        ui.add_space(spacing::PAD_8);
    }

    if let Some(series_key) = state.selected_series.clone() {
        let resolved_idx = state
            .library_cache
            .series_index
            .get(&series_key)
            .copied()
            .or_else(|| {
                state.tmdb_info_for(&series_key).and_then(|info| {
                    let canon = info.name.to_lowercase().trim().to_string();
                    state.library_cache.series_index.get(&canon).copied()
                })
            });
        if let Some(item) = resolved_idx.and_then(|idx| series.get(idx)) {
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
            duration_group: u8,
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

        let right_pad = pad_x;
        let content_right = ui.max_rect().max.x.max(ui.cursor().min.x + 200.0);
        let content_rect = Rect::from_min_max(
            ui.cursor().min,
            egui::pos2(content_right, ui.max_rect().bottom().max(ui.cursor().min.y + 100.0)),
        );

        let active_search = if is_netflix {
            state.library_search.clone()
        } else {
            String::new()
        };

        let render_layer = |ui: &mut Ui,
                            state: &mut ShellState,
                            textures: &mut LruTextureCache,
                            action: &mut ShellAction,
                            display_tab: LibraryTab,
                            fav_only: bool,
                            display_portrait: bool,
                            dx: f32,
                            dy: f32,
                            opacity: f32,
                            reveal_t: f32,
                            disabled: bool|
         -> usize {
            let cur_key = TabFilterKey {
                sig: state.library_cache.sig.clone(),
                duration_group,
                fav_only,
                tab: display_tab,
                filter: state.library_filter,
                choice: state.filter_choice.clone(),
                search: active_search.clone(),
                sort: state.library_sort,
                fav_count: state.favourites.len(),
            };
            let cache_id = egui::Id::unique(("valor_lib_tab_filter_cache", display_tab as u8, fav_only));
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
                    match display_tab {
                        LibraryTab::Movies => {
                            f_movies = movies
                                .iter()
                                .filter(|m| {
                                    movie_matches(m, state.library_filter, &state.filter_choice, &active_search)
                                        && library_facets_match(state, &m.primary_fingerprint, &m.primary_file_path, m.duration_secs)
                                })
                                .cloned()
                                .collect();
                            sort_movie_cards(&mut f_movies, state.library_sort);
                        }
                        LibraryTab::Series => {
                            f_series = series
                                .iter()
                                .filter(|s| {
                                    series_matches(s, state.library_filter, &state.filter_choice, &active_search)
                                        && library_facets_match(state, &s.primary_fingerprint, &s.primary_file_path, s.episodes.first().map_or(0., |e| e.duration))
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
                                .filter(|m| match duration_group {
                                    2 => m.duration_secs > 0. && m.duration_secs < 300.,
                                    3 => (300.0..=2400.).contains(&m.duration_secs),
                                    _ => true,
                                })
                                .filter(|m| {
                                    movie_matches(m, state.library_filter, &state.filter_choice, &active_search)
                                        && library_facets_match(state, &m.primary_fingerprint, &m.primary_file_path, m.duration_secs)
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

            let anim_content_rect = content_rect.translate(Vec2::new(dx, dy));
            let mut content_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("nf_lib_layer", fav_only, display_tab as u8, display_portrait))
                    .max_rect(anim_content_rect),
            );
            content_ui.set_clip_rect(content_rect);
            let _ = disabled;
            if opacity < 0.999 {
                content_ui.set_opacity(opacity);
            }
            if is_netflix {
                crate::motion::page(ui.ctx(), reveal_t, state.settings_reduce_motion);
            }

            let saved_tab = state.library_tab;
            let saved_subview = state.library_subview;
            let saved_tiles = state.series_tiles;
            state.library_tab = display_tab;
            state.library_subview = if fav_only {
                crate::shell_state::LibrarySubView::Favourites
            } else {
                crate::shell_state::LibrarySubView::Category
            };
            state.series_tiles = display_portrait;

            let count = if fav_only {
                render_favourites_view(
                    &mut content_ui,
                    &active_items,
                    positions,
                    right_pad,
                    state,
                    (tokens, textures),
                    action,
                )
            } else {
                match display_tab {
                    LibraryTab::Movies => {
                        render_movie_grid(
                            &mut content_ui,
                            &cached.movies,
                            right_pad,
                            state,
                            tokens,
                            textures,
                            action,
                        );
                        cached.movies.len()
                    }
                    LibraryTab::Series => {
                        render_series_grid(
                            &mut content_ui,
                            &cached.series,
                            positions,
                            right_pad,
                            state,
                            (tokens, textures),
                            action,
                        );
                        cached.series.len()
                    }
                    LibraryTab::Videos => {
                        if play_visible && !cached.videos.is_empty() {
                            *action = ShellAction::PlayFolder(cached.videos.iter()
                                .map(|m|PathBuf::from(&m.primary_file_path)).collect());
                        }
                        render_movie_grid(
                            &mut content_ui,
                            &cached.videos,
                            right_pad,
                            state,
                            tokens,
                            textures,
                            action,
                        );
                        cached.videos.len()
                    }
                    LibraryTab::Playlists => {
                        crate::playlists_tab::render_playlists_view(
                            &mut content_ui,
                            state,
                            &active_items,
                            tokens,
                            textures,
                            action,
                        );
                        playlist_count
                    }
                }
            };

            state.library_tab = saved_tab;
            state.library_subview = saved_subview;
            state.series_tiles = saved_tiles;
            if is_netflix {
                crate::motion::page(ui.ctx(), 1.0, state.settings_reduce_motion);
            }
            count
        };

        let active_tab_count = if let Some(cross) = nf_cross {
            if let Some(out) = cross.outgoing {
                let mut dummy_action = ShellAction::None;
                render_layer(
                    ui,
                    state,
                    textures,
                    &mut dummy_action,
                    out.key.tab,
                    out.key.fav_only,
                    out.key.portrait,
                    out.dx,
                    0.0,
                    out.opacity,
                    out.reveal_t,
                    true,
                );
            }
            let inc = cross.incoming;
            render_layer(
                ui,
                state,
                textures,
                &mut action,
                inc.key.tab,
                inc.key.fav_only,
                inc.key.portrait,
                inc.dx,
                0.0,
                inc.opacity,
                inc.reveal_t,
                false,
            )
        } else {
            render_layer(
                ui,
                state,
                textures,
                &mut action,
                state.library_tab,
                fav_only,
                state.series_tiles,
                0.0,
                cue_dy,
                cue_opacity,
                1.0,
                false,
            )
        };
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique("valor_library_active_count"), active_tab_count));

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

pub(crate) fn parse_sxxexx_from_filename(file_path: &str) -> Option<(u32, u32)> {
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

pub(crate) fn is_air_date_future(air_date: &str) -> bool {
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

pub(crate) fn vlc_detail_action(ui: &mut Ui, icon: &str, label: &str, active: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.), Sense::click());
    paint_detail_action(ui, r, icon, active, resp.hovered());
    crate::more::action_tip(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_detail_action(ui: &Ui, r: Rect, icon: &str, active: bool, hovered: bool) {
    let tk = crate::skins::vlc::palette(ui).tokens;
    let fill = if active { tk.bg_accent_bright } else if hovered { tk.bg_a1 } else { tk.bg_a4 };
    ui.painter().rect_filled(r, 5, fill);
    let color = if active { tk.accent_main } else { tk.fg_2 };
    crate::skins::vlc::icons::draw_svg_icon(ui.painter(), r.center(), 20., color, icon);
}

pub(crate) fn detail_popup(ui: &mut Ui, width: f32, height: f32, rows: impl FnOnce(&mut Ui)) {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More options"));
    crate::more::action_help(&resp, "More options");
    let popup = egui::Popup::menu(&resp).gap(7.);
    if crate::more::netflix(ui.ctx()) {
        if popup.is_open() || resp.hovered() {
            ui.painter().circle_filled(r.center(), 18., crate::more::HOVER);
        }
        crate::more::dots(ui.painter(), r.center(), if popup.is_open() { 1. } else { 0. });
        let screen = ui.ctx().content_rect();
        let room = (screen.bottom() - r.bottom()).max(r.top() - screen.top());
        popup.width(width).frame(crate::more::menu_frame(ui.ctx())).show(|menu| {
            menu.set_width(width);
            menu.spacing_mut().item_spacing = egui::vec2(0., 2.);
            egui::ScrollArea::vertical().max_height((room - 28.).max(40.).min(height))
                .auto_shrink([false, true]).show(menu, rows);
        });
        return;
    }
    let active = popup.is_open() || resp.hovered() || resp.has_focus();
    if let Some(tk) = crate::playback_dialog::vlc_theme(ui.ctx()) {
        paint_detail_action(ui, r, "more", false, active);
        popup.width(224.).frame(egui::Frame::new().fill(tk.bg_a4).corner_radius(6).inner_margin(6)).show(rows);
        return;
    }
    let fill = if active { Color32::from_rgb(63,63,68) } else { Color32::from_black_alpha(125) };
    ui.painter().circle_filled(r.center(), 19.5, fill);
    ui.painter().circle_stroke(r.center(), 19.5,
        Stroke::new(1., Color32::from_white_alpha(if active { 115 } else { 65 })));
    crate::icons::paint_asset(ui.painter(), r.shrink(9.), "more-horizontal", Color32::WHITE);
    popup.width(224.).frame(crate::more::menu_frame(ui.ctx())).show(rows);
}

pub(crate) fn detail_menu(
    ui: &mut Ui,
    fp: &str,
    movie: Option<(&MediaItem, bool)>,
    selected_info: &mut Option<String>,
    action: &mut ShellAction,
) {
    detail_popup(ui, 224., 212., |ui| {
        crate::more::begin(ui,224.,if movie.is_some(){212.}else{82.});
        let row=crate::more::row;
        if let Some((item, watched)) = movie {
            if row(ui, "check", if watched { "Mark as unwatched" } else { "Mark as watched" }) {
                *action = ShellAction::MarkMovieWatched {
                    fingerprint: fp.into(), duration: item.duration, watched: !watched,
                };
                ui.close();
            }
            let reveal = if cfg!(target_os = "macos") { "Show in Finder" }
                else if cfg!(windows) { "Show in Explorer" } else { "Show in folder" };
            if !item.is_missing && std::path::Path::new(&item.file_path).is_absolute()
                && row(ui, "folder-open", reveal) {
                *action = ShellAction::OpenInExplorer(item.file_path.clone().into());
                ui.close();
            }
            if row(ui, "info", "File info") {
                *selected_info = Some(fp.into());
                ui.close();
            }
            let (line, _) = ui.allocate_exact_size(Vec2::new(224., 14.), Sense::hover());
            ui.painter().hline(line.x_range().shrink(8.), line.center().y,
                Stroke::new(1., Color32::from_white_alpha(44)));
        }
        if row(ui, "fix-match", "Change TMDB…") {
            *action = ShellAction::ChangeTmdb(fp.into());
            ui.close();
        }
        if row(ui, "trash", "Remove from library") {
            *action = ShellAction::RemoveFromLibrary(fp.into());
            ui.close();
        }
    });
}

pub(crate) fn cast_strip(ui: &mut Ui, textures: &mut LruTextureCache, info: &crate::shell_state::TmdbSeriesInfo) {
    crate::netflix_library::render_netflix_cast_strip(ui, textures, info);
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
        radii, section_label,
    };

    let mut action = ShellAction::None;
    let play_target = crate::view_models::series_play_target(&item.episodes, positions);
    let tmdb_info = state.tmdb_info_for(&item.series_key).or_else(|| state.tmdb_library_details.get(&item.primary_fingerprint)).cloned();

    let full_rect = ui.max_rect();
    if !matches!(state.settings.skin_id.as_str(), "vlc" | "netflix") {
        ui.painter().rect_filled(full_rect, CornerRadius::ZERO, colors::BG);
    }

    let vlc_header = state.settings.skin_id == "vlc";
    crate::ui_helpers::slim_vscroll(
        ui,
        ("series_hero_detail_scroll", &item.series_key),
        |ui| {
            if vlc_header && crate::shell::vlc::page_back(ui, "All series") {
                state.selected_series = None;
                state.selected_series_season = None;
            }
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
            let netflix = matches!(state.settings.skin_id.as_str(), "vlc" | "netflix");
            let key = egui::Id::unique(("episode_layout", netflix));
            let mut tiles = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(netflix);
            let series_back = |ui: &mut Ui, state: &mut ShellState| {
                if vlc_header { return; }
                if detail_back(ui, "← All series") {
                    state.selected_series = None;
                    state.selected_series_season = None;
                }
                ui.add_space(14.);
            };
            if stack_hero {
                series_back(ui, state);
            }
            let wide = next_ep_air.is_some() && avail_w >= 970.;
            let next_width = if wide {
                (avail_w * 0.22).clamp(200., metrics::NEXT_EP_CARD_WIDTH)
            } else { metrics::NEXT_EP_CARD_WIDTH.min(avail_w) };
            let poster_limit = if wide { avail_w - 48. - next_width - 540. } else { avail_w * 0.3 };
            let poster_w = if netflix { (avail_w * 0.265).clamp(140.,400.) } else { metrics::HERO_POSTER_WIDTH };
            let poster_w = poster_w.min(poster_limit);
            let poster_h = poster_w * 1.5;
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
                        textures.hero(ui.ctx(), path).cloned());
                    let backdrop = tmdb_info
                        .as_ref()
                        .and_then(|i| i.backdrop_path.as_ref())
                        .filter(|p| p.is_file())
                        .and_then(|p| textures.hero(ui.ctx(), p).cloned())
                        .or_else(|| poster.clone());
                    let win_h = ui
                        .ctx()
                        .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(egui::Id::unique("movie_hero_bg")))
                        .map(|(_, r)| r.height())
                        .unwrap_or_else(|| ui.ctx().content_rect().height());
                    let series_hero_bottom = (ui.cursor().top() + (win_h * 0.60).clamp(360.0, 740.0))
                        .max(ui.cursor().top() + poster_h + 40.0);
                    if let Some(bg_tex) = backdrop.as_ref() {
                        crate::netflix_library::paint_full_bleed_hero_bg(
                            ui,
                            bg_tex,
                            series_hero_bottom,
                        );
                    }
                    crate::showcase::ambient(ui, backdrop.as_ref().or(poster.as_ref()), true);
                } else {
                    Poster::show(
                        ui,
                        &item.title,
                        &poster_cache_key,
                        poster_path.as_ref(),
                        Vec2::new(poster_w, poster_h),
                        radii::THUMB_LG,
                        textures,
                    );
                }

                let next_col_w = if wide {
                    next_width + 24.0
                } else {
                    0.0
                };
                let middle_w = if stack_hero {
                    avail_w
                } else {
                    (ui.available_size_before_wrap().x - next_col_w).floor()
                };

                ui.allocate_ui_with_layout(
                    Vec2::new(middle_w, if netflix { 0.0 } else { poster_h }),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(middle_w);
                        if !stack_hero && state.settings.skin_id != "vlc" {
                            series_back(ui, state);
                        }
                        if netflix {
                            let win_h = ui
                                .ctx()
                                .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(egui::Id::unique("movie_hero_bg")))
                                .map(|(_, r)| r.height())
                                .unwrap_or_else(|| ui.ctx().content_rect().height());
                            let top_space = (win_h - 520.0).clamp(36.0, 220.0);
                            ui.add_space(top_space);
                        }
                        if !stack_hero && state.settings.skin_id == "vlc" {
                            series_back(ui, state);
                        }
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
                            if state.settings.skin_id == "vlc" {
                                let info = tmdb_info.as_ref();
                                let mut metadata = Vec::new();
                                if let Some(year) = info.map(|i| i.release_year.clone()).filter(|y| !y.is_empty()).or_else(|| item.year.map(|y| y.to_string())) {
                                    metadata.push(year);
                                }
                                let seasons = info.map_or(0, |i| i.total_seasons as usize).max(item.season_count as usize);
                                metadata.push(format!("{seasons} season{}", if seasons == 1 { "" } else { "s" }));
                                if let Some(rating) = info.and_then(|i| i.imdb_rating).filter(|r| *r > 0.) {
                                    metadata.push(format!("IMDb {rating:.1}"));
                                } else if let Some(rating) = info.map(|i| i.vote_average).filter(|r| *r > 0.) {
                                    metadata.push(format!("★ {rating:.1}"));
                                }
                                let total = info.map_or(0, |i| i.total_episodes as usize).max(item.episode_count);
                                metadata.push(format!("{} of {total} local", item.episode_count));
                                metadata.push(format!("{} watched", item.watched_count));
                                ui.label(RichText::new(metadata.join("  ·  ")).size(13.).color(Color32::from_gray(212)));
                                return;
                            }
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
                        let has_tmdb_key = state.can_check_integration("tmdb");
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
                                    "Set up and enable TMDB in Settings to see series and episode details.".to_string()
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
                                let clicked = if state.settings.skin_id == "vlc" {
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(156., 42.), egui::Sense::hover());
                                    crate::shell::vlc::action_button(ui, r, &format!("▶  {play_lbl}"), true)
                                } else {
                                    ActionButton::primary(ui.scope_id().with("series_hero_play"), Some(ButtonIcon::Play), &play_lbl).show(ui).clicked()
                                };
                                if clicked {
                                    action = ShellAction::PlayMediaFromMiniBar { path:ep.file_path.clone().into(), start_secs:start, audio_only:false };
                                }
                            }
                            if let Some(link) = item.episodes.iter().find(|ep| !ep.is_missing && crate::view_models::needs_episode_mapping(ep)) {
                                if ActionButton::primary(ui.scope_id().with("map_episode"), None, "Map episode").show(ui).clicked() {
                                    action = ShellAction::MapEpisode(link.fingerprint.clone());
                                }
                            } else if play_target.is_none() && netflix {
                                let (badge_r, _) = ui.allocate_exact_size(Vec2::new(104., 38.), egui::Sense::hover());
                                let border_col = if vlc_header {
                                    crate::skins::vlc::palette(ui).tokens.divider_bright
                                } else {
                                    Color32::from_white_alpha(64)
                                };
                                crate::design_tokens::paint_dashed_border(
                                    ui.painter(),
                                    badge_r.shrink(1.),
                                    4.,
                                    3.,
                                    Stroke::new(1., border_col),
                                );
                                ui.painter().text(
                                    badge_r.center(),
                                    Align2::CENTER_CENTER,
                                    "Unavailable",
                                    FontId::proportional(13.),
                                    if vlc_header {
                                        crate::skins::vlc::palette(ui).tokens.fg_a2
                                    } else {
                                        colors::MUTED
                                    },
                                );
                            }
                            if play_target.is_some()
                                && (if vlc_header {
                                    vlc_detail_action(ui, "queue", "Queue all", false)
                                } else {
                                    crate::icons::round_action(ui, "queue", "Queue all", false, colors::TEXT)
                                }).clicked()
                            {
                                let mut eps: Vec<_> = item.episodes.iter().filter(|e| !e.is_missing && !e.file_path.trim().is_empty() && !crate::view_models::needs_episode_mapping(e)).cloned().collect();
                                eps.sort_by_key(|e| (e.season_number.unwrap_or(0), e.episode_number.unwrap_or(0)));
                                action = ShellAction::EnqueueMedia(
                                    eps.into_iter()
                                        .map(|e| std::path::PathBuf::from(e.file_path))
                                        .collect(),
                                );
                            }
                            if let Some(target_path) = play_target
                                .map(|e| e.file_path.as_str())
                                .or_else(|| (!item.primary_file_path.trim().is_empty()).then_some(item.primary_file_path.as_str()))
                            {
                                if (if vlc_header {
                                    vlc_detail_action(ui, "playlist", "Add to playlist", false)
                                } else {
                                    crate::icons::round_action(ui, "folder-plus", "Add to playlist", false, colors::TEXT)
                                }).clicked() {
                                    action = ShellAction::OpenAddToPlaylistModal(target_path.to_owned());
                                }
                            }
                            if !item.episodes.is_empty() {
                                let label = if item.is_completed { "Mark unwatched" } else { "Mark watched" };
                                let pal = crate::ui_kit::palette(ui.ctx());
                                if (if vlc_header { vlc_detail_action(ui, if item.is_completed { "check-active" } else { "check-selected" }, label, item.is_completed) } else { crate::icons::round_trakt_action(
                                    ui,
                                    label,
                                    item.is_completed,
                                    pal.accent,
                                    pal.accent_on_fill,
                                ) })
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
                                if (if vlc_header { vlc_detail_action(ui, if is_fav { "favorite-active" } else { "favorite" }, "Favorite", is_fav) } else { crate::icons::love_button(ui, is_fav, colors::TEXT) }).clicked() {
                                    action = ShellAction::ToggleFavourite(fav_fp.to_string());
                                }
                            }
                            detail_menu(ui, &item.primary_fingerprint, None, &mut state.selected_media_info, &mut action);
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
                if crate::view_models::needs_episode_mapping(ep) { continue; }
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
                let slot = local_by_se.entry((s_num, e_num)).or_insert_with(|| ep.clone());
                if slot.file_path.trim().is_empty() { slot.is_missing = true; }
                if slot.is_missing && !ep.is_missing && !ep.file_path.trim().is_empty() {
                    *slot = ep.clone();
                }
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

            let season_label = |n:u32| if n == 0 { "Specials".into() } else { format!("Season {n}") };
            let row_width = avail_w.min(ui.clip_rect().right() - ui.next_widget_position().x);
            ui.allocate_ui_with_layout(Vec2::new(row_width,34.), Layout::left_to_right(Align::Center), |ui| {
                ui.set_max_width(row_width);
                ui.spacing_mut().item_spacing.x = 4.;
                let label = season_label(active_season);
                let multi = seasons_present.len() > 1;
                if multi {
                    let labels: Vec<_> = seasons_present.iter().copied().map(season_label).collect();
                    let choices: Vec<_> = labels.iter().map(String::as_str).collect();
                    let id = ui.make_persistent_id(("series_season", &item.series_key));
                    let picked = if vlc_header {
                        use crate::skins::vlc::components::{dropdown, DropdownItem};
                        let tk = crate::skins::vlc::palette(ui).tokens;
                        let options: Vec<_> = choices.iter().map(|s| DropdownItem::text(s)).collect();
                        let mut index = seasons_present.iter().position(|n| *n == active_season).unwrap_or(0);
                        let above = ui.next_widget_position().y > ui.ctx().content_rect().center().y;
                        dropdown(ui, &tk, id, 150., &options, &mut index, above, false).then_some(index)
                    } else {
                        crate::cnx_kit::cnx_select(ui, id, 150., 34., &label, &choices, false)
                    };
                    if let Some(i) = picked {
                        state.selected_series_season=Some(seasons_present[i]);
                        state.tmdb_attempted_at.remove(&item.series_key);
                    }
                } else {
                    ui.label(RichText::new(label).size(17.).color(colors::TEXT));
                }
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    for (mode,icon,label) in [(true,"view-grid","Tiles"),(false,"view-list","List")] {
                        let selected=tiles==mode;
                        let accent=if netflix {Color32::from_rgb(211,14,32)} else {colors::ACCENT};
                        let fill=if selected {accent} else {colors::BTN};
                        let icon_col=if selected && netflix {Color32::WHITE} else if selected {colors::ACCENT_TEXT} else {colors::TEXT};
                        let (r,resp)=ui.allocate_exact_size(Vec2::new(34.,30.),Sense::click());
                        if vlc_header {
                            paint_detail_action(ui, r, if mode { "grid" } else { "list" }, selected, resp.hovered());
                        } else {
                        ui.painter().rect_filled(r,8,fill);
                        crate::icons::paint_asset(ui.painter(),Rect::from_center_size(r.center(),Vec2::splat(18.)),icon,icon_col);
                        }
                        let resp=resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button,true,selected,label));
                        if resp.clicked() {tiles=mode;}
                    }
                });
            });
            ui.ctx().data_mut(|d| d.insert_temp(key, tiles));
            ui.add_space(10.);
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
            let max_ep = tmdb_season_cnt.max(local_max_ep);
            if tiles {
                let gap = crate::skin_layout::for_skin(&state.settings.skin_id).media.episode_gap;
                let avail_w = ui.available_width().max(220.0);
                let target_w = 248.0_f32;
                let cols = (((avail_w + gap) / (target_w + gap)).round() as usize).clamp(1, 8);
                let width = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(160.0);
                let thumb_h = (width * 0.5625).round();
                let range = if netflix {
                    crate::showcase::lane_range_with_edges(ui,ui.scope_id().with(("episodes",&item.series_key,active_season)),max_ep as usize,cols,thumb_h,state.settings.skin_id=="vlc")
                } else { 0..max_ep as usize };
                let (opacity, offset) = crate::ui_helpers::arke_cue_transition(
                    ui, ui.scope_id().with(("episode_page", &item.series_key)),
                    (active_season, range.start, tiles), state.settings_reduce_motion || !vlc_header,
                );
                for start in (range.start..range.end).step_by(cols) {
                ui.horizontal_top(|ui| {
                    ui.multiply_opacity(opacity);
                    ui.spacing_mut().item_spacing.x=gap;
                    for idx in start..range.end.min(start+cols) {
                        let n=idx as u32+1;
                            let ep=local_by_se.get(&(active_season,n)).filter(|e| !e.is_missing);
                            let detail=tmdb_info.as_ref().and_then(|i|i.episode_details.get(&(active_season,n)));
                        let future = ep.is_none() && detail.is_some_and(|d| is_air_date_future(&d.air_date));
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            let disabled = future || (netflix && ep.is_none());
                            let sense = if disabled { Sense::hover() } else { Sense::click() };
                            let (surface,resp) = ui.allocate_exact_size(Vec2::new(width,thumb_h+44.),sense);
                            let r = Rect::from_min_size(surface.min + Vec2::new(0., offset), Vec2::new(width,thumb_h));
                            if !disabled && resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                            let progress=ep.and_then(|e|positions.get(&e.fingerprint));
                            let watched=progress.is_some_and(|p|p.completed);
                            let in_progress=progress.is_some_and(|p|!p.completed && p.position_secs>0.);
                            let rad=CornerRadius::same(10);
                            if !netflix {
                                ui.painter().rect_filled(surface,12,ui.visuals().faint_bg_color);
                            }
                            ui.painter().rect_filled(r,rad,colors::BTN);
                                if ui.is_rect_visible(r) {
                                    let path=still(ui,detail.and_then(|d|d.still_path.as_deref()))
                                        .or_else(||ep.and_then(|e|thumbnail_path(&e.fingerprint)))
                                        .or_else(||tmdb_info.as_ref()?.backdrop_path.clone());
                                    if let Some(t)=path.as_ref().and_then(|p|textures.get_or_request(ui.ctx(),&p.to_string_lossy(),Some(p))) {
                                        if resp.clicked() { crate::motion::origin(ui.ctx(), r, Some(t)); }
                                        paint_cover_image(ui,t,crate::motion::reveal(ui,r),rad);
                                    } else if !disabled {
                                        ui.painter().text(r.center(),Align2::CENTER_CENTER,format!("Episode {n}"),FontId::proportional(15.),colors::TEXT);
                                    }
                                }
                                if disabled {
                                    ui.painter().rect_filled(r, rad, Color32::from_black_alpha(148));
                                    let lbl = if future { "Unaired" } else { "Unavailable" };
                                    let badge = Rect::from_center_size(r.center(), Vec2::new(98., 28.));
                                    ui.painter().rect_filled(badge, 4, Color32::from_black_alpha(160));
                                    crate::design_tokens::paint_dashed_border(
                                        ui.painter(),
                                        badge,
                                        4.,
                                        3.,
                                        Stroke::new(1., Color32::from_white_alpha(90)),
                                    );
                                    ui.painter().text(
                                        badge.center(),
                                        Align2::CENTER_CENTER,
                                        lbl,
                                        FontId::proportional(13.),
                                        Color32::WHITE,
                                    );
                                }
                                let minutes=detail.and_then(|d|d.runtime_mins).unwrap_or_else(||ep.map_or(0,|e|(e.duration/60.).round() as u32));
                                if netflix && minutes > 0 {
                                    let dur = format!("{minutes}m");
                                    let font = FontId::proportional(10.5);
                                    let tw = ui.painter().layout_no_wrap(dur.clone(), font.clone(), Color32::WHITE).size().x;
                                    let pill = Rect::from_min_size(egui::pos2(r.left()+8., r.bottom()-24.), Vec2::new(tw+12., 18.));
                                    ui.painter().rect_filled(pill, CornerRadius::same(5), Color32::from_black_alpha(180));
                                    ui.painter().text(pill.center(), Align2::CENTER_CENTER, dur, font, Color32::WHITE);
                                }
                                if netflix && in_progress {
                                    if let Some(p) = progress {
                                        let dur_s = p.duration_secs.max(1.0);
                                        let frac = (p.position_secs / dur_s).clamp(0.02, 1.0) as f32;
                                        let bar = Rect::from_min_size(egui::pos2(r.left(), r.bottom()-3.), Vec2::new(r.width(), 3.));
                                        ui.painter().rect_filled(bar, CornerRadius::ZERO, Color32::from_white_alpha(45));
                                        let fill = Rect::from_min_size(bar.min, Vec2::new(r.width()*frac, 3.));
                                        ui.painter().rect_filled(fill, CornerRadius::ZERO, ui.visuals().selection.bg_fill);
                                    }
                                }
                            if let Some(e)=ep.filter(|_|netflix) {
                                    crate::showcase::tile(
                                        ui,
                                        state,
                                        crate::showcase::Entry::new(
                                            e,
                                            Some(&item.series_key),
                                            &item.title,
                                            progress.filter(|p|!p.completed).map_or(0.,|p|p.position_secs),
                                        ),
                                        r,
                                        &resp,
                                    );
                                }
                            let vlc_skin = state.settings.skin_id == "vlc";
                            if !vlc_skin && !disabled && (resp.hovered() || (netflix && in_progress)) {
                                let ring_col = if resp.hovered() {
                                    ui.visuals().selection.bg_fill
                                } else {
                                    ui.visuals().selection.bg_fill.gamma_multiply(0.85)
                                };
                                ui.painter().rect_stroke(r,rad,Stroke::new(if netflix {2.0} else {1.0},ring_col),StrokeKind::Inside);
                            } else if netflix {
                                ui.painter().rect_stroke(r,rad,Stroke::new(1.0,Color32::from_white_alpha(20)),StrokeKind::Inside);
                            }
                            if let Some(e) = ep.filter(|_| crate::more::oled(ui.ctx())) {
                                let add = Rect::from_center_size(r.right_top()+egui::vec2(-22.,22.), Vec2::splat(34.));
                                let hit = ui.interact(add, resp.id.with("enqueue"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                                ui.painter().circle_filled(add.center(), 17., Color32::from_black_alpha(210));
                                crate::icons::paint_asset(ui.painter(), add.shrink(7.), "queue", Color32::WHITE);
                                if crate::more::action_tip(hit, "Add to queue").clicked() {
                                    action = ShellAction::EnqueueMedia(vec![e.file_path.clone().into()]);
                                }
                            }
                                if resp.clicked() && !(vlc_skin && ui.data(|d|d.get_temp::<bool>(egui::Id::unique("vlc_episode_arrow")).unwrap_or(false))) {
                                    if let Some(e)=ep {action=ShellAction::PlayMedia(e.file_path.clone().into());}
                                    else {action=ShellAction::LocateEpisodeFile{series_key:item.series_key.clone(),season:active_season,episode:n};}
                                }
                                if let Some(e)=ep {attach_media_context_menu(&resp,&e.file_path,&e.fingerprint,&mut state.selected_media_info,&mut action);}
                            let name=detail.map(|d|d.title.clone()).filter(|t|!t.is_empty()).unwrap_or_else(||format!("Episode {n}"));
                            let sub = if netflix {
                                format!("S{active_season} · E{n}")
                            } else {
                                let runtime=if minutes>0 {format!(" · {minutes}m")}else{String::new()};
                                let status=if future {"Unaired"} else if disabled {"Unavailable"} else if ep.is_none() {"Locate file"} else if watched {"Watched"}else{crate::tr("Play")};
                                format!("S{active_season:02}E{n:02}{runtime} · {status}")
                            };
                            let title_col = if !vlc_skin && netflix && (resp.hovered() || in_progress) {
                                ui.visuals().selection.bg_fill
                            } else {
                                ui.visuals().strong_text_color()
                            };
                            let origin = r.left_bottom()+Vec2::new(if netflix {2.} else {10.},13.);
                            let max_text_w = if netflix && watched { width - 22. } else { width - if netflix {4.} else {20.} };
                            for (offset,text,size,color) in [
                                (0.,name,13.,title_col),
                                (18.,sub,11.5,Color32::from_rgb(156,156,166))
                            ] {
                                let font = FontId::proportional(size);
                                let label = truncate_text(ui,&text,font.clone(),max_text_w);
                                ui.painter().text(origin+Vec2::new(0.,offset),Align2::LEFT_CENTER,label,font,color);
                            }
                            if netflix && watched {
                                ui.painter().text(
                                    egui::pos2(r.right()-4., origin.y+8.),
                                    Align2::RIGHT_CENTER,
                                    "✓",
                                    FontId::proportional(13.),
                                    Color32::from_rgb(175,180,190),
                                );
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

            let (opacity, offset) = crate::ui_helpers::arke_cue_transition(
                ui, ui.scope_id().with(("episode_page", &item.series_key)),
                (active_season, 0usize, tiles), state.settings_reduce_motion || !vlc_header,
            );
            ui.add_space(offset);
            ui.multiply_opacity(opacity);
            let missing_label = if netflix { "UNAVAILABLE" } else { "MISSING" };
            section_label(ui, &format!("{available_cnt} AVAILABLE · {missing_cnt} {missing_label}"));
            ui.add_space(10.0);

            for ep_num in 1..=max_ep {
                let local = local_by_se.get(&(active_season, ep_num));
                let ep_detail = tmdb_info
                    .as_ref()
                    .and_then(|i| i.episode_details.get(&(active_season, ep_num)));
                let air_date_str = ep_detail
                    .map(|d| d.air_date.as_str())
                    .filter(|s| !s.trim().is_empty());
                let is_unaired = !local.is_some_and(|m| !m.is_missing) && air_date_str.is_some_and(is_air_date_future);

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

                let ep_rating = state.episode_display_rating(tmdb_info.as_ref(), active_season, ep_num);

                let progress_ratio = local.and_then(|m| {
                    positions.get(&m.fingerprint).and_then(|p| {
                        let d = m.duration.max(p.duration_secs).max(1.0);
                        (!p.completed && p.position_secs > 5.0).then_some((p.position_secs / d) as f32)
                    })
                });

                let image = if vlc_header && ui.available_width() >= 540. && ui.cursor().top() < ui.clip_rect().bottom() + 120. {
                    let path = still(ui, ep_detail.and_then(|d| d.still_path.as_deref()))
                        .or_else(|| thumbnail_path(&local?.fingerprint))
                        .or_else(|| tmdb_info.as_ref()?.backdrop_path.clone());
                    path.and_then(|p| textures.get_or_request(ui.ctx(), &p.to_string_lossy(), Some(&p)).cloned())
                } else { None };
                let row_data = EpisodeRowData {
                    image: image.as_ref(),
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
                    unavailable: netflix && !local.is_some_and(|m| !m.is_missing),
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
    fn thumbnail_jobs_track_overlapping_batches_and_failure() {
        use super::{ThumbnailJob, THUMB_INDEX};
        let fp = "test-overlapping-thumbnail-jobs";
        let first = ThumbnailJob::new(fp);
        let second = ThumbnailJob::new(fp);
        drop(first);
        assert_eq!(THUMB_INDEX.read().jobs.get(fp), Some(&1));
        drop(second);
        assert!(!THUMB_INDEX.read().jobs.contains_key(fp));
    }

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
            let mut heading = None;
            let mut season = None;
            let mut view_modes = Vec::new();
            for shape in out.shapes {
                match &shape.shape {
                    egui::Shape::Text(t) => match t.galley.text() {
                        "← All series" => assert!(back.replace(t.pos).is_none()),
                        name if name == title => heading = Some(t.pos),
                        "Season 1" => season = Some(egui::pos2(t.pos.x, t.pos.y + t.galley.size().y * 0.5)),
                        "Resume S1 E7" => {
                            assert!(t.pos.x + t.galley.size().x <= width, "{title} {width} {:?} {}", t.pos, t.galley.text());
                            actions.push(t.pos.y);
                        }
                        "0 watched" => assert_eq!(t.galley.rows.len(), 1),
                        _ => {}
                    },
                    egui::Shape::Rect(r) if (r.rect.width() - 34.).abs() < 0.5 && (r.rect.height() - 30.).abs() < 0.5 => {
                        view_modes.push(r.rect.center());
                    }
                    _ => {}
                }
            }
            let back = back.expect("missing series navigation");
            assert!(back.y < 80., "{title} {width}: {back:?}");
            if width < 660. {
                assert!(back.x < 100.);
            } else {
                let heading = heading.expect("series title");
                assert!((back.x - heading.x).abs() < 5. && back.y < heading.y,
                    "{title} {width}: {back:?} {heading:?}");
            }
            state.selected_series = Some(cards[0].series_key.clone());
            state.selected_series_season = Some(1);
            for pressed in [true, false] {
                let pos = back + egui::vec2(20., 7.);
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width,1100.))),
                    events: vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                    }], ..Default::default()
                };
                input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
                let mut out = ctx.run_ui(input, |ui| {
                    super::render_series_detail_page(ui, &cards[0], &mut state, &positions, &mut textures);
                });
                out.textures_delta.clear();
            }
            assert!(state.selected_series.is_none() && state.selected_series_season.is_none(), "back click at {width}");
            assert_eq!(view_modes.len(), 2, "{width} {season:?} {view_modes:?}");
            let season = season.expect("season heading");
            assert!(view_modes.iter().all(|p| p.x > season.x && p.x < width && (p.y-season.y).abs() < 8.),
                "{title} {width}: {back:?} {view_modes:?}");
            assert_eq!(actions.len(), 1, "width {width}");
        }
        }
    }

    #[test]
    fn headless_library_grid_renders_with_and_without_years() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = crate::shell_state::ShellState::new();
        state.settings.skin_id = "amber-dark".into();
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
            egui::CentralPanel::default().show(ui, |ui| {
                super::render_library(ui, &mut state, &items, &positions, &tokens, &mut textures);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn favourites_show_saved_items_without_library_search() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = crate::shell_state::ShellState::new();
        state.selected_nav = crate::shell_state::NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Favourites;
        state.settings.skin_id = "netflix".into();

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

        for count in 0..=1 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let mut action = super::ShellAction::None;
                assert_eq!(super::render_favourites_view(
                    ui,
                    &items,
                    &positions,
                    20.,
                    &mut state,
                    (&tokens, &mut textures),
                    &mut action,
                ), count);
            });
            assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "Show all library" || t.galley.text() == "Browse Library")));
            out.textures_delta.clear();
            state.favourites.insert("fp_m1".into());
        }
    }

    #[test]
    fn netflix_library_tab_selection_persists_with_movies_present() {
        use egui::{vec2, Event, PointerButton, RawInput, Rect};
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = crate::shell_state::ShellState::new();
        state.selected_nav = crate::shell_state::NavItem::Library;
        state.library_subview = crate::shell_state::LibrarySubView::Category;
        state.settings.skin_id = "netflix".into();
        let tokens = crate::shell_tokens::ShellTokens::from_accent_and_mode("orchid", "dark", false);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let positions = std::collections::HashMap::new();
        let now = chrono::Utc::now();
        let items = vec![
            valor_core::models::MediaItem {
                peer_metadata: None,
                id: "m1".into(),
                file_path: "F:/Movies/TestMovie.2024.1080p.mkv".into(),
                title: "Test Movie (2024)".into(),
                size_bytes: 2_000_000_000,
                duration: 6000.0,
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
            },
            valor_core::models::MediaItem {
                peer_metadata: None,
                id: "s1".into(),
                file_path: "F:/Shows/Our.Sticky.Love.S01E01.mkv".into(),
                title: "Our Sticky Love".into(),
                size_bytes: 1_000_000_000,
                duration: 3600.0,
                width: Some(1920),
                height: Some(1080),
                video_codec: None,
                audio_codec: None,
                is_hdr: false,
                fingerprint: "fp_s1".into(),
                series_id: Some("Our Sticky Love".into()),
                season_number: Some(1),
                episode_number: Some(1),
                is_missing: false,
                created_at: now,
                updated_at: now,
            },
        ];
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 760.));
        let mut frame = |state: &mut crate::shell_state::ShellState, events| {
            let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                super::render_library(ui, state, &items, &positions, &tokens, &mut textures);
            });
            out.textures_delta.clear();
            out.shapes
        };
        let shapes = frame(&mut state, vec![]);
        assert_eq!(state.library_tab, crate::view_models::LibraryTab::Movies);
        let shows_pos = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Shows" => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        }).expect("Shows tab label should render");
        frame(&mut state, vec![
            Event::PointerMoved(shows_pos),
            Event::PointerButton { pos: shows_pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() },
        ]);
        frame(&mut state, vec![
            Event::PointerMoved(shows_pos),
            Event::PointerButton { pos: shows_pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() },
        ]);
        assert_eq!(state.library_tab, crate::view_models::LibraryTab::Series);
        assert!(state.library_tab_user_picked);
        frame(&mut state, vec![]);
        frame(&mut state, vec![]);
        assert_eq!(state.library_tab, crate::view_models::LibraryTab::Series);
    }
}

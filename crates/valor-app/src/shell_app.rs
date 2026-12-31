//! Runs the library shell while the playback implementation is being replaced.

mod arrivals;
mod persistence;
mod file_ops;
mod permissions;
mod presence;
mod integrations;
mod segments;
mod network_titles;
mod trakt_watch;
mod network;
mod torrent_ui;
mod mounts;
pub(crate) mod offline;
mod clipboard;
mod stream_ui;
mod updates;
mod episode_mapping;
mod music;
mod track_popup;
#[cfg(target_os = "macos")]
mod playback_priority;
mod detached;
#[cfg(target_os = "macos")]
mod wallpaper;
mod remote;
#[cfg(target_os = "macos")]
mod lastfm;
#[cfg(target_os = "macos")]
mod audio_focus;

/// Used by the native screenshot example without opening the user's database.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn render_vlc_music_sample(ui:&mut egui::Ui, state:&mut valor_ui::shell_state::ShellState,items:&[MediaItem]){
    ui.data_mut(|d|d.insert_temp(egui::Id::unique("vlc_music_skin"),true));
    music::Music::default().library(ui,items,state,&IconRegistry::new(),&ShellTokens::from_skin_id("vlc"),false);
}
mod sound;
mod file_preferences;
mod capture;
mod folder_open;
#[cfg(target_os = "macos")]
mod mac_window;
mod history_policy;
pub mod diagnostics;
mod lan;
mod episodes;

type ScanResult = (u64, Vec<crate::valor_share::ValorDiscoveryReplyWithAddr>,
    Vec<(std::net::Ipv4Addr, std::net::Ipv4Addr)>,Option<String>);

use eframe::egui;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::AtomicBool,
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};
use valor_core::path_utils::path_is_within;
use valor_core::{
    db::Database,
    models::{HistoryEntry, MediaItem, PlaybackPosition, WatchSession},
};
use valor_library::scanner::{scan_directory, ScanProgress};
use valor_player::{PlaybackState, PlayerCommand};
use valor_player::{PlayerEvent, PlayerService};
use valor_ui::player_ui::{CinemaZoom, PlayerUiState};
use valor_ui::view_models::LibraryTab;
use valor_ui::{
    icons::IconRegistry,
    shell::{ShellAction, ShellRenderer},
    shell_state::{FolderTreeNode, NavItem, ShellState},
    shell_tokens::ShellTokens,
};

fn take_media_drop(ctx: &egui::Context, playlist: bool) -> Vec<PathBuf> {
    ctx.input_mut(|i| {
        let mut paths = Vec::new();
        i.raw.dropped_files.retain(|file| {
            let path = file.path();
            if !valor_library::scanner::is_media_file(path) || !path.is_file() {
                return false;
            }
            if playlist && valor_core::path_utils::audio_mime(path).is_none() {
                return true;
            }
            paths.push(path.to_path_buf());
            false
        });
        paths
    })
}

#[test]
fn media_drop_handles_mixed_files_once_and_respects_playlist_editor() {
    #[derive(Debug)]
    struct File(PathBuf);
    impl egui::DroppedFile for File {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let files = ["notes.txt", "clip.mp4", "sound.flac", "movie.mkv"].map(|name| {
        let path = dir.path().join(name);
        std::fs::write(&path, []).unwrap();
        path
    });
    for playlist in [false, true] {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        for path in &files {
            input.dropped_files.push(Arc::new(File(path.clone())));
        }
        let mut output = ctx.run_ui(input, |ui| {
            let expected = if playlist { &files[2..3] } else { &files[1..] };
            assert_eq!(take_media_drop(ui.ctx(), playlist), expected);
            assert!(take_media_drop(ui.ctx(), playlist).is_empty());
            assert_eq!(
                ui.ctx().input(|i| i.raw.dropped_files.len()),
                if playlist { 2 } else { 0 }
            );
        });
        output.textures_delta.clear();
    }
}

enum ScanUiEvent {
    Mounted(PathBuf, String, Result<mounts::Mount,String>),
    Changed(PathBuf),
    Progress(PathBuf, ScanProgress),
    Finished(PathBuf, Result<ScanProgress, String>),
}

fn vlc_library_zoom(ctx: &egui::Context, current: u8) -> u8 {
    use egui::{Key, Modifiers};
    ctx.input_mut(|input| {
        for modifier in [Modifiers::COMMAND, Modifiers::CTRL] {
            if input.consume_key(modifier, Key::Plus) || input.consume_key(modifier, Key::Equals) {
                return current.saturating_add(10).min(150);
            }
            if input.consume_key(modifier, Key::Minus) {
                return current.saturating_sub(10).max(80);
            }
            if input.consume_key(modifier, Key::Num0) { return 100; }
        }
        current
    })
}

#[test]
fn vlc_library_zoom_persists_across_frames() {
    use egui::{Event, Key, Modifiers};
    let ctx = egui::Context::default();
    let mut scale = 100;
    for (key, expected) in [(Some(Key::Plus),110), (None,110), (Some(Key::Equals),120),
        (Some(Key::Minus),110), (Some(Key::Num0),100)] {
        let events = key.into_iter().map(|key| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL,
        }).collect();
        let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            scale = vlc_library_zoom(ui.ctx(), scale);
        });
        output.textures_delta.clear();
        assert_eq!(scale, expected);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingLeave {
    Back,
    Home,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileDialogKind {
    Disc,
    CaptureDevice,
    ConvertSave,
    Stream,
    EnqueueStream,
}

const MIN_APP_WIDTH: f32 = 960.0;
const MIN_APP_HEIGHT: f32 = 600.0;

fn pin_video_window(enabled: bool, fullscreen: bool) -> bool {
    enabled && !fullscreen
}

#[test]
fn always_on_top_applies_to_all_windowed_playback() {
    assert!(pin_video_window(true, false));
    assert!(!pin_video_window(false, false));
    assert!(!pin_video_window(true, true));
}


pub struct ValorShellApp {
    mounts: mounts::Mounts,
    download: Option<offline::Job>,
    db: Database,
    permissions: permissions::Runtime,
    state: ShellState,
    tokens: ShellTokens,
    icons: IconRegistry,
    items: Vec<MediaItem>,
    playback_item_lookup: Option<(PathBuf, Option<usize>)>,
    stats_refresh: Option<(u64, PathBuf, std::time::Instant)>,
    history: Vec<HistoryEntry>,
    sessions: Vec<WatchSession>,
    positions: HashMap<String, PlaybackPosition>,
    folders: Vec<PathBuf>,
    file_op: Option<file_ops::Dialog>,
    pending_remove: Option<PathBuf>,
    matcher: Option<TmdbPicker>,
    last_detail_request: Option<(String, std::time::Instant)>,
    detail_worker: std::sync::Arc<std::sync::atomic::AtomicBool>,
    last_token_setting: String,
    last_tmdb_enabled: bool,
    last_backfill: std::time::Instant,
    tmdb_in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    confirmed_series: std::collections::HashMap<String, u64>,
    music: music::Music,
    track_popup: track_popup::TrackPopup,
    player: PlayerService,
    playback_power: crate::power::PowerWakeLock,
    hero_preview: valor_player::HeroPreviewService,
    hero_preview_error: std::sync::Arc<parking_lot::Mutex<Option<String>>>,
    player_ui: PlayerUiState,
    sound: sound::SoundPreferences,
    file_preferences: Option<file_preferences::Active>,
    player_error: Option<String>,
    player_render_error: std::sync::Arc<parking_lot::Mutex<Option<String>>>,
    scan_tx: Sender<ScanUiEvent>,
    scan_rx: Receiver<ScanUiEvent>,
    scanning: HashMap<PathBuf, Arc<AtomicBool>>,
    watches: HashMap<PathBuf, Result<valor_library::watcher::RootWatch, std::time::Instant>>,
    pending_scans: HashSet<PathBuf>,
    textures: valor_ui::LruTextureCache,
    playback_started_at: chrono::DateTime<chrono::Utc>,
    last_scan_refresh: std::time::Instant,
    pending_thumbnail: Option<PathBuf>,
    is_fullscreen: bool,
    was_focused: bool,
    is_pip: bool,
    window_pinned: bool,
    quit_requested: bool,
    tray_icon: Option<tray_icon::TrayIcon>,
    first_window_frame: bool,
    folder_open: Option<folder_open::Pending>,
    diagnostic_log: diagnostics::Log,
    capture: capture::Capture,
    tray_retry_at: Option<std::time::Instant>,
    window_minimized: bool,
    remote: remote::Remote,
    #[cfg(target_os = "macos")]
    lastfm: lastfm::Client,
    #[cfg(target_os = "macos")]
    audio_focus: audio_focus::Monitor,
    focused_playback: Option<u64>,
    fitted_video: Option<u64>,
    decorations: bool,
    tray_show_id: Option<tray_icon::menu::MenuId>,
    tray_quit_id: Option<tray_icon::menu::MenuId>,
    opening_media: Option<String>,
    opening_since: std::time::Instant,
    opening_poster: Option<(std::time::Instant, std::path::PathBuf, Option<String>)>,
    opening_art: Option<String>,
    opening_token: u64,
    torrent: Arc<valor_cast::TorrentStreamer>,
    remote_name_tx: Sender<(String, Option<String>)>,
    remote_name_rx: Receiver<(String, Option<String>)>,
    remote_name_cache: HashMap<String, Option<String>>,
    /// In-memory map from `temporary-stream:<hash>` to its live URL for the
    /// current session only (never persisted to SQLite).
    remote_stream_urls: HashMap<String, String>,
    clipboard_check: Option<Receiver<clipboard::Result>>,
    clipboard_error: Option<&'static str>,
    /// Media name while a magnet is resolving (metadata + first pieces).
    resolving_magnet: Option<String>,
    progress_poll: Option<std::thread::JoinHandle<()>>,
    last_progress_poll: Option<std::time::Instant>,
    video_fade_done_token: u64,
    video_fade_started: Option<std::time::Instant>,
    resume_save_state: ResumeSaveState,
    preloaded_fp: Option<String>,
    hero_autoplay: valor_ui::hero_preview::HeroAutoplay,
    pre_pip_inner_size: Option<egui::Vec2>,
    pre_pip_position: Option<egui::Pos2>,
    pip_position: Option<egui::Pos2>,
    file_dialog: Option<(FileDialogKind, String)>,
    pending_leave_confirm: Option<PendingLeave>,
    confirm_quit: bool,
    network: network::Network,
    updates: updates::Updater,
    presence: presence::Presence,
    torrent_ui: torrent_ui::TorrentUi,
    stream_bar: Option<clipboard::StreamBar>,
    tmdb_tx: Sender<(String, bool, Option<valor_ui::shell_state::TmdbSeriesInfo>)>,
    tmdb_rx: Receiver<(String, bool, Option<valor_ui::shell_state::TmdbSeriesInfo>)>,
    tmdb_token: String,
    bookmark_sync_tx: Sender<BookmarkSyncResult>,
    bookmark_sync_rx: Receiver<BookmarkSyncResult>,
    telemetry_tx: Sender<(String, u64, Vec<String>, f32, valor_ui::shell_state::TmdbSeriesInfo)>,
    telemetry_rx: Receiver<(String, u64, Vec<String>, f32, valor_ui::shell_state::TmdbSeriesInfo)>,
    recs_tx: Sender<Vec<valor_ui::shell_state::TmdbRecommendation>>,
    recs_rx: Receiver<Vec<valor_ui::shell_state::TmdbRecommendation>>,
    server_tx: Sender<ServerWorkerMsg>,
    server_rx: Receiver<ServerWorkerMsg>,
    lan_scan_tx: Sender<ScanResult>,
    lan_scan_rx: Receiver<ScanResult>,
    last_telemetry_tick: std::time::Instant,
    track_retry_at: Option<std::time::Instant>,
    restored_tracks_token: u64,
    pending_track_restore: Option<(u64, Option<i64>, Option<i64>, std::time::Instant)>,
    last_saved_tracks: Option<(String, Option<i64>, Option<i64>)>,
    last_deleted_session: Option<Vec<WatchSession>>,
    trakt_tx: Sender<valor_ui::history::trakt::TraktSyncEvent>,
    trakt_rx: Receiver<valor_ui::history::trakt::TraktSyncEvent>,
    trakt_ratings_requested: bool,
    trakt_presence: trakt_watch::Presence,
    /// Integrations "Check connection" results from probe threads.
    api_check_tx: Sender<(String, u64, integrations::CheckResult)>,
    api_check_generation: std::collections::HashMap<String,u64>,
    api_check_rx: Receiver<(String, u64, integrations::CheckResult)>,
    cast: valor_cast::CastManager,
    valor_share: crate::valor_share::ValorShareManager,
    sync_tx: Sender<SyncWorkerMsg>,
    sync_rx: Receiver<SyncWorkerMsg>,
    last_sync_poll: std::time::Instant,
    companion_tick: Option<std::time::Instant>,
    tray_menu_events: Option<Receiver<tray_icon::menu::MenuEvent>>,
    tray_events: Option<Receiver<tray_icon::TrayIconEvent>>,
    ipc_rx: Option<Receiver<crate::ipc::IpcMessage>>,
    vlc_extract_path: Option<(PathBuf, bool, bool)>,
    vlc_extract_slot: Arc<parking_lot::Mutex<Option<(PathBuf, Vec<f32>, Vec<(f64, f64)>)>>>,
    lan: lan::Scheduler,
}

struct AppHeroPreviewSource<'a> {
    radius: f32,
    gate: &'a mut valor_ui::hero_preview::HeroAutoplay,
    bridge: valor_player::PreviewBridge,
    error: std::sync::Arc<parking_lot::Mutex<Option<String>>>,
    seen: bool,
    request: Option<(PathBuf, f64)>,
}

impl valor_ui::hero_preview::HeroPreviewSource for AppHeroPreviewSource<'_> {
    fn ready_for(&self, path: &std::path::Path) -> bool { self.bridge.ready_for(path) }

    fn preview(&mut self, ui: &egui::Ui, rect: egui::Rect, path: &std::path::Path, start: f64) -> Option<egui::Shape> {
        self.seen = true;
        if !self.gate.update(ui, rect, path) { return None; }
        self.request = Some((path.to_owned(), start));
        let bridge = self.bridge.clone();
        Some(video_surface(rect, self.error.clone(), None, self.radius, SurfaceFit::Original, None,
            move |fbo, w, h, _| bridge.render_frame(fbo, w, h)))
    }
}

// Inspect a narrow vertical strip of the rendered frame. Only remove matching,
// small black borders when both edges have a clear transition to picture.
fn vertical_padding(strip: &[u8], height: usize) -> Option<usize> {
    let stride = strip.len() / height;
    let edge = |rows: &mut dyn Iterator<Item = &[u8]>| {
        for (y, row) in rows.take(height / 25 + 1).enumerate() {
            let peak = row.as_chunks::<4>().0.iter().flat_map(|px| &px[..3]).copied().max()?;
            if peak > 12 { return (peak >= 20).then_some(y); }
        }
        None
    };
    let low = edge(&mut strip.chunks_exact(stride))?;
    let high = edge(&mut strip.chunks_exact(stride).rev())?;
    (low.abs_diff(high) <= 2).then_some(low.min(high))
}

#[test]
fn fullscreen_padding_requires_matching_black_edges() {
    let mut pixels = vec![0; 1440 * 4];
    pixels[28*4..1412*4].fill(80);
    assert_eq!(vertical_padding(&pixels, 1440), Some(28));
    pixels[..28*4].fill(80);
    assert_eq!(vertical_padding(&pixels, 1440), None);
    pixels.fill(80);
    assert_eq!(vertical_padding(&pixels, 1440), Some(0));
    pixels.fill(0);
    assert_eq!(vertical_padding(&pixels, 1440), None);
}

#[derive(Clone, Copy)]
enum SurfaceFit {
    Original,
    TrimHeight,
    Cinema { trim: f32, fill: f32, video: (i64, i64), transition_source: Option<egui::Vec2> },
}

fn player_transition(ctx: &egui::Context, id: &'static str, active: bool, reduced: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(egui::Id::unique(id), active,
        if reduced { 0. } else { 0.22 }, |t| t * t * (3. - 2. * t))
}

#[test]
fn player_motion_reverses_and_respects_reduced_motion() {
    let ctx = egui::Context::default();
    let mut time = 0.;
    let mut frame = |active, reduced| {
        time += 1. / 60.;
        let mut value = 0.;
        let mut output = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |_| {
            value = player_transition(&ctx, "test_motion", active, reduced);
        });
        output.textures_delta.clear();
        value
    };
    assert_eq!(frame(false, false), 0.);
    let mut progress = 0.;
    for _ in 0..6 {
        let next = frame(true, false);
        assert!(next > progress && next < 1.);
        progress = next;
    }
    let reversed = frame(false, false);
    assert!(reversed > 0. && reversed < progress);
    assert_eq!(frame(true, true), 1.);
    assert_eq!(frame(false, true), 0.);
}

// Framebuffer coordinates, with the origin at the bottom left.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PictureBounds(i32, i32, i32, i32);

impl PictureBounds {
    // Fall back to the video dimensions while the frame is too dark to sample.
    fn contained(w: i32, h: i32, vw: i64, vh: i64) -> Self {
        if vw <= 0 || vh <= 0 {
            return Self(0, 0, w, h);
        }
        let scale = (w as f64 / vw as f64).min(h as f64 / vh as f64);
        let width = ((vw as f64 * scale).round() as i32).max(1);
        let height = ((vh as f64 * scale).round() as i32).max(1);
        let x = (w - width) / 2;
        let y = (h - height) / 2;
        Self(x, y, x + width, y + height)
    }

    fn interpolate(self, target: Self, t: f32) -> Self {
        let mix = |a: i32, b: i32| (a as f32 + (b - a) as f32 * t).round() as i32;
        Self(mix(self.0, target.0), mix(self.1, target.1),
             mix(self.2, target.2), mix(self.3, target.3))
    }

    fn destination(self, w: i32, h: i32, fill: f32) -> Self {
        let Self(left, bottom, right, top) = self;
        let sx = w as f64 / (right - left) as f64;
        let sy = h as f64 / (top - bottom) as f64;
        let scale = sx.min(sy) + (sx - sy).abs() * f64::from(fill);
        let dx = ((w as f64 - (right - left) as f64 * scale) / 2.0).round() as i32;
        let dy = ((h as f64 - (top - bottom) as f64 * scale) / 2.0).round() as i32;
        Self(dx, dy, w - dx, h - dy)
    }
}

// Look for solid black bars, including borders encoded into the video.
// Reject dark frames where we cannot identify a clear picture edge.
fn picture_span(peaks: &[u8]) -> Option<(i32, i32)> {
    let edge = |peak: &u8| *peak > 6;
    let first = peaks.iter().position(edge)?;
    let last = peaks.iter().rposition(edge)?;
    if last + 1 - first < peaks.len() / 3 || !peaks.iter().any(|&v| v >= 20) {
        return None;
    }
    Some((first as i32, last as i32 + 1))
}

// A shadow at one edge must not crop the opposite side or veto the other axis.
fn picture_edges(x: &[u8], y: &[u8], fallback: PictureBounds) -> Option<PictureBounds> {
    let inset = |p: &[u8]| {
        let (start, end) = picture_span(p)?;
        let far = p.len() as i32 - end;
        ((start - far).abs() <= (p.len() as i32 / 50).max(4)).then_some(start.min(far))
    };
    let (horizontal, vertical) = (inset(x), inset(y));
    if horizontal.is_none() && vertical.is_none() { return None; }
    let l = horizontal.unwrap_or(fallback.0);
    let b = vertical.unwrap_or(fallback.1);
    Some(PictureBounds(l, b, x.len() as i32 - l, y.len() as i32 - b))
}

fn sample_picture(gl: &egui_glow::glow::Context, w: i32, h: i32, fallback: PictureBounds) -> Option<PictureBounds> {
    use egui_glow::glow::{self, HasContext};
    let mut strip = vec![0; 8 * w.max(h) as usize * 4];
    let mut sample = |width: i32, height: i32, vertical: bool| {
        let mut peaks = vec![0u8; if vertical { height } else { width } as usize];
        for i in 1..=3 {
            unsafe {
                gl.read_pixels((w - width) * i / 4, (h - height) * i / 4, width, height,
                    glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut strip)));
            }
            for (j, pixel) in strip[..(width * height * 4) as usize].as_chunks::<4>().0.iter().enumerate() {
                let n = if vertical { j / width as usize } else { j % width as usize };
                peaks[n] = peaks[n].max(pixel[0]).max(pixel[1]).max(pixel[2]);
            }
        }
        peaks
    };
    picture_edges(&sample(w, 8, false), &sample(8, h, true), fallback)
}

#[test]
fn ultrawide_fit_with_dark_right_edge_and_encoded_bars() {
    let mut x = vec![0; 3440];
    x[440..2700].fill(55);
    let mut y = vec![0; 1440];
    y[80..1360].fill(15);
    y[600] = 120;
    let frame = PictureBounds::contained(3440, 1440, 1920, 1080);
    let picture = picture_edges(&x, &y, frame).unwrap();
    assert_eq!(picture, PictureBounds(440, 80, 3000, 1360));
    assert_eq!(picture.destination(3440, 1440, 0.), PictureBounds(280, 0, 3160, 1440));
    assert_eq!(picture.destination(3440, 1440, 1.), PictureBounds(0, -140, 3440, 1580));
}

#[test]
fn cinema_zoom_preserves_picture_or_covers_viewport() {
    let picture = PictureBounds(69, 80, 2629, 1360);
    let fit = picture.destination(2940, 1440, 0.);
    assert_eq!(picture.interpolate(fit, 0.), picture);
    assert_eq!(picture.interpolate(fit, 1.), fit);
    assert_eq!(picture.destination(2940, 1440, 0.), PictureBounds(30, 0, 2910, 1440));
    assert_eq!(picture.destination(2940, 1440, 1.), PictureBounds(0, -15, 2940, 1455));
    let wide = PictureBounds::contained(1920, 1080, 2400, 1000);
    assert_eq!(wide, PictureBounds(0, 140, 1920, 940));
    assert_eq!(wide.destination(1920, 1080, 0.), PictureBounds(0, 140, 1920, 940));
    assert_eq!(wide.destination(1920, 1080, 1.), PictureBounds(-336, 0, 2256, 1080));
    assert_eq!(wide.destination(1920, 1080, 0.5), PictureBounds(-168, 70, 2088, 1010));
    assert_eq!(wide.destination(336, 189, 0.), PictureBounds(0, 25, 336, 164));
    assert_eq!(picture_span(&[0, 55, 60, 70, 0, 0]), Some((1, 4)));
    assert_eq!(picture_span(&[0; 16]), None);
}

// Fade only the video, leaving subtitles and controls responsive. A stalled
// renderer must never leave the picture permanently dimmed.
fn video_fade(transition: valor_player::VideoTransition, now: std::time::Instant) -> u8 {
    use valor_player::VideoTransition::*;
    let elapsed = |at| now.saturating_duration_since(at).as_secs_f32();
    let strength = match transition {
        Seeking(at) | AwaitingFrame(at) => {
            let t = elapsed(at);
            (0.35 + t / 0.09).min(1.) * (1. - (t - 0.35) / 0.14).clamp(0., 1.)
        }
        Presented(at) => (1. - elapsed(at) / 0.16).max(0.).powi(2),
    };
    (strength * 148.).round() as u8
}

#[test]
fn buffered_video_fade_releases_on_render_or_timeout() {
    use valor_player::VideoTransition::*;
    let start = std::time::Instant::now();
    let at = |ms| start + std::time::Duration::from_millis(ms);
    assert!(video_fade(Seeking(start), at(10)) < video_fade(Seeking(start), at(60)));
    assert_eq!(video_fade(AwaitingFrame(start), at(90)), video_fade(Presented(at(90)), at(90)));
    assert!(video_fade(Presented(at(90)), at(170)) < video_fade(Presented(at(90)), at(100)));
    assert_eq!(video_fade(Presented(at(90)), at(255)), 0);
    assert_eq!(video_fade(Seeking(start), at(500)), 0);
}

/// Render into a persistent GPU surface. If the video thread is busy seeking,
/// blit the last frame of this item instead of the freshly cleared window.
fn video_surface(
    rect: egui::Rect,
    callback_error: std::sync::Arc<parking_lot::Mutex<Option<String>>>,
    token: Option<u64>,
    radius: f32,
    fit: SurfaceFit,
    subtitle_ctx: Option<egui::Context>,
    render: impl Fn(i32, i32, i32, bool) -> Result<bool, String> + Send + Sync + 'static,
) -> egui::Shape {
        let video_callback = egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let (prev_fbo, prev_vp, prev_scissor_box, prev_scissor, prev_blend, prev_tex, prev_prog, prev_vao, depth, stencil) = unsafe {
                use egui_glow::glow::{self, HasContext};
                let fbo = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
                let mut vp = [0i32; 4];
                gl.get_parameter_i32_slice(glow::VIEWPORT, &mut vp);
                let mut sb = [0i32; 4];
                gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut sb);
                let sc = gl.is_enabled(glow::SCISSOR_TEST);
                let bl = gl.is_enabled(glow::BLEND);
                let tex = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
                let prog = gl.get_parameter_i32(glow::CURRENT_PROGRAM);
                let vao = gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING);
                (fbo, vp, sb, sc, bl, tex, prog, vao, gl.is_enabled(glow::DEPTH_TEST), gl.is_enabled(glow::STENCIL_TEST))
            };
            let fbo = painter
                .intermediate_fbo()
                .map(|fb| fb.0.get() as i32)
                .unwrap_or(prev_fbo);
            let viewport = info.viewport_in_pixels();
            let clip = info.clip_rect_in_pixels();
            let (out_w, out_h) = (viewport.width_px.max(1), viewport.height_px.max(1));
            // Keep the mpv framebuffer stable while the destination moves into the corner.
            let (w, h) = match fit {
                SurfaceFit::Cinema { transition_source: Some(size), .. } => (
                    (size.x * info.pixels_per_point).round().max(1.) as i32,
                    (size.y * info.pixels_per_point).round().max(1.) as i32,
                ),
                _ => (out_w, out_h),
            };

            // Render mpv into an offscreen FBO of size (w, h) and blit into `fbo`
            // at `viewport`, because mpv's OpenGL FBO renderer always draws at (0, 0, w, h)
            // and ignores the caller's scissor/viewport.
            struct VideoSurface {
                last_frame: Option<u64>,
                picture: Option<PictureBounds>,
                trimming: bool,
                attempts: u32,
                padding: Option<i32>,
                samples: u32,
                fbo: egui_glow::glow::NativeFramebuffer,
                rbo: egui_glow::glow::NativeRenderbuffer,
                w: i32,
                h: i32,
            }
            thread_local! {
                static SURFACES: std::cell::RefCell<[Option<VideoSurface>; 2]> =
                    const { std::cell::RefCell::new([None, None]) };
            }

            let index = usize::from(token.is_some());
            let surface = SURFACES.with(|cell| {
                use egui_glow::glow::{self, HasContext};
                let slot = &mut cell.borrow_mut()[index];
                let needs_new = match slot.as_ref() {
                    Some(existing) => existing.w != w || existing.h != h,
                    None => true,
                };
                if needs_new {
                    if let Some(old) = slot.take() {
                        #[cfg(target_os = "macos")]
                        if token.is_some() { wallpaper::clear(); }
                        unsafe {
                            gl.delete_framebuffer(old.fbo);
                            gl.delete_renderbuffer(old.rbo);
                        }
                    }
                    unsafe {
                        if let (Ok(new_fbo), Ok(new_rbo)) = (gl.create_framebuffer(), gl.create_renderbuffer()) {
                            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(new_fbo));
                            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(new_rbo));
                            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, w, h);
                            gl.framebuffer_renderbuffer(
                                glow::FRAMEBUFFER,
                                glow::COLOR_ATTACHMENT0,
                                glow::RENDERBUFFER,
                                Some(new_rbo),
                            );
                            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
                            gl.bind_framebuffer(glow::FRAMEBUFFER, std::num::NonZeroU32::new(fbo as u32).map(glow::NativeFramebuffer));
                            *slot = Some(VideoSurface { trimming: false, picture: None, attempts: 0, last_frame: None, padding: None, samples: 0, fbo: new_fbo, rbo: new_rbo, w, h });
                        }
                    }
                }
                slot.as_ref().map(|s| (s.fbo.0.get() as i32, token.is_some() && s.last_frame == token))
            });

            let Some((target_fbo, cached)) = surface else { return };
            unsafe {
                use egui_glow::glow::{self, HasContext};
                gl.disable(glow::BLEND);
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::DEPTH_TEST);
                gl.disable(glow::STENCIL_TEST);
                gl.viewport(0, 0, w, h);
            }
            let fresh = match render(target_fbo, w, h, cached) {
                Ok(fresh) => {
                    *callback_error.lock() = None;
                    fresh
                }
                Err(error) => {
                    let mut previous = callback_error.lock();
                    if previous.as_deref() != Some(error.as_str()) {
                        tracing::error!("Video render callback failed: {error}");
                        *previous = Some(error);
                    }
                    false
                }
            };
            if fresh {
                SURFACES.with(|cell| {
                    if let Some(s) = &mut cell.borrow_mut()[index] {
                        if s.last_frame != token {
                            s.picture = None;
                            s.attempts = 0;
                            s.padding = None;
                            s.samples = 0;
                        }
                        s.last_frame = token;
                    }
                });
            }
            if fresh || cached {
                #[cfg(target_os = "macos")]
                if let Some(token) = token {
                    wallpaper::remember(token, target_fbo, w, h);
                }
                let src_fbo = target_fbo;
                unsafe {
                    use egui_glow::glow::{self, HasContext};
                    gl.bind_framebuffer(
                        glow::READ_FRAMEBUFFER,
                        std::num::NonZeroU32::new(src_fbo as u32).map(glow::NativeFramebuffer),
                    );
                    gl.bind_framebuffer(
                        glow::DRAW_FRAMEBUFFER,
                        std::num::NonZeroU32::new(fbo as u32).map(glow::NativeFramebuffer),
                    );
                    let padding = if matches!(fit, SurfaceFit::TrimHeight) && w > h && h >= 100 {
                        SURFACES.with(|cell| {
                            let mut surfaces = cell.borrow_mut();
                            let s = surfaces[index].as_mut().unwrap();
                            if fresh && s.padding.is_none() && s.samples < 180 {
                                // Bound GPU readbacks during dark opening frames.
                                if s.samples % 15 == 0 {
                                    let mut strip = vec![0; 32 * h as usize * 4];
                                    gl.read_pixels(w / 2 - 16, 0, 32, h, glow::RGBA, glow::UNSIGNED_BYTE,
                                        glow::PixelPackData::Slice(Some(&mut strip)));
                                    s.padding = vertical_padding(&strip, h as usize).map(|n| n as i32);
                                }
                                s.samples += 1;
                            }
                            s.padding.unwrap_or(0)
                        })
                    } else { 0 };
                    gl.enable(glow::SCISSOR_TEST);
                    // Restrict the actual framebuffer copy, including partially scrolled previews.
                    let left = viewport.left_px;
                    let bottom = viewport.from_bottom_px;
                    let right = (left+out_w).min(clip.left_px+clip.width_px);
                    let top = (bottom+out_h).min(clip.from_bottom_px+clip.height_px);
                    gl.scissor(left.max(clip.left_px), bottom.max(clip.from_bottom_px),
                        (right-left.max(clip.left_px)).max(0), (top-bottom.max(clip.from_bottom_px)).max(0));
                    let radius = ((radius * info.pixels_per_point).round() as i32).min(w/2).min(h/2);
                    let copy = |x: i32, y: i32, end: i32| {
                        gl.blit_framebuffer(x,y,w-x,end,left+x,bottom+y,left+w-x,bottom+end,
                            glow::COLOR_BUFFER_BIT,glow::NEAREST);
                    };
                    let mut vertical = (padding, h - padding, 0, h);
                    if let SurfaceFit::Cinema { trim, fill, video: (vw, vh), .. } = fit {
                        let picture = SURFACES.with(|cell| {
                            let mut surfaces = cell.borrow_mut();
                            let s = surfaces[index].as_mut().unwrap();
                            // Recheck the displayed frame on every None → Fit, even when paused.
                            let entering = trim > 0. && !s.trimming;
                            s.trimming = trim > 0.;
                            if entering { s.attempts = 0; }
                            if s.trimming && w >= 32 && h >= 32 && (entering || (fresh && s.attempts < 180)) {
                                if s.attempts % 15 == 0 {
                                    let base = PictureBounds::contained(w, h, vw, vh);
                                    if let Some(frame) = sample_picture(gl, w, h, base) {
                                        s.picture = Some(frame);
                                        s.attempts = 180;
                                    }
                                }
                                s.attempts += 1;
                            }
                            s.picture
                        });
                        let bounds = picture.unwrap_or_else(|| PictureBounds::contained(w, h, vw, vh));
                        let PictureBounds(x, y, x2, y2) = bounds;
                        if (trim > 0. && bounds != PictureBounds(0, 0, w, h)) || (w, h) != (out_w, out_h) {
                            let original = if (w, h) == (out_w, out_h) {
                                bounds
                            } else {
                                let scale = (out_w as f32 / w as f32).min(out_h as f32 / h as f32);
                                let dx = (out_w as f32 - w as f32 * scale) * 0.5;
                                let dy = (out_h as f32 - h as f32 * scale) * 0.5;
                                let map = |v: i32, offset: f32| (offset + v as f32 * scale).round() as i32;
                                PictureBounds(map(x, dx), map(y, dy), map(x2, dx), map(y2, dy))
                            };
                            let PictureBounds(dx, dy, dx2, dy2) = original.interpolate(
                                bounds.destination(out_w, out_h, fill), trim);
                            vertical = (y, y2, dy, dy2);
                            if dx > 0 || dy > 0 {
                                gl.clear_buffer_f32_slice(glow::COLOR, 0, &[0., 0., 0., 1.]);
                            }
                            gl.blit_framebuffer(x, y, x2, y2, left+dx, bottom+dy, left+dx2, bottom+dy2,
                                glow::COLOR_BUFFER_BIT, glow::LINEAR);
                        } else {
                            copy(0, 0, h);
                        }
                    } else if padding > 0 {
                        let side = (w as f64 * padding as f64 / h as f64).round() as i32;
                        gl.blit_framebuffer(side, padding, w-side, h-padding, left, bottom, left+w, bottom+h,
                            glow::COLOR_BUFFER_BIT, glow::LINEAR);
                    } else {
                        copy(0,radius,h-radius);
                    }
                    if let (Some(ctx), Some(token)) = (&subtitle_ctx, token) {
                        let (src, end, dst, top) = vertical;
                        let scale = (end - src) as f32 / (top - dst).max(1) as f32;
                        let units = 720. / h as f32;
                        valor_ui::cnx_player::set_subtitle_transform(ctx, token,
                            (src as f32 - dst as f32 * scale) * units, scale, src as f32 * units);
                    }
                    // Adjacent scanlines with the same inset share a single blit.
                    let mut start = 0;
                    let mut inset = radius;
                    for row in 0..=radius {
                        let dy = (radius as f32-row as f32-0.5).max(0.);
                        let next = (radius as f32-((radius*radius) as f32-dy*dy).sqrt()).ceil() as i32;
                        if next != inset || row == radius {
                            if row > start {
                                copy(inset,start,row);
                                copy(inset,h-row,h-start);
                            }
                            start = row;
                            inset = next;
                        }
                    }
                    gl.bind_framebuffer(
                        glow::FRAMEBUFFER,
                        std::num::NonZeroU32::new(prev_fbo as u32).map(glow::NativeFramebuffer),
                    );
                }
            }
            unsafe {
                use egui_glow::glow::{self, HasContext};
                gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
                if depth { gl.enable(glow::DEPTH_TEST); } else { gl.disable(glow::DEPTH_TEST); }
                if stencil { gl.enable(glow::STENCIL_TEST); } else { gl.disable(glow::STENCIL_TEST); }
                gl.scissor(prev_scissor_box[0], prev_scissor_box[1], prev_scissor_box[2], prev_scissor_box[3]);
                if prev_scissor { gl.enable(glow::SCISSOR_TEST); } else { gl.disable(glow::SCISSOR_TEST); }
                if prev_blend { gl.enable(glow::BLEND); } else { gl.disable(glow::BLEND); }
                gl.active_texture(prev_tex as u32);
                gl.use_program(std::num::NonZeroU32::new(prev_prog as u32).map(glow::NativeProgram));
                gl.bind_vertex_array(std::num::NonZeroU32::new(prev_vao as u32).map(glow::NativeVertexArray));
            }
        });
        egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: std::sync::Arc::new(video_callback),
        })
}

enum SyncWorkerMsg {
    Joined {
        host_base_url: String,
        room: crate::valor_share::SyncPlayRoom,
    },
    StateUpdated(crate::valor_share::SyncPlayRoom),
    PollDone,
    InviteSent(String),
    Error(String),
}

enum ServerWorkerMsg {
    Manual { server_id: String, connect: bool, result: Result<Box<ServerWorkerMsg>, String> },
    Polled {
        id: String,
        base: String,
        session: Option<lan::Session>,
        result: Result<Box<ServerWorkerMsg>, String>,
    },
    Delta {
        server_id: String,
        items: Vec<valor_ui::shell_state::ServerMediaItem>,
        removed: Vec<String>,
    },
    Connected {
        server: valor_core::settings::MediaServerConfig,
        libs: Vec<valor_ui::shell_state::ServerLibraryItem>,
        first_lib_id: Option<String>,
        items: Vec<valor_ui::shell_state::ServerMediaItem>,
        // True when this came from Sync-all: don't clobber the flags or
        // jump the active server on every reply — only the last one
        // settles the UI. Keeps reload O(servers) instead of O(n^2).
        sync_all: bool,
    },
    LibraryItems {
        server_id: String,
        lib_id: String,
        items: Vec<valor_ui::shell_state::ServerMediaItem>,
    },
    /// Server detail (`GET /api/valor/detail/<fp>`) resolved: full probe
    /// (name/size/duration/year/TMDB/tracks/ladder). Applied to the
    /// cached remote item so playback and the quality popover use
    /// server truth instead of filename guesses.
    DetailReady {
        server_id: String,
        fingerprint: String,
        detail: serde_json::Value,
    },
    DetailReadyAndPlay {
        request: u64,
        server_id: String,
        fingerprint: String,
        detail: serde_json::Value,
        resume_secs: f64,
        fallback_url: String,
    },
    DetailFailed {
        request: u64,
        title: String,
        error: String,
    },
    Error { server_id: String, error: String },
}

struct BookmarkSyncResult {
    tmdb_id: Option<u64>,
    fingerprint: String,
    bookmarks: Vec<valor_core::models::Bookmark>,
    tmdb_rating: Option<f32>,
    tidb_synced: bool,
    tvdb_id: Option<u64>,
    no_outro: bool,
}

struct ResumeSaveState {
    last_key: Option<String>,
    last_saved_at: std::time::Instant,
    last_completed: bool,
}

impl Default for ResumeSaveState {
    fn default() -> Self {
        Self {
            last_key: None,
            last_saved_at: std::time::Instant::now() - std::time::Duration::from_secs(3600),
            last_completed: false,
        }
    }
}

impl ValorShellApp {
    fn disconnect_trakt(&mut self, rejected: bool) {
        self.reset_trakt_account();
        self.state.settings.trakt_access_token.clear();
        self.state.settings.trakt_refresh_token.clear();
        self.state.trakt_device_code = None;
        self.state.api_connection_status.remove("trakt");
        let message = if rejected {
            "Trakt rejected this session. Select Connect to sign in again."
        } else {
            "Disconnected from Trakt.tv."
        };
        self.state.notify("Trakt disconnected", message);
        self.state.trakt_status_msg = Some(message.to_owned());
        self.state.persist_settings();
        self.state.bump_data_revision();
    }

    fn start_api_check(&mut self, service_id: String, ctx: &egui::Context) {
        if !self.state.api_connection_checking.insert(service_id.clone()) {
            return;
        }
        let settings = &self.state.settings;
        let credential = match service_id.as_str() {
            "tmdb" => load_tmdb_token(&settings.tmdb_api_key),
            "omdb" => settings.omdb_api_key.clone(),
            "opensubtitles" => settings.opensubtitles_api_key.clone(),
            "trakt" => settings.trakt_access_token.clone(),
            _ => String::new(),
        };
        let revision = self.api_check_generation.entry(service_id.clone()).or_default();
        *revision = revision.wrapping_add(1);
        let generation = *revision;
        let tx = self.api_check_tx.clone();
        let id = service_id.clone();
        let ctx = ctx.clone();
        if std::thread::Builder::new()
            .name("valor-api-check".into())
            .spawn(move || {
                let status = integrations::check(&id, &credential);
                let _ = tx.send((id, generation, status));
                ctx.request_repaint();
            }).is_err()
        {
            self.state.api_connection_checking.remove(&service_id);
            self.state.api_connection_status.insert(service_id,
                valor_ui::shell::ApiConnectionStatus::Unreachable("Could not start check. Retry.".into()));
        }
    }

    pub fn new() -> Self {
        Self::with_player(PlayerService::spawn(None))
    }

    fn refresh_skin_layouts(state: &mut ShellState) {
        if !valor_ui::reload_skin_layouts() {
            state.notices.push((
                "error",
                "Could not load a skin override. Check global.json. The previous layout is still active.".into(),
                std::time::Instant::now(),
            ));
        }
    }

    fn with_player(player: PlayerService) -> Self {
        let db_path = directories::ProjectDirs::from("com", "valor", "Valor")
            .map(|dirs| dirs.data_dir().join("valor.db"))
            .unwrap_or_else(|| PathBuf::from("valor.db"));
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let (db, temporary_library) = match Database::open(&db_path) {
            Ok(db) => (db, false),
            Err(error) => {
                tracing::error!(%error, "Library unavailable, using temporary storage");
                (Database::in_memory().expect("open fallback database"), true)
            }
        };
        // Startup purge: drop DB rows for media whose folder was
        // removed, media under excluded subfolders, and anything
        // below the 5 MiB scan floor (rows indexed before the rule
        // existed). Runs before the first get_all_items.
        match db.purge_stale_items(valor_library::scanner::MIN_MEDIA_SIZE_BYTES) {
            Ok(0) => {}
            Ok(n) => tracing::info!("startup purge removed {n} stale media rows"),
            Err(e) => tracing::warn!("startup purge failed: {e}"),
        }
        valor_library::scanner::repair_misparsed_items(&db);
        let items = Self::load_library_items(&db).unwrap_or_else(|error| {
            tracing::error!(%error, "Could not load library");
            Vec::new()
        });
        let history = db.get_history(50).unwrap_or_default();
        let sessions = db.get_watch_sessions(i64::MAX as usize).unwrap_or_default();
        let positions = db.get_all_playback_positions().unwrap_or_default();
        let folder_records = db.get_folders().unwrap_or_default();
        let folders: Vec<PathBuf> = folder_records
            .iter()
            .map(|f| PathBuf::from(&f.path))
            .collect();
        let excluded_paths = folder_records
            .iter()
            .flat_map(|folder| db.get_excluded_paths(&folder.id).unwrap_or_default())
            .map(PathBuf::from)
            .collect();
        let (scan_tx, scan_rx) = mpsc::channel();
        let (tmdb_tx, tmdb_rx) = mpsc::channel();
        let (bookmark_sync_tx, bookmark_sync_rx) = mpsc::channel();
        let (telemetry_tx, telemetry_rx) = mpsc::channel();
        let (recs_tx, recs_rx) = mpsc::channel();
        let (server_tx, server_rx) = mpsc::channel();
        let (lan_scan_tx, lan_scan_rx) = mpsc::channel();
        let (remote_name_tx, remote_name_rx) = mpsc::channel();
        let mut state = ShellState::new();
        Self::refresh_skin_layouts(&mut state);
        #[cfg(target_os = "macos")]
        valor_player::service::install_proxy_auth(|endpoint, proxy| {
            use security_framework::passwords::get_generic_password;
            let bytes = zeroize::Zeroizing::new(get_generic_password("Valor HTTPS Proxy", endpoint)
                .map_err(|error| tracing::warn!(code = error.code(), "HTTPS proxy Keychain lookup failed")).ok()?);
            if bytes.len() > 4096 { return None; }
            let value = std::str::from_utf8(&bytes).ok()?;
            let (user, password) = value.split_once(':')?;
            if user.is_empty() || password.is_empty() || value.chars().any(char::is_control) { return None; }
            Some(proxy.basic_auth(user, password))
        });
        valor_player::disk_cache::configure_media_tls(&state.settings);
        if state.settings.vlc_load_addons {
            valor_ui::skins::vlc::languages::rescan();
        }
        state.history_ui.bookmarks = db.history_bookmarks().unwrap_or_default();
        if let Ok(Some(raw)) = db.get_kv("library-filter") {
            state.saved_filter = serde_json::from_str(&raw).unwrap_or_default();
            state.filter_choice = state.saved_filter.clone().unwrap_or_default();
        }
        let mut tmdb_token = load_tmdb_token(&state.settings.tmdb_api_key);
        state.tmdb_external_key = state.settings.tmdb_api_key.trim().is_empty() && !tmdb_token.is_empty();
        if !state.settings.tmdb_enabled { tmdb_token.clear(); }
        state.mount_sources = folder_records.iter().filter_map(|r| {
            Some((PathBuf::from(&r.path), r.folder_type.strip_prefix(mounts::PREFIX)?.to_owned()))
        }).collect();
        state.root_folders = folders.iter().cloned().map(FolderTreeNode::new).collect();
        state.excluded_paths = excluded_paths;
        state.folder_counts = db.folder_media_counts().unwrap_or_default();
        state.media_telemetry = db.get_all_media_telemetry().unwrap_or_default();
        let initial_episode_ratings = db.get_all_episode_ratings().unwrap_or_default();
        // Self-heal rows scanned before parser fixes (bare-season packs
        // etc.) and load manual TMDB matches so classification uses
        // ground truth from the first frame instead of filename guesses.
        db.prune_orphan_overrides();
        state.tmdb_overrides =
            db.get_all_metadata_overrides().unwrap_or_default();
        if let Ok(Some(cached_json)) = db.get_kv("cached_remote_items") {
            if let Ok(mut cached_items) =
                serde_json::from_str::<Vec<valor_ui::shell_state::ServerMediaItem>>(&cached_json)
            {
                for item in &mut cached_items { normalize_peer_kind(item); }
                state.all_remote_items = cached_items;
            }
        }
        let mut app = Self {
            mounts: Default::default(),
            download: None,
            permissions: Default::default(),
            music: music::Music::new(db.clone()),
            track_popup: Default::default(),
            lan: lan::Scheduler::new(db.clone()),
            db,
            state,
            tokens: ShellTokens::default(),
            icons: IconRegistry::new(),
            items,
            playback_item_lookup: None,
            stats_refresh: None,
            history,
            sessions,
            positions,
            folders,
            file_op: None,
            pending_remove: None,
            matcher: None,
            last_detail_request: None,
            detail_worker: Default::default(),
            last_token_setting: String::new(),
            last_tmdb_enabled: false,
            last_backfill: std::time::Instant::now(),
            tmdb_in_flight: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            confirmed_series: Default::default(),
            playback_power: Default::default(),
            player,
            hero_preview: valor_player::HeroPreviewService::spawn(),
            hero_preview_error: std::sync::Arc::new(parking_lot::Mutex::new(None)),
            player_ui: {
                let mut pui = PlayerUiState::default();
                pui.episode_ratings = initial_episode_ratings;
                pui
            },
            sound: Default::default(),
            file_preferences: None,
            player_error: None,
            player_render_error: std::sync::Arc::new(parking_lot::Mutex::new(None)),
            scan_tx,
            scan_rx,
            scanning: HashMap::new(),
            watches: HashMap::new(),
            pending_scans: HashSet::new(),
            textures: valor_ui::LruTextureCache::new(),
            playback_started_at: chrono::Utc::now(),
            last_scan_refresh: std::time::Instant::now(),
            pending_thumbnail: None,
            is_fullscreen: false,
            was_focused: true,
            is_pip: false,
            window_pinned: false,
            quit_requested: false,
            tray_icon: None,
            first_window_frame: true,
            folder_open: None,
            diagnostic_log: Default::default(),
            capture: capture::Capture::default(),
            tray_retry_at: None,
            window_minimized: false,
            remote: Default::default(),
            #[cfg(target_os = "macos")]
            lastfm: Default::default(),
            #[cfg(target_os = "macos")]
            audio_focus: Default::default(),
            focused_playback: None,
            fitted_video: None,
            decorations: cfg!(target_os = "macos"),
            tray_show_id: None,
            tray_quit_id: None,
            opening_media: None,
            opening_poster: None,
            opening_art: None,
            opening_since: std::time::Instant::now(),
            opening_token: 0,
            torrent: Arc::new(valor_cast::TorrentStreamer::new()),
            remote_name_tx,
            remote_name_rx,
            remote_name_cache: HashMap::new(),
            remote_stream_urls: HashMap::new(),
            clipboard_check: None,
            clipboard_error: None,
            resolving_magnet: None,
            progress_poll: None,
            last_progress_poll: None,
            video_fade_done_token: 0,
            video_fade_started: None,
            resume_save_state: ResumeSaveState::default(),
            preloaded_fp: None,
            hero_autoplay: Default::default(),
            pre_pip_inner_size: None,
            pre_pip_position: None,
            pip_position: None,
            file_dialog: None,
            pending_leave_confirm: None,
            confirm_quit: false,
            network: Default::default(),
            updates: Default::default(),
            presence: Default::default(),
            torrent_ui: Default::default(),
            stream_bar: None,
            tmdb_tx,
            tmdb_rx,
            tmdb_token,
            bookmark_sync_tx,
            bookmark_sync_rx,
            telemetry_tx,
            telemetry_rx,
            recs_tx,
            recs_rx,
            server_tx,
            server_rx,
            lan_scan_tx,
            lan_scan_rx,
            last_telemetry_tick: std::time::Instant::now(),
            track_retry_at: None,
            restored_tracks_token: 0,
            pending_track_restore: None,
            last_saved_tracks: None,
            last_deleted_session: None,
            trakt_tx: std::sync::mpsc::channel().0,
            trakt_rx: std::sync::mpsc::channel().1,
            trakt_ratings_requested: false,
            trakt_presence: Default::default(),
            api_check_tx: std::sync::mpsc::channel().0,
            api_check_generation: Default::default(),
            api_check_rx: std::sync::mpsc::channel().1,
            cast: valor_cast::CastManager::spawn(),
            valor_share: crate::valor_share::ValorShareManager::new(),
            sync_tx: std::sync::mpsc::channel().0,
            sync_rx: std::sync::mpsc::channel().1,
            last_sync_poll: std::time::Instant::now(),
            companion_tick: None,
            tray_events: None,
            tray_menu_events: None,
            ipc_rx: None,
            vlc_extract_path: None,
            vlc_extract_slot: Arc::new(parking_lot::Mutex::new(None)),
        };
        let (trakt_tx, trakt_rx) = std::sync::mpsc::channel();
        app.trakt_tx = trakt_tx;
        app.trakt_rx = trakt_rx;
        let (api_check_tx, api_check_rx) = std::sync::mpsc::channel();
        app.api_check_tx = api_check_tx;
        app.api_check_rx = api_check_rx;
        let (sync_tx, sync_rx) = std::sync::mpsc::channel();
        app.sync_tx = sync_tx;
        app.sync_rx = sync_rx;
        let _ = app.player.ensure_render_context();
        spawn_background_thumbnailer(&app.items, &app.state.excluded_paths, app.state.video_metadata.clone());
        // Network tiles are derived from sessions. Build them once, after restoring
        // metadata and live links, instead of parsing every session three times.
        let detail_keys: std::collections::HashSet<String> = app
            .items
            .iter()
            .map(|i| i.fingerprint.clone())
            .chain(
                app.sessions
                    .iter()
                    .map(|s| s.fingerprint.clone()),
            )
            .collect();
        for fp in detail_keys {
            if app.state.tmdb_library_details.contains_key(&fp) {
                continue;
            }
            let key = format!("tmdb-details/{fp}");
            if let Ok(Some(raw)) = app.db.get_kv(&key) {
                if let Ok(info) = serde_json::from_str(&raw) {
                    app.state.tmdb_library_details.insert(fp, info);
                }
            }
        }
        if temporary_library {
            app.state.notify("Library unavailable", "Changes will be lost when Valor closes".to_owned());
        }
        app.reload_playlists();
        app.restore_archives();
        app.restore_torrents();
        app.state.torrent_cache_bytes = app.torrent.cache_size_bytes();
        app.restore_link_stats();
        app.restore_live_temp_links();
        app.rebuild_network_tiles();
        app.sound.series_tracks.load(&app.db);
        let watched: std::collections::HashSet<_> = app.sessions.iter().map(|s|s.fingerprint.clone()).collect();
        for fp in watched {
            if let Ok(Some(raw))=app.db.get_kv(&format!("history-media/{fp}")) {
                if let Ok(saved)=serde_json::from_str(&raw) { app.state.history_metadata.insert(fp,saved); }
            } else { app.remember_history_media(&fp); }
        }
        app.link_library_episodes();
        app.state.discovered_media = arrivals::pending(&app.db, &app.items);
        app.last_tmdb_enabled = app.state.settings.tmdb_enabled;
        app.last_token_setting = app.state.settings.tmdb_api_key.clone();
        app.state.ensure_library_models(&app.items, &app.positions);
        let match_items: Vec<_> = if app.state.library_cache.active_items.is_empty() {
            app.state.network_tiles.values().cloned().chain(app.items.iter().cloned()).collect()
        } else {
            app.state.library_cache.active_items.iter().cloned().collect()
        };
        app.refresh_matches(match_items);
        app.player.set_network_cache(app.state.settings.network_cache);
        app.sound.restore(&app.player, &mut app.player_ui, &app.state.settings);
        app.apply_video_preferences();
        app
    }

    fn apply_video_preferences(&mut self) {
        let s = &self.state.settings;
        self.player.set_video_preferences(s.into());
        self.player_ui.sub_scale = f64::from(s.subtitle_scale_pct) / 100.;
        self.player_ui.sub_color.clone_from(&s.subtitle_color);
        self.player_ui.sub_box_bg = s.subtitle_backdrop != "transparent";
    }

    fn restore_live_temp_links(&mut self) {
        let now = chrono::Utc::now().timestamp();
        let mut map: HashMap<String, (String, Option<i64>)> = self
            .db
            .get_kv("live_temp_links_v1")
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let orig_len = map.len();
        map.retain(|_, (_, exp)| exp.is_none_or(|e| e > now));
        // Backfill unexpired temporary links already recorded in link_stats_v1
        // (e.g. links played before this update) so they stay resumable and
        // visible in Home / Movies / Shows until expiry.
        let mut backfilled = false;
        for stat in self.network.link_stats.values() {
            if !stat.fingerprint.starts_with("temporary-stream:") || map.contains_key(&stat.fingerprint) {
                continue;
            }
            if !stat.url.starts_with("http://")
                && !stat.url.starts_with("https://")
                && !stat.url.starts_with("rtsp://")
                && !stat.url.starts_with("rtmp://")
            {
                continue;
            }
            if stat.url.contains("/valor-zip/") || stat.url.contains("/valor-torrent/") {
                continue;
            }
            let exp = valor_ui::media_stats::inspect_url(&stat.url).expires_at_unix;
            if exp.is_some_and(|e| e <= now) {
                continue;
            }
            map.insert(stat.fingerprint.clone(), (stat.url.clone(), exp));
            backfilled = true;
        }
        for (fp, (url, _)) in &map {
            self.remote_stream_urls.insert(fp.clone(), url.clone());
        }
        self.state.live_temp_links = map;
        if backfilled || self.state.live_temp_links.len() != orig_len {
            Self::save_live_temp_links(&self.db, &mut self.state.live_temp_links, &mut self.remote_stream_urls);
        }
    }

    fn save_live_temp_links(
        db: &Database,
        links: &mut HashMap<String, (String, Option<i64>)>,
        urls: &mut HashMap<String, String>,
    ) {
        let now = chrono::Utc::now().timestamp();
        links
            .retain(|_, (_, exp)| exp.is_none_or(|e| e > now));
        urls
            .retain(|fp, _| !fp.starts_with("temporary-stream:") || links.contains_key(fp));
        if let Ok(json) = serde_json::to_string(links) {
            if let Err(error) = db.set_kv("live_temp_links_v1", &json) {
                tracing::warn!(%error, "Could not save temporary stream links");
            }
        }
    }

    pub fn new_with_launch(mut launch_paths: Vec<PathBuf>, ctx: egui::Context) -> Self {
        let mut app = Self::with_player(PlayerService::with_frame_notifications(move || ctx.request_repaint()));
        if launch_paths.is_empty() && app.state.root_folders.is_empty()
            && matches!(app.db.get_kv("quick-tour-v1"), Ok(None)) {
            app.state.tour.start();
        }
        app.permissions.hide_at_login=launch_paths.is_empty() && std::env::args_os().any(|arg|arg=="--login");
        app.music.eq = app.state.settings.music_eq;
        app.music.separate(&mut launch_paths,false);
        if launch_paths.is_empty() && app.music.playing() {
            app.state.selected_nav = NavItem::Music;
            app.state.selected_folder = None;
        } else if !launch_paths.is_empty() {
            let _ = app.player.send(PlayerCommand::Open {
                start_position_secs: app.resume_secs_for(&launch_paths[0]),
                paths: app.expand_single(launch_paths),
                start_index: 0,
                origin: valor_player::OpenOrigin::default(),
                server_started: false,
            });
        }
        app
    }

    pub fn attach_ipc_receiver(&mut self, rx: Receiver<crate::ipc::IpcMessage>, ctx: egui::Context) {
        let (tx, forwarded) = mpsc::channel();
        self.ipc_rx = Some(forwarded);
        let wake = ctx.clone();
        std::thread::spawn(move || {
            for message in rx {
                if tx.send(message).is_err() { break; }
                wake.request_repaint();
            }
        });
        let (menu_tx, menu_rx) = mpsc::channel();
        self.tray_menu_events = Some(menu_rx);
        let wake = ctx.clone();
        tray_icon::menu::MenuEvent::set_event_handler(Some(move |event| {
            let _ = menu_tx.send(event);
            wake.request_repaint();
        }));
        let (tray_tx, tray_rx) = mpsc::channel();
        self.tray_events = Some(tray_rx);
        tray_icon::TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = tray_tx.send(event);
            ctx.request_repaint();
        }));
    }

    /// Stop all foreground playback, previews, opening spinners, and UI overlays
    /// when closing the window or quitting, leaving only background scripts
    /// (folder watcher + share server) when hiding to the tray.
    fn stop_foreground_activities(&mut self, ctx: &egui::Context) {
        let snap = self.player.snapshot().read().clone();
        if let Some(path) = snap.path.as_deref().filter(|_| !matches!(snap.state, PlaybackState::Loading | PlaybackState::Error) && !snap.retry_in_progress) {
            self.save_playback_session(path, snap.position_secs, snap.duration_secs);
        }
        if snap.state != PlaybackState::Idle || snap.path.is_some() {
            let _ = self.player.send(PlayerCommand::Stop { token: snap.token });
        }
        self.music.stop();
        self.hero_preview.stop();
        self.hero_autoplay = Default::default();
        self.opening_media = None;
        self.pending_leave_confirm = None;
        self.opening_poster = None;
        self.opening_token = self.opening_token.wrapping_add(1);
        self.resolving_magnet = None;
        self.clipboard_check = None;
        self.clipboard_error = None;
        self.torrent_ui.pending = None;
        self.torrent_ui.pending_resume = None;
        self.player_error = None;
        *self.player_render_error.lock() = None;
        self.player_ui.audio_only = false;
        self.player_ui.remote_title = None;
        self.player_ui.remote_resolutions.clear();
        self.player_ui.series_data = None;
        self.player_ui.bookmark_fingerprint = None;
        self.exit_pip(ctx);
        if self.is_fullscreen || ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            self.is_fullscreen = false;
            self.player_ui.is_fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.stream_bar = None;
        self.file_dialog = None;
        self.matcher = None;
        let _ = self.music.dismiss_dialog();
        let _ = self.state.dismiss_overlay(ctx);
        egui::Popup::close_all(ctx);
    }

    fn server_running(&self) -> bool {
        self.state.settings.valor_share.enabled || self.valor_share.listen_url.is_some()
    }

    fn maybe_resolve_remote_name(&mut self, url: &str) {
        maybe_queue_remote_head(url, &mut self.remote_name_cache, &self.remote_name_tx);
    }

    /// The player stays on the window thread until eframe calls on_exit.
    fn request_quit(&mut self, ctx: &egui::Context) {
        if self.quit_requested {
            return;
        }
        self.quit_requested = true;
        self.stop_foreground_activities(ctx);
        self.valor_share.stop();
        self.watches.clear();
        self.tray_icon.take();
        self.tray_show_id = None;
        self.tray_quit_id = None;
        self.state.persist_settings();
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        ctx.request_repaint();
    }

    /// Show + focus the main window (tray Open, tray left-click, and
    /// forwarded activations all land here).
    fn show_main_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn set_window_pinned(&mut self, _ctx: &egui::Context, pinned: bool) {
        if _ctx.viewport_id() == detached::id() {
            let level = if pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            _ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            return;
        }
        if self.window_pinned != pinned {
            self.window_pinned = pinned;
            #[cfg(target_os = "macos")]
            {
                extern "C" {
                    fn valor_set_window_pinned(enabled: bool);
                }
                // AppKit runs on the UI thread. WindowLevel alone only affects the current Space.
                unsafe { valor_set_window_pinned(pinned) };
            }
            #[cfg(not(target_os = "macos"))]
            {
                let level = if pinned {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                };
                _ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            }
        }
    }

    fn exit_pip(&mut self, ctx: &egui::Context) {
        self.set_window_pinned(ctx, false);
        if !self.is_pip {
            return;
        }
        self.is_pip = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
        if let Some(pos) = self.pre_pip_position.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
            MIN_APP_WIDTH,
            MIN_APP_HEIGHT,
        )));
        let restore_size = self
            .pre_pip_inner_size
            .take()
            .unwrap_or(egui::vec2(1280.0, 720.0));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
            restore_size.x.max(MIN_APP_WIDTH),
            restore_size.y.max(MIN_APP_HEIGHT),
        )));
    }

    /// Unified entry point for anything the user throws at Valor:
    /// a local file, a direct http(s) media URL (including Jellyfin/
    /// Plex/Valor Share stream links), an HLS playlist, or a magnet.
    /// Direct sources open immediately (preflight-warm in the
    /// background, never blocking the UI thread); magnets resolve on a
    /// worker thread via librqbit before entry selection.
    /// Everything flows through the same resume + loading-overlay path
    /// as library playback, so behavior is identical everywhere.
    fn play_any_source(&mut self, input: &str) {
        let trimmed = input.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with("rtsp://") || trimmed.starts_with("rtmp://") || trimmed.contains('\n') {
            self.network.open(trimmed.to_owned());
            return;
        }
        use valor_cast::PlaySourceKind;
        match valor_cast::classify_source(trimmed) {
            PlaySourceKind::Magnet | PlaySourceKind::TorrentFile => {
                self.network.dismiss_preview();
                self.open_torrent_source(trimmed);
            }
            PlaySourceKind::DirectStream | PlaySourceKind::HlsPlaylist => {
                self.player_error = None;
                self.network.open(trimmed.to_owned());
            }
            PlaySourceKind::LocalFile => {
                let path = PathBuf::from(trimmed);
                if path.is_file() {
                    self.network.dismiss_preview();
                    self.start_playback(path);
                } else {
                    self.player_error = Some(format!(
                        "Couldn't find \"{}\". Check the path and try again.",
                        path.display()
                    ));
                }
            }
        }
    }

    fn open_single_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Media Files",
                &[
                    "mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "ts", "mts", "m2ts",
                ].into_iter().chain(valor_core::path_utils::AUDIO_EXTENSIONS.iter().copied()).collect::<Vec<_>>(),
            )
            .pick_file()
        {
            self.open_selection(vec![path]);
        }
    }

    fn open_selection(&mut self, paths: Vec<PathBuf>) {
        if paths.len() == 1 && !self.append_selection() && !self.append_music() {
            self.start_playback(paths.into_iter().next().unwrap());
        } else {
            self.open_media_paths(paths);
        }
    }

    fn open_multiple_files(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                "Media Files",
                &[
                    "mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "ts", "mts", "m2ts",
                ].into_iter().chain(valor_core::path_utils::AUDIO_EXTENSIONS.iter().copied()).collect::<Vec<_>>(),
            )
            .pick_files()
        {
            self.open_media_paths(paths);
        }
    }

    fn open_media_paths(&mut self, mut paths: Vec<PathBuf>) {
        let append = self.append_selection();
        self.music.separate(&mut paths, append || self.append_music());
        if append && !paths.is_empty() {
            let token = self.player.snapshot().read().token;
            if let Err(error) = self.player.send(PlayerCommand::Enqueue { token, paths }) {
                tracing::warn!(token, "Player rejected enqueue command");
                self.player_error = Some(error);
            }
            return;
        }
        if !paths.is_empty() {
            self.player_error = None;
            self.playback_started_at = chrono::Utc::now();
            self.begin_opening(
                paths[0]
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Media".to_string()),
            );
            if let Err(error) = self.player.send(PlayerCommand::Open {
                start_position_secs: self.resume_secs_for(&paths[0]),
                paths: self.expand_single(paths),
                start_index: 0,
                origin: valor_player::OpenOrigin::default(),
                server_started: false,
            }) {
                self.opening_media = None;
        self.pending_leave_confirm = None;
                self.player_error = Some(error);
            }
        }
    }

    fn leave_video(&mut self, ctx: &egui::Context, snapshot: &valor_player::PlayerSnapshot) {
        if let Some(mut prefs) = self.file_preferences.take() {
            prefs.flush(&self.db);
            sound::SoundPreferences::default().restore(&self.player, &mut self.player_ui, &self.state.settings);
            self.apply_video_preferences();
        }
        if self.player_ui.vlc_recording {
            if let Err(error) = self.capture.stop_clip(&self.player) {
                tracing::warn!(%error, "Could not finalize recording on player close");
            } else {
                self.player_ui.vlc_recording = false;
            }
        }
        let waiting = matches!(
            snapshot.state,
            PlaybackState::Loading | PlaybackState::Buffering | PlaybackState::Seeking | PlaybackState::Error
        );
        if self.state.settings.network_cache.retention_minutes == 0 {
            self.network.stream = None;
            self.network.refresh_availability(&mut self.state);
            self.network.stream_idle_since = None;
        } else if self.network.stream.is_some() {
            // Keep the local ZIP proxy and its in-RAM pages warm across Library
            // visits until `network_cache.retention_minutes` expires or another stream opens.
            if let Some(stream) = &self.network.stream {
                stream.pause_prefetch();
            }
            self.network.stream_idle_since = Some(std::time::Instant::now());
        }
        self.opening_media = None;
        self.pending_leave_confirm = None;
        self.opening_token = self.opening_token.wrapping_add(1);
        self.resolving_magnet = None;
        *self.player_render_error.lock() = None;
        self.player_ui.audio_only = false;
        self.exit_pip(ctx);
        if self.is_fullscreen || ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            self.is_fullscreen = false;
            self.player_ui.is_fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        if let Some(path) = snapshot.path.as_deref().filter(|_| !waiting) {
            self.save_playback_session(path, snapshot.position_secs, snapshot.duration_secs);
        }
        let _ = self.player.send(PlayerCommand::Stop {
            token: snapshot.token,
        });
        self.player_error = None;
    }

    fn handle_media_input(&mut self, ctx: &egui::Context) {
        let vlc = self.state.settings.skin_id == "vlc";
        if (vlc || self.state.settings.skin_id.eq_ignore_ascii_case("netflix"))
            && !ctx.egui_wants_keyboard_input()
            && (vlc || !self.state.search_focused)
            && self.file_dialog.is_none()
            && self.stream_bar.is_none() && !self.network.busy() && self.clipboard_check.is_none()
            && (vlc || !self.state.in_settings())
            && !self.state.cast_modal_open
            && self.state.active_popup.is_none()
            && self.matcher.is_none()
        {
            let link = ctx.input_mut(|input| {
                let (index, link) = input.events.iter().enumerate().find_map(|(index, event)| {
                    let egui::Event::Paste(text) = event else {
                        return None;
                    };
                    Some((index, clipboard::source(text)))
                })?;
                input.events.remove(index);
                input.consume_key(egui::Modifiers::COMMAND, egui::Key::V);
                input.consume_key(egui::Modifiers::CTRL, egui::Key::V);
                Some(link)
            });
            if let Some(link) = link {
                self.player_error = None;
                match link {
                    Ok(link) => self.play_any_source(&link),
                    Err(code) => self.clipboard_error = Some(code),
                }
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::V) || (!vlc && i.consume_key(egui::Modifiers::CTRL, egui::Key::V))) {
                // macOS emits a key press for Ctrl+V and a Paste event for Cmd+V.
                self.open_from_clipboard();
            }
        }

        let (hovering, dropping) =
            ctx.input(|i| (!i.raw.hovered_files.is_empty(), !i.raw.dropped_files.is_empty()));
        if !hovering && !dropping {
            return;
        }
        let snapshot = self.player.snapshot().read().clone();
        let video_active = snapshot.state != PlaybackState::Idle || self.opening_media.is_some();
        if !video_active && self.state.settings.skin_id.eq_ignore_ascii_case("vlc")
            && self.state.selected_nav == NavItem::Scans && self.state.selected_folder.is_none()
            && self.state.exclude_modal_root.is_none() && self.pending_remove.is_none()
            && self.file_dialog.is_none() && !self.state.cast_modal_open
        {
            let folders = ctx.input_mut(|i| {
                let mut folders = Vec::new();
                i.raw.dropped_files.retain(|file| {
                    if !file.path().is_dir() { return true; }
                    folders.push(file.path().to_path_buf());
                    false
                });
                folders
            });
            for folder in folders { self.register_media_folder(folder); }
            if ctx.input(|i| i.raw.dropped_files.is_empty()) { return; }
        }
        // Let the explorer resolve the actual folder under the pointer.
        let explorer = self.state.selected_folder.is_some()
            || (self.state.selected_nav == NavItem::Library
                && (self.state.library_subview == valor_ui::shell_state::LibrarySubView::Folders
                    || ctx.data(|d| d.get_temp(egui::Id::unique("valor_this_pc_main_view")).unwrap_or(false))));
        if !video_active && explorer {
            if self.state.in_settings() || self.state.exclude_modal_root.is_some()
                || self.state.cast_modal_open || self.file_op.is_some() || self.state.share_modal.is_some()
                || self.pending_remove.is_some() || self.state.selected_media_info.is_some()
                || self.state.add_to_playlist_target.is_some() || self.file_dialog.is_some() {
                ctx.input_mut(|i| {i.raw.dropped_files.clear(); i.raw.hovered_files.clear();});
            }
            return;
        }
        // The playlist editor owns video drops while it is visible.
        let playlist = !video_active
            && self.state.selected_playlist_id.is_some()
            && !self.state.in_settings()
            && !self.state.cast_modal_open
            && (self.state.selected_nav == NavItem::Playlists
                || (self.state.selected_nav == NavItem::Library
                    && self.state.library_subview == valor_ui::shell_state::LibrarySubView::Category
                    && self.state.library_tab == LibraryTab::Playlists));
        if hovering && !dropping && !playlist {
            let area = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("media_drop"),
            ));
            painter.rect_filled(area, 12, egui::Color32::from_black_alpha(182));
            painter.rect_stroke(
                area.shrink(14.),
                16,
                egui::Stroke::new(2., egui::Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to play",
                egui::FontId::proportional(26.),
                egui::Color32::WHITE,
            );
        }
        if !dropping {
            return;
        }
        let paths = take_media_drop(ctx, playlist);
        if paths.is_empty() {
            return;
        }
        if paths
            .iter()
            .all(|p| valor_core::path_utils::audio_mime(p).is_some())
        {
            if video_active {
                self.leave_video(ctx, &snapshot);
            }
            self.music.open_files(&paths);
            if playlist && ctx.input(|i| !i.raw.dropped_files.is_empty()) {
                return;
            }
            self.state.selected_nav = NavItem::Music;
            self.state.selected_folder = None;
            self.state.library_subview = valor_ui::shell_state::LibrarySubView::Category;
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("valor_this_pc_main_view"), false));
        } else if paths.len() == 1 {
            let p = paths.into_iter().next().unwrap();
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("torrent"))
            {
                self.open_torrent_source(&p.to_string_lossy());
            } else {
                self.open_selection(vec![p]);
            }
        } else {
            self.open_media_paths(paths);
        }
        ctx.request_repaint();
    }

    fn open_from_clipboard(&mut self) {
        if self.clipboard_check.is_some() || self.network.busy() || self.stream_bar.is_some() { return; }
        self.clipboard_error = None;
        let (tx,rx) = mpsc::channel();
        self.clipboard_check = Some(rx);
        std::thread::spawn(move || { let _ = tx.send(clipboard::read()); });
    }

    fn poll_clipboard(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.clipboard_check {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                        self.clipboard_check = None;
                    }
                }
                result => {
                    self.clipboard_check = None;
                    match result.unwrap_or(Err("VAL-117")) {
                        Ok(source) => self.play_any_source(&source),
                        Err(code) => self.clipboard_error = Some(code),
                    }
                }
            }
        }
        if let Some(error) = self.clipboard_error {
            use valor_ui::playback_dialog::{show, themed, Choice};
            let choice = if self.state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                themed(ctx, error, true)
            } else { show(ctx, error, true) };
            match choice {
                Some(Choice::Retry) => self.open_from_clipboard(),
                Some(Choice::Back) => self.clipboard_error = None,
                None => {}
            }
        }
    }

    fn export_history_to_file(&self, kind: u8) {
        let (ext, filter) = match kind {
            1 => ("csv", "CSV spreadsheet"),
            2 => ("txt", "Text file"),
            _ => ("json", "JSON data"),
        };
        let Some(save_path) = rfd::FileDialog::new()
            .set_file_name(format!("valor-history.{ext}"))
            .add_filter(filter, &[ext])
            .save_file()
        else {
            return;
        };
        let content = match kind {
            1 => {
                let mut s = String::from("title,episode,device,date,watched,duration,progress_percent,completed,path\n");
                for sess in &self.sessions {
                    let q = |v: &str| format!("\"{}\"", v.replace('\"', "\"\""));
                    s.push_str(&format!(
                        "{},{},{},{},{},{},{},{},{}\n",
                        q(&sess.item_title),
                        q(""),
                        q("This PC"),
                        q(&sess.start_time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()),
                        q(&duration_hms((sess.end_pos_secs - sess.start_pos_secs).abs())),
                        q(&duration_hms(sess.end_pos_secs)),
                        "",
                        if sess.completed { "yes" } else { "no" },
                        q("")
                    ));
                }
                s
            }
            2 => {
                let mut s = String::new();
                for sess in &self.sessions {
                    s.push_str(&format!(
                        "{} | {} | watched {} | paused at {} | {}\n",
                        sess.start_time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M"),
                        sess.item_title,
                        duration_hms((sess.end_pos_secs - sess.start_pos_secs).abs()),
                        duration_hms(sess.end_pos_secs),
                        if sess.completed { "completed" } else if sess.stopped_early { "stopped early" } else { "in progress" }
                    ));
                }
                s
            }
            _ => {
                let rows: Vec<serde_json::Value> = self
                    .sessions
                    .iter()
                    .map(|sess| {
                        serde_json::json!({
                            "title": sess.item_title,
                            "fingerprint": (!valor_core::network_history::is_network(&sess.fingerprint)).then_some(&sess.fingerprint),
                            "date": sess.start_time.with_timezone(&chrono::Local).format("%Y-%m-%dT%H:%M:%S").to_string(),
                            "watched_secs": (sess.end_pos_secs - sess.start_pos_secs).abs(),
                            "paused_at_secs": sess.end_pos_secs,
                            "completed": sess.completed,
                            "stopped_early": sess.stopped_early,
                            "device": "This PC",
                        })
                    })
                    .collect();
                serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_string())
            }
        };
        if let Err(error) = std::fs::write(&save_path, content) {
            tracing::error!(%error, "Failed to export watch history");
        }
    }

    fn save_playlist_to_file(&self) {
        if let Some(save_path) = rfd::FileDialog::new()
            .set_file_name("valor_playlist.m3u8")
            .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
            .save_file()
        {
            let mut content = String::from("#EXTM3U\n");
            for item in &self.items {
                if !item.is_missing {
                    content.push_str(&format!("#EXTINF:-1,{}\n{}\n", item.title, item.file_path));
                }
            }
            if let Err(error) = std::fs::write(&save_path, content) {
                tracing::error!(%error, "Failed to save playlist file");
            }
        }
    }

    fn choose_folder(&mut self) {
        if !self.library_indexing_enabled() { return; }
        if let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.register_media_folder(path);
        }
    }

    fn library_indexing_enabled(&mut self) -> bool {
        if self.state.settings.vlc_open.use_library { return true; }
        self.state.status_toast = Some((
            "Enable “Use the media library” in Library settings to index folders.".into(),
            std::time::Instant::now(),
        ));
        false
    }

    fn register_media_folder(&mut self,path: PathBuf) {
        if !self.library_indexing_enabled() { return; }
        if path.is_dir() {
            if self.folders.contains(&path) {
                self.start_scan(path);
            } else if self.db.add_folder_path(&path).is_ok() {
                self.folders.push(path.clone());
                self.state.add_folder(path);
            }
        }
    }

    /// Fingerprint for any playable path/URL: local items by file_path,
    /// remote items by stream_url or embedded fingerprint. This is the
    /// single resume/poster key — remote resume previously missed because
    /// lookups only searched local items by path.
    fn fingerprint_for_path(&self, path: &std::path::Path) -> Option<String> {
        let path_str = path.to_string_lossy();
        if let Some(item) = self.items.iter().find(|i| {
            std::path::Path::new(&i.file_path) == path
                || i.file_path.eq_ignore_ascii_case(&path_str)
        }) {
            return Some(item.fingerprint.clone());
        }
        if let Some(r) = self.state.all_remote_items.iter().find(|r| {
            r.matches_stream(&path_str)
        }) {
            if !r.fingerprint.is_empty() {
                return Some(r.fingerprint.clone());
            }
            return Some(valor_core::network_history::key(&r.stream_url));
        }
        if let Some((hash, file_id, _)) = valor_cast::torrent::parse_stream_url(&path_str) {
            return Some(format!("torrent-{hash}-{file_id}"));
        }
        valor_player::is_network_source(path).then(|| valor_core::network_history::key(&path_str))
    }

    fn is_local_clip(&self, path: &std::path::Path) -> bool {
        let name = path.to_string_lossy();
        self.items.iter().find(|item| {
            std::path::Path::new(&item.file_path) == path || item.file_path.eq_ignore_ascii_case(&name)
        }).is_some_and(|item| valor_ui::video_grid::local_clip(item, &self.state))
    }

    /// Normalize a media title into lowercase alphanumeric words so matching
    /// movies/episodes across different mirrors share the exact same key format
    /// used by `valor_ui::media_stats::canonical_media_key`.
    fn normalize_media_title(raw: &str) -> String {
        raw.to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Reject empty, opaque/hex, or generic filenames so unrelated streams
    /// (like `.../stream`, `.../index.m3u8`, or `.../3d65a1bc...`) never share resume state.
    fn is_meaningful_media_title(norm: &str) -> bool {
        if norm.len() < 2 {
            return false;
        }
        if matches!(
            norm,
            "stream"
                | "video"
                | "media"
                | "movie"
                | "episode"
                | "file"
                | "download"
                | "index"
                | "playlist"
                | "master"
                | "watch"
                | "remote media"
                | "temporary stream"
                | "network media"
                | "shared video"
        ) {
            return false;
        }
        // Ignore pure numbers or long hex hashes that carry no title identity.
        let compact: String = norm.chars().filter(|c| !c.is_whitespace()).collect();
        let all_digits = compact.bytes().all(|b| b.is_ascii_digit());
        let hex_hash = compact.len() >= 16 && compact.bytes().all(|b| b.is_ascii_hexdigit());
        !all_digits && !hex_hash
    }

    /// Build a canonical key matching `valor_ui::media_stats::canonical_media_key`
    /// from optional TMDB ID, title, season, and episode metadata.
    fn format_canonical_key(
        tmdb_id: Option<u64>,
        title: &str,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Option<String> {
        if let Some(id) = tmdb_id.filter(|&id| id != 0) {
            if let Some(ep) = episode {
                return Some(format!("tmdb:{id}:s{}e{ep}", season.unwrap_or(1)));
            }
            return Some(format!("tmdb:{id}"));
        }
        let norm = Self::normalize_media_title(title);
        if !Self::is_meaningful_media_title(&norm) {
            return None;
        }
        if let Some(ep) = episode {
            Some(format!("title:{norm}:s{}e{ep}", season.unwrap_or(1)))
        } else {
            Some(format!("title:{norm}"))
        }
    }

    /// Resolve the canonical movie/episode identity for a path + fingerprint so
    /// different URLs (mirrors, refreshed signed links, different ZIP releases)
    /// share one resume checkpoint.
    fn canonical_media_key_for(&self, path: &std::path::Path, fp: &str) -> Option<String> {
        let path_str = path.to_string_lossy();
        // 1. Prefer the precomputed library cache mapping (includes TMDB overrides & rematches).
        if let Some(key) = self
            .state
            .library_cache
            .source_key_by_path
            .get(path_str.as_ref())
            .or_else(|| self.state.library_cache.source_key_by_fp.get(fp))
        {
            if !key.is_empty() && key != fp {
                return Some(key.clone());
            }
        }
        // 2. Check registered remote/ZIP items (covers items before cache rebuild).
        if let Some(r) = self
            .state
            .all_remote_items
            .iter()
            .find(|r| (!fp.is_empty() && r.fingerprint == fp) || r.matches_stream(&path_str))
        {
            let title = r.series_name.as_deref().unwrap_or(&r.title);
            let tmdb_id = r
                .tmdb_id
                .or_else(|| self.state.media_telemetry.get(&r.fingerprint).and_then(|t| t.tmdb_id))
                .or_else(|| self.state.tmdb_library_details.get(&r.fingerprint).map(|d| d.tmdb_id));
            if let Some(key) =
                Self::format_canonical_key(tmdb_id, title, r.season_number, r.episode_number)
            {
                return Some(key);
            }
        }
        // 3. Check persisted link stats for previously played signed/direct URLs.
        if let Some(stat) = self.network.link_stats.values().find(|s| {
            (!fp.is_empty() && s.fingerprint == fp) || s.url == path_str.as_ref()
        }) {
            if !stat.canonical_key.is_empty() && stat.canonical_key != fp {
                return Some(stat.canonical_key.clone());
            }
        }
        // 4. For brand-new direct/signed network URLs, derive a key from the resolved
        //    title or filename (skipping generic/opaque names).
        if valor_player::is_network_source(path) {
            let candidate = self
                .remote_name_cache
                .get(fp)
                .and_then(|n| n.as_deref())
                .map(str::to_owned)
                .unwrap_or_else(|| valor_player::display_name_from_url(&path_str));
            let parsed = valor_library::parser::parse_media_filename(&candidate);
            let tmdb_id = self
                .state
                .media_telemetry
                .get(fp)
                .and_then(|t| t.tmdb_id)
                .or_else(|| self.state.tmdb_library_details.get(fp).map(|d| d.tmdb_id));
            if let Some(key) =
                Self::format_canonical_key(tmdb_id, &parsed.title, parsed.season, parsed.episode)
            {
                return Some(key);
            }
        }
        None
    }

    /// Collect all known sibling fingerprints that map to the same canonical movie/episode
    /// (excluding `fp` itself). Uses `source_key_by_fp`, `all_remote_items`, and `link_stats`
    /// so expired/offline links still contribute their resume history.
    fn sibling_fingerprints_for(&self, path: &std::path::Path, fp: &str) -> Vec<String> {
        let Some(canonical_key) = self.canonical_media_key_for(path, fp) else {
            return Vec::new();
        };
        let mut siblings = std::collections::HashSet::new();
        // Include all local/remote/missing items grouped under the same canonical key.
        for (item_fp, key) in &self.state.library_cache.source_key_by_fp {
            if key == &canonical_key && item_fp != fp {
                siblings.insert(item_fp.clone());
            }
        }
        // Include any remote/ZIP item whose computed canonical key matches directly.
        for r in &self.state.all_remote_items {
            if r.fingerprint.is_empty() || r.fingerprint == fp {
                continue;
            }
            let title = r.series_name.as_deref().unwrap_or(&r.title);
            let tmdb_id = r
                .tmdb_id
                .or_else(|| self.state.media_telemetry.get(&r.fingerprint).and_then(|t| t.tmdb_id))
                .or_else(|| self.state.tmdb_library_details.get(&r.fingerprint).map(|d| d.tmdb_id));
            if Self::format_canonical_key(tmdb_id, title, r.season_number, r.episode_number)
                .as_deref()
                == Some(canonical_key.as_str())
            {
                siblings.insert(r.fingerprint.clone());
            }
        }
        // Include previously played alternate URLs tracked in persisted link stats.
        for stat in self.network.link_stats.values() {
            if !stat.fingerprint.is_empty()
                && stat.fingerprint != fp
                && stat.canonical_key == canonical_key
            {
                siblings.insert(stat.fingerprint.clone());
            }
        }
        // Fallback: match any already-saved position whose link_stats or history title matches
        // by checking known entries in `self.positions` only via explicit canonical sources above.
        siblings.into_iter().collect()
    }

    fn resume_secs_for(&self, path: &std::path::Path) -> f64 {
        if !self.state.settings.save_playback_progress || self.is_local_clip(path) {
            return 0.0;
        }
        let Some(fp) = self.fingerprint_for_path(path) else {
            return 0.0;
        };
        // Pick the most recently updated checkpoint across this exact URL and any
        // sibling URLs/releases representing the same movie or episode.
        let mut latest = self.positions.get(&fp);
        for sibling_fp in self.sibling_fingerprints_for(path, &fp) {
            if let Some(pos) = self.positions.get(&sibling_fp) {
                let is_newer = latest.is_none_or(|cur| pos.updated_at > cur.updated_at);
                if is_newer {
                    latest = Some(pos);
                }
            }
        }
        // Respect the latest completed state so finished episodes start fresh on alternate links.
        let seconds = latest
            .filter(|pos| !pos.completed)
            .map(|pos| pos.position_secs)
            .unwrap_or(0.0);
        if self.state.settings.skin_id != "vlc" { return seconds; }
        self.state.settings.vlc_defaults.resume(seconds, || {
            let t = seconds as u64;
            rfd::MessageDialog::new()
                .set_title("Resume playback?")
                .set_description(format!("Continue from {}:{:02}:{:02}? Choose No to start from the beginning.", t/3600, t/60%60, t%60))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() == rfd::MessageDialogResult::Yes
        })
    }

    /// Build the actual URL to open: Valor Share URLs carry the resume
    /// time server-side (`?t=`) so transcoded playback starts at the
    /// right place immediately; everything else opens as-is.
    fn valor_open_url(&self, path: &std::path::Path, t_secs: f64, quality: Option<&str>) -> (PathBuf, bool) {
        let raw = path.to_string_lossy().to_string();
        if raw.contains("/api/valor/stream/") {
            let effective = quality.unwrap_or("auto");
            let recent = self.player.recent_bandwidth(&raw);
            let snap = self.player.snapshot();
            let current = snap.read();
            let base = raw.split('?').next().unwrap_or(&raw);
            let same_item = current.path.as_ref().is_some_and(|p|
                p.to_string_lossy().split('?').next() == Some(base));
            let bw = if same_item { current.measured_bw_kbps } else { recent.unwrap_or(0) };
            let mut url = valor_player::service::valor_stream_url_with_bw(&raw, t_secs, Some(effective), bw);
            // A process-local id lets a seek release this player's old encoder.
            // Other viewers on the same LAN address have independent ids.
            let viewer = lan::viewer();
            if !url.contains("desktop=1") { url.push_str("&desktop=1"); }
            if !url.contains("&viewer=") { url.push_str(&format!("&viewer={viewer}")); }
            if effective == "auto" {
                let rung = if bw == 0 { 720 } else { valor_player::service::auto_height_for_bw(bw, 1080) };
                url = valor_player::service::with_auto_rung(&url, rung);
            }
            let server_started = valor_player::service::valor_server_started(&url);
            (PathBuf::from(url), server_started)
        } else {
            (path.to_path_buf(), false)
        }
    }

    fn open_remote_media(&mut self, url: String, resume_secs: f64, item: Option<valor_ui::shell_state::ServerMediaItem>) {
        if self.resume_archive(std::path::Path::new(&url),resume_secs){return;}
        if self.resume_torrent(std::path::Path::new(&url),resume_secs){return;}
        if let Some(track) = item.as_ref().filter(|r| r.kind == "music") {
            self.opening_media = None;
        self.pending_leave_confirm = None;
            self.music.open_remote(track);
            return;
        }
        self.state.file_share.select(item.as_ref()
            .filter(|r| r.server_kind == "network-direct")
            .map(|_| url.as_str()));
        let request = self.opening_token;
        // A library card may still carry the previous session's signed URL.
        let url = item.as_ref().filter(|it| it.stream_url.contains("/api/valor/stream/")
            && it.stream_url.split('?').next()==url.split('?').next())
            .map_or(url, |it|it.stream_url.clone());
        if let Some(item) = item.filter(|it| it.detail_path.is_some()) {
            let token = self.state.settings.media_servers.iter()
                .find(|srv| srv.id == item.server_id).map(|srv| srv.token.clone()).unwrap_or_default();
            let tx = self.server_tx.clone();
            // Current catalogs already describe how to resume. Load optional
            // track metadata in parallel. Older servers still need a detail
            // request first to distinguish native and transcoded timelines.
            let ready = item.height.is_some_and(|h| h > 0)
                && url.contains("src_h=") && url.contains("limit_h=");
            let fallback_url = url.clone();
            std::thread::spawn(move || {
                let result = fetch_remote_detail(&item, &token);
                let fingerprint = item.fingerprint;
                let server_id = item.server_id;
                let reply = match (ready, result) {
                    (true, Some(detail)) => ServerWorkerMsg::DetailReady { server_id, fingerprint, detail },
                    (true, None) => return,
                    (false, Some(detail)) => ServerWorkerMsg::DetailReadyAndPlay {
                        request, server_id, fingerprint, detail, resume_secs, fallback_url,
                    },
                    (false, None) => ServerWorkerMsg::DetailFailed {
                        request,
                        title: item.title, error: "Server unreachable or handshake failed".to_string(),
                    },
                };
                let _ = tx.send(reply);
            });
            if !ready { return; }
        }
        let (path, server_started) = self.valor_open_url(std::path::Path::new(&url), resume_secs, Some("auto"));
        let _ = self.player.send(PlayerCommand::Open {
            paths: self.playback_paths(std::path::Path::new(&url), path), start_index: 0, start_position_secs: resume_secs,
            origin: valor_player::OpenOrigin { collection_id: None }, server_started,
        });
    }

    fn refresh_share_catalog(&mut self) {
        self.valor_share.set_library_roots(self.state.root_folders.iter().map(|r| r.path.clone()).collect());
        let matches = if self.state.settings.valor_share.enabled {
            self.items.iter().filter(|item| !item.is_missing && !item.file_path.contains("://"))
                .filter_map(|item| library_match(item, &self.state).map(|info| (item.fingerprint.clone(), info)))
                .collect()
        } else { Default::default() };
        self.valor_share.update_catalog(&self.state.settings.valor_share,
            &self.items, &self.positions, &self.state.media_telemetry, matches);
    }

    fn begin_opening(&mut self, name: String) {
        self.opening_art = None;
        self.player_error = None;
        *self.player_render_error.lock() = None;
        self.stream_bar = None;
        self.clipboard_check = None;
        self.clipboard_error = None;
        // Clear skip/segment state from any previously playing media immediately so
        // stale Skip Intro/Credits buttons or auto-skips cannot fire during load.
        self.player_ui.bookmarks.clear();
        self.player_ui.bookmark_fingerprint = None;
        self.player_ui.skipped_segment_ids.clear();
        self.player_ui.dismissed_segment_ids.clear();
        self.player_ui.active_skip_prompt_started = None;
        self.player_ui.skip_toast = None;
        self.player_ui.zip_landing = None;
        self.player_ui.skip_transition = None;
        self.opening_media = Some(name);
        self.opening_since = std::time::Instant::now();
        self.opening_token = self.opening_token.wrapping_add(1);
    }

    fn next_item_path(&self, snapshot: &valor_player::PlayerSnapshot) -> Option<PathBuf> {
        // Queue next first (snapshot.queue is maintained by the player core).
        let idx = snapshot.queue_index;
        if let Some(entry) = snapshot.queue.get(idx + 1) {
            return Some(entry.path.clone());
        }
        // Series: next episode in player_ui.series_data.
        if let Some(ser) = &self.player_ui.series_data {
            let mut flat: Vec<&valor_ui::series_provider::EpisodeInfo> = Vec::new();
            for season in &ser.seasons {
                for ep in &season.episodes {
                    flat.push(ep);
                }
            }
            if let Some(cur) = flat.iter().position(|e| e.is_current) {
                if let Some(next) = flat.get(cur + 1) {
                    if next.is_available {
                        return Some(PathBuf::from(&next.id));
                    }
                }
            }
        }
        None
    }

    fn preload_item(&mut self, path: &std::path::Path) {
        let raw = path.to_string_lossy().to_string();
        if !raw.contains("/api/valor/stream/") {
            return;
        }
        // Warm the server HLS session: a short-range GET of the stream URL
        // (with t=0) makes the server start/reuse the cached session and
        // encode the first segments. Body is discarded.
        let (url, _) = self.valor_open_url(path, 0.0, Some("auto"));
        let url = url.to_string_lossy().to_string();
        std::thread::Builder::new()
            .name("valor-preload-next".into())
            .spawn(move || {
                let _ = http_get_head(&url);
            })
            .ok();
    }

    fn start_playback(&mut self, selected_path: PathBuf) {
        self.state.mini_bar_dismissed_fingerprint = None;
        self.opening_media = None;
        self.pending_leave_confirm = None;
        if self.music.open_files(std::slice::from_ref(&selected_path)) { return; }
        let mut paths: Vec<PathBuf> = if let Some(episodes) = self.episode_queue(&selected_path) {
            episodes
        } else if let Some(ref folder) = self.state.selected_folder {
            // Keep music out of the video queue.
            let mut folder_items: Vec<PathBuf> = self
                .items
                .iter()
                .filter(|item| !item.is_missing)
                .filter(|item| {
                    let p = PathBuf::from(&item.file_path);
                    if valor_core::path_utils::audio_mime(&p).is_some() { return false; }
                    let s = p.to_string_lossy().to_ascii_lowercase();
                    !s.contains("$recycle.bin")
                        && !s.contains("system volume information")
                        && !s.contains(".trash")
                        && !p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("$r") || n.starts_with("._"))
                        && path_is_within(&p, folder)
                })
                .map(|item| PathBuf::from(&item.file_path))
                .collect();
            folder_items.sort_by(|a, b| {
                let an = a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let bn = b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                valor_core::path_utils::natural_cmp(&an, &bn)
            });
            if folder_items.is_empty() {
                vec![selected_path.clone()]
            } else {
                folder_items
            }
        } else {
            // Single item from Movies, History, Search, etc. -> ONLY 1 item in queue!
            vec![selected_path.clone()]
        };

        let selected_str = selected_path.to_string_lossy();
        let find_selected = |list: &[PathBuf]| {
            list.iter().position(|p| {
                p == &selected_path || p.to_string_lossy().eq_ignore_ascii_case(&selected_str)
            })
        };
        if find_selected(&paths).is_none() {
            paths.insert(0, selected_path.clone());
        }
        let start_index = find_selected(&paths).unwrap_or(0);
        let resume_secs = self.resume_secs_for(&selected_path);
        let (open_path, server_started) = self.valor_open_url(&selected_path, resume_secs, None);
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|p| if p == selected_path { open_path.clone() } else { p })
            .collect();
        let start_position_secs = resume_secs;
        self.playback_started_at = chrono::Utc::now();
        self.begin_opening(
            selected_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| selected_path.to_string_lossy().to_string()),
        );
        if let Err(error) = self.player.send(PlayerCommand::Open {
            paths,
            start_index,
            start_position_secs,
            origin: valor_player::OpenOrigin::default(),
            server_started,
        }) {
            self.opening_media = None;
        self.pending_leave_confirm = None;
            tracing::error!("Could not start playback: {error}");
        }
    }

    fn ensure_media_item_registered(&mut self, path: &std::path::Path) {
        if !path.is_file() {
            return;
        }
        let path_str = path.to_string_lossy();
        if self.items.iter().any(|item| {
            std::path::Path::new(&item.file_path) == path
                || item.file_path.eq_ignore_ascii_case(&path_str)
        }) {
            return;
        }
        let parsed = valor_library::parser::parse_media_filename(&path_str);
        let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let fingerprint = format!("file:{}", path_str.to_lowercase());
        let id = uuid_like_id(&fingerprint);
        let item = MediaItem {
            peer_metadata: None,
            id,
            fingerprint,
            file_path: path_str.to_string(),
            title: parsed.title.clone(),
            duration: 0.0,
            size_bytes,
            width: None,
            height: None,
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: parsed.episode.map(|_| parsed.title.clone()),
            season_number: parsed.season,
            episode_number: parsed.episode,
            is_missing: false,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        if let Err(error) = self.db.upsert_item(&item) {
            tracing::warn!(%error, "Could not register played media item in library");
            return;
        }
        self.items.push(item);
        self.playback_item_lookup = None;
    }

    pub(super) fn ensure_network_playlist_item_registered(&mut self, url: &str) {
        if self.items.iter().any(|item| item.file_path.eq_ignore_ascii_case(url)) {
            return;
        }
        let fingerprint = valor_core::network_history::key(url);
        let title = self
            .resolved_network_title(&fingerprint, Some(url))
            .or_else(|| {
                url.rsplit('/')
                    .find(|seg| !seg.trim().is_empty())
                    .map(|seg| seg.split('?').next().unwrap_or(seg).to_string())
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| url.to_owned());
        let id = uuid_like_id(&fingerprint);
        let item = MediaItem {
            peer_metadata: None,
            id,
            fingerprint,
            file_path: url.to_owned(),
            title,
            duration: 0.0,
            size_bytes: 0,
            width: None,
            height: None,
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        if let Err(error) = self.db.upsert_item(&item) {
            tracing::warn!(%error, "Could not register network playlist item");
            return;
        }
        self.items.push(item);
        self.playback_item_lookup = None;
    }

    fn remember_history_media(&mut self, fp:&str) {
        let Some(mut saved)=self.items.iter().chain(self.state.library_cache.active_items.iter())
            .find(|m|m.fingerprint==fp).cloned() else{return};
        // History may display removed titles, but never reopen a deleted file or a saved proxy.
        saved.file_path.clear();
        saved.is_missing=true;
        if self.state.history_metadata.get(fp)==Some(&saved){return}
        if let Ok(raw)=serde_json::to_string(&saved){
            if let Err(error) = self.db.set_kv(&format!("history-media/{fp}"), &raw) {
                tracing::warn!(%error, "Could not save history metadata");
                return;
            }
            self.state.history_metadata.insert(fp.to_owned(),saved);
        }
    }

    fn save_playback_session(
        &mut self,
        path: &std::path::Path,
        position_secs: f64,
        duration_secs: f64,
    ) {
        // Remote/URL playback: key by fingerprint, never register a fake
        // local MediaItem (ensure_media_item_registered would no-op on a
        // URL anyway, and item lookup by path missed remote items).
        let fingerprint = self
            .fingerprint_for_path(path)
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        let is_remote = valor_player::is_network_source(path);
        // A failed open has no timeline. Never replace the last real checkpoint
        // with the loading snapshot when the window closes or Retry is pressed.
        if is_remote && duration_secs <= 0. && position_secs <= 0. {
            return;
        }
        let mut title = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        if !is_remote {
            self.ensure_media_item_registered(path);
            if let Some(item) = self
                .items
                .iter()
                .find(|i| i.fingerprint == fingerprint)
            {
                title = item.title.clone();
                if duration_secs > 0.0
                    && (item.duration <= 0.0 || (item.duration - duration_secs).abs() > 1.0)
                {
                    let mut updated = item.clone();
                    updated.duration = duration_secs;
                    updated.updated_at = chrono::Utc::now();
                    match self.db.upsert_item(&updated) {
                        Ok(()) => {
                            if let Some(existing) = self.items.iter_mut().find(|i| i.id == updated.id) {
                                *existing = updated;
                            }
                        }
                        Err(error) => tracing::warn!(%error, "Could not save media duration"),
                    }
                }
            }
        } else if let Some(r) = self
            .state
            .all_remote_items
            .iter()
            .find(|r| !r.fingerprint.is_empty() && r.fingerprint == fingerprint)
        {
            title = r.title.clone();
        } else {
            let actual_url = path.to_string_lossy();
            if is_remote && !valor_core::network_history::reusable(&fingerprint) {
                let url_str = actual_url.to_string();
                let exp = valor_ui::media_stats::inspect_url(&url_str).expires_at_unix;
                self.remote_stream_urls.insert(fingerprint.clone(), url_str.clone());
                self.state.live_temp_links.insert(fingerprint.clone(), (url_str, exp));
                Self::save_live_temp_links(&self.db, &mut self.state.live_temp_links, &mut self.remote_stream_urls);
            }
            title = self
                .resolved_network_title(&fingerprint, Some(actual_url.as_ref()))
                .unwrap_or_else(|| {
                    if valor_core::network_history::reusable(&fingerprint) {
                        "Network media".into()
                    } else {
                        "Temporary stream".into()
                    }
                });
        }
        // Raw stream URLs make terrible titles/history labels.
        if title.contains("/api/valor/stream/") {
            title = "Remote media".to_string();
        }
        let now = chrono::Utc::now();
        let position = PlaybackPosition {
            fingerprint: fingerprint.clone(),
            position_secs: position_secs.max(0.0),
            duration_secs: duration_secs.max(0.0),
            completed: trakt_watch::completed(position_secs, duration_secs),
            updated_at: now,
        };
        // Autosave guard: callers that save on a timer key by path+pos.
        let save_key = format!("{fingerprint}|{:.0}", position_secs);
        let is_autosave = self.resume_save_state.last_key.as_deref() == Some(save_key.as_str());
        if is_autosave
            && position.completed == self.resume_save_state.last_completed
            && self.resume_save_state.last_saved_at.elapsed() < std::time::Duration::from_secs(10)
        {
            return;
        }
        let start_pos_secs = self
            .positions
            .get(&fingerprint)
            .map(|value| value.position_secs)
            .unwrap_or(0.0);
        let session = WatchSession {
            id: format!("session_{}_{}", fingerprint, now.timestamp_millis()),
            fingerprint: fingerprint.clone(),
            collection_id: None,
            item_title: title,
            start_time: self.playback_started_at,
            end_time: now,
            start_pos_secs,
            end_pos_secs: position_secs.max(0.0),
            completed: position.completed,
            stopped_early: !position.completed,
        };
        let policy = history_policy::Policy::for_path(&self.state.settings, path);
        let history = policy.history;
        let progress = policy.progress;
        if history {
            self.remember_history_media(&fingerprint);
        }
        if !history && !progress { return; }
        let result = policy.save(&self.db, &position, &session);
        match result {
            Ok(()) => {
                if is_remote && self.state.settings.network_cache.retention_minutes > 0 {
                    self.network.checkpoint_zip_for(&self.db, path, &fingerprint);
                }
                if let Some(r)=self.state.all_remote_items.iter_mut().find(|r|r.server_kind=="network-zip" && r.fingerprint==fingerprint){
                    r.duration_secs=duration_secs;
                    self.state.bump_data_revision();
                }
                self.resume_save_state.last_key = Some(save_key);
                self.resume_save_state.last_saved_at = std::time::Instant::now();
                self.resume_save_state.last_completed = position.completed;
                if position.completed {
                    self.state.discovered_media.remove(&fingerprint);
                    if trakt_watch::should_sync(&self.state.settings, &position, self.positions.get(&fingerprint)) {
                        self.mark_played_on_trakt(&fingerprint, &session.item_title, true);
                    }
                    if !self.positions.get(&fingerprint).is_some_and(|p| p.completed) {
                        let trakt = &mut self.state.history_ui.trakt;
                        if trakt.pending.contains(&fingerprint) {
                            // Let the Trakt reply report the combined outcome once.
                            trakt.locally_saved_pending.insert(fingerprint.clone());
                        } else {
                            self.state.notify("Marked watched", session.item_title.clone());
                        }
                    }
                }
                if progress {
                    self.positions.insert(fingerprint.clone(), position.clone());
                    // Mirror the updated checkpoint onto sibling URLs/releases for the same
                    // movie or episode so every alternate link resumes from the same spot
                    // and displays the same progress bar across Continue Watching and detail views.
                    let siblings = self.sibling_fingerprints_for(path, &fingerprint);
                    if !siblings.is_empty() {
                        let mut mirrored = Vec::with_capacity(siblings.len());
                        for sib_fp in siblings {
                            let mut sib_pos = position.clone();
                            sib_pos.fingerprint = sib_fp;
                            mirrored.push(sib_pos);
                        }
                        // Persist all mirrored positions together without duplicating watch sessions or Trakt syncs.
                        match self.db.save_playback_positions(&mirrored) {
                            Ok(()) => self.positions.extend(mirrored.into_iter().map(|p| (p.fingerprint.clone(), p))),
                            Err(error) => self.persistence_error("Could not save alternate resume positions", error),
                        }
                    }
                }
                // Existing positions can change the series target without changing the map length.
                self.state.bump_data_revision();
                if history { self.sessions.insert(0, session); }
                if is_remote { self.rebuild_network_tiles(); }
                self.refresh_history();
            }
            Err(error) => self.persistence_error("Could not save playback progress", error),
        }
    }

    fn exclude_subfolder(&mut self, path: PathBuf) {
        let Some(root) = self
            .folders
            .iter()
            .filter(|root| path != **root && valor_core::path_utils::directory_in_root(&path, root))
            .max_by_key(|root| root.components().count())
            .cloned()
        else {
            tracing::warn!(
                "Selected exclusion is outside watched folders: {}",
                path.display()
            );
            return;
        };
        let result = self
            .db
            .get_folder_by_path(&root)
            .and_then(|record| {
                record.ok_or_else(|| valor_core::db::DbError::NotFound(root.display().to_string()))
            })
            .and_then(|record| self.db.exclude_subfolder(&record.id, &path));
        match result {
            Ok(()) => {
                self.state.remove_tree_path(&path);
                self.refresh_exclusions();
                self.refresh_library_data();
            }
            Err(error) => tracing::error!("Could not exclude subfolder: {error}"),
        }
    }

    fn start_scan(&mut self, path: PathBuf) {
        if !self.library_indexing_enabled() || self.scanning.contains_key(&path) {
            return;
        }
        self.state
            .scan_status
            .insert(path.clone(), "Scanning…".to_owned());
        let db = self.db.clone();
        let tx = self.scan_tx.clone();
        let worker_path = path.clone();
        let progress_path = path.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.scanning.insert(path.clone(), cancel.clone());
        let pause = Arc::new(AtomicBool::new(false));
        let spawn = std::thread::Builder::new()
            .name("valor-scan-worker".into())
            .spawn(move || {
                let progress_tx = tx.clone();
                let result = scan_directory(&worker_path, &db, cancel, pause, move |progress| {
                    let _ =
                        progress_tx.send(ScanUiEvent::Progress(progress_path.clone(), progress));
                });
                let _ = tx.send(ScanUiEvent::Finished(worker_path, result));
            });
        if let Err(error) = spawn {
            self.scanning.remove(&path);
            self.state
                .scan_status
                .insert(path, format!("Could not start scan: {error}"));
        }
    }

    fn refresh_history(&mut self) {
        match self.db.get_history(50) {
            Ok(history) => self.history = history,
            Err(error) => self.persistence_error("Could not refresh history", error),
        }
    }

    fn refresh_library_data(&mut self) {
        self.refresh_scanned_items();
        self.refresh_history();
        match self.db.get_watch_sessions(i64::MAX as usize) {
            Ok(sessions) => self.sessions = sessions,
            Err(error) => self.persistence_error("Could not refresh watch sessions", error),
        }
        match self.db.get_all_playback_positions() {
            Ok(positions) => self.positions = positions,
            Err(error) => self.persistence_error("Could not refresh resume positions", error),
        }
        self.rebuild_network_tiles();
        self.reload_playlists();
    }

    /// Drop cached remote items (and their cached thumbnails) for
    /// servers not successfully polled in the last 7 days. Called
    /// from the poll loop after sync results land.
    fn purge_stale_remote_cache(&mut self) {
        const SEVEN_DAYS: i64 = 7 * 24 * 3600;
        let now_unix = chrono::Utc::now().timestamp();
        let stale_ids: Vec<String> = self
            .state
            .settings
            .media_servers
            .iter()
            .filter(|s| s.last_seen_at > 0 && now_unix - s.last_seen_at > SEVEN_DAYS)
            .map(|s| s.id.clone())
            .collect();
        if stale_ids.is_empty() {
            return;
        }
        let before = self.state.all_remote_items.len();
        let stale_fps: Vec<String> = self
            .state
            .all_remote_items
            .iter()
            .filter(|r| stale_ids.contains(&r.server_id))
            .map(|r| r.fingerprint.clone())
            .collect();
        self.state
            .all_remote_items
            .retain(|r| !stale_ids.contains(&r.server_id));
        if self.state.all_remote_items.len() != before {
            self.lan.cache(&self.state.all_remote_items);
            // Best-effort thumbnail eviction for purged fingerprints.
            if let Some(dir) = valor_ui::media_pages::cached_thumbnail_dir() {
                for fp in &stale_fps {
                    if self.sessions.iter().any(|s|s.fingerprint==*fp){continue}
                    if !fp.is_empty() && fp.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                        let _ = std::fs::remove_file(dir.join(format!("{fp}.jpg")));
                    }
                }
            }
            self.state.bump_data_revision();
        }
    }

    fn load_library_items(db: &Database) -> Result<Vec<MediaItem>, valor_core::db::DbError> {
        let mut items = db.get_all_items()?;
        let mut direct = db.direct_playlist_items()?;
        if !direct.is_empty() {
            let paths: std::collections::HashSet<_> = items.iter().map(|i| i.file_path.as_str()).collect();
            direct.retain(|i| !paths.contains(i.file_path.as_str()));
            items.extend(direct);
        }
        items.retain(|i| !i.is_missing && std::path::Path::new(&i.file_path).is_file());
        Ok(items)
    }

    fn refresh_scanned_items(&mut self) {
        if let Err(error) = self.db.purge_excluded_items() {
            self.persistence_error("Could not purge excluded items", error);
        }
        let items = match Self::load_library_items(&self.db) {
            Ok(items) => items,
            Err(error) => {
                self.persistence_error("Could not refresh library", error);
                return;
            }
        };
        match self.db.get_all_metadata_overrides() {
            Ok(overrides) => self.state.tmdb_overrides = overrides,
            Err(error) => self.persistence_error("Could not refresh metadata overrides", error),
        }
        let previous: std::collections::HashSet<_> =
            self.items.iter().map(|i| i.fingerprint.clone()).collect();
        self.state.discovered_media = arrivals::pending(&self.db, &items);
        self.items = items;
        if let Ok(telemetry) = self.db.get_all_media_telemetry() {
            for (fp, row) in telemetry {
                self.state.media_telemetry.entry(fp).or_insert(row);
            }
        }
        self.link_library_episodes();
        self.state.bump_data_revision();
        if !self.tmdb_token.is_empty() {
            let added = self.items.iter().filter(|i| !previous.contains(&i.fingerprint)).cloned().collect();
            self.refresh_matches(added);
        }
        self.playback_item_lookup = None;
        match self.db.folder_media_counts() {
            Ok(counts) => self.state.folder_counts = counts,
            Err(error) => self.persistence_error("Could not refresh folder counts", error),
        }
        spawn_background_thumbnailer(&self.items, &self.state.excluded_paths, self.state.video_metadata.clone());
    }

    fn refresh_exclusions(&mut self) {
        match self.db.get_all_excluded_paths() {
            Ok(paths) => self.state.excluded_paths = paths.into_iter().map(PathBuf::from).collect(),
            Err(error) => self.persistence_error("Could not refresh excluded folders", error),
        }
    }
}

impl Default for ValorShellApp {
    fn default() -> Self {
        Self::new()
    }
}

fn fit_window(size: egui::Vec2, screen: egui::Vec2) -> Option<egui::Vec2> {
    if !size.is_finite() || !screen.is_finite() || size.min_elem() <= 0. || screen.min_elem() <= 0. {
        return None;
    }
    let available = screen * 0.95;
    let scale = (available.x / size.x).min(available.y / size.y).min(1.);
    Some((size * scale).max(egui::vec2(960., 600.)).min(screen))
}

#[test]
fn window_fit_bounds() {
    use egui::vec2;
    let screen = vec2(1600., 1000.);
    assert_eq!(fit_window(vec2(3200., 1800.), screen), Some(vec2(1520., 855.)));
    assert_eq!(fit_window(vec2(320., 240.), screen), Some(vec2(960., 600.)));
    assert_eq!(fit_window(vec2(1280., 720.), screen), Some(vec2(1280., 720.)));
    assert_eq!(fit_window(vec2(0., 720.), screen), None);
}

fn close_to_tray(background: bool, server_running: bool, tray_available: bool) -> bool {
    background && server_running && tray_available
}

#[test]
fn close_requires_background_mode_and_a_working_tray() {
    assert!(close_to_tray(true, true, true));
    assert!(!close_to_tray(true, false, true));
    assert!(!close_to_tray(false, true, true));
    assert!(!close_to_tray(false, false, false));
    assert!(!close_to_tray(true, true, false));
}

impl ValorShellApp {
    fn needs_sequential_leave_warning(&self, snapshot: &valor_player::PlayerSnapshot) -> bool {
        snapshot.sequential_only
            && matches!(
                snapshot.state,
                PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Buffering
            )
            && snapshot.position_secs > 1.0
    }

    fn close_window(&mut self, ctx: &egui::Context, native: bool) {
        if self.quit_requested { return; }
        let snapshot = self.player.snapshot().read().clone();
        if self.needs_sequential_leave_warning(&snapshot) {
            if native {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.pending_leave_confirm = Some(PendingLeave::Close);
            ctx.request_repaint();
            return;
        }
        if !close_to_tray(
            self.state.settings.valor_share.run_in_background,
            self.server_running(),
            self.tray_icon.is_some(),
        ) {
            if self.state.settings.confirm_quit_while_playing
                && (self.music.playing() || matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Seeking)) {
                if native { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); }
                self.confirm_quit = true;
                ctx.request_repaint();
            } else {
                self.request_quit(ctx);
            }
            return;
        }
        if native {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.stop_foreground_activities(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        ctx.request_repaint();
    }

    fn update_playback_power(&mut self, state: PlaybackState) {
        #[cfg(target_os = "macos")]
        playback_priority::update(&self.state.settings, state, self.music.playing());
        let watching = matches!(state, PlaybackState::Playing | PlaybackState::Seeking | PlaybackState::Buffering);
        let inhibit = self.state.settings.skin_id != "vlc" || self.state.settings.vlc_output.inhibit_sleep;
        self.playback_power.update(watching || self.music.playing(), watching && inhibit);
    }

    fn handle_window_events(&mut self, ctx: &egui::Context) {
        let separate = detached::enabled(ctx, &self.state.settings);
        let vlc = self.state.settings.skin_id == "vlc";
        let window = self.state.settings.vlc_window;
        let first = std::mem::take(&mut self.first_window_frame);
        let decorated = if vlc { window.decorations } else { cfg!(target_os = "macos") };
        if !self.is_pip && self.decorations != decorated {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(decorated));
            self.decorations = decorated;
        }
        if !vlc || !window.fit_video { self.fitted_video = None; }
        if vlc && !self.is_pip && !self.player_ui.mini_player {
            let vp = ctx.input(|i| i.viewport().clone());
            let normal = vp.minimized != Some(true) && vp.fullscreen != Some(true) && vp.maximized != Some(true);
            if let Some(screen) = vp.monitor_size.filter(|s| s.is_finite() && s.min_elem() > 0.) {
                if normal && window.remember_geometry {
                    if first {
                        if let Some([x, y, w, h]) = window.geometry {
                            if w >= 960 && h >= 600 {
                                let size = egui::vec2(w as f32, h as f32).min(screen);
                                let pos = egui::vec2(x as f32, y as f32).max(egui::Vec2::ZERO).min(screen - size);
                                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos.to_pos2()));
                            }
                        }
                    } else if let (Some(outer), Some(inner)) = (vp.outer_rect, vp.inner_rect) {
                        if inner.width() >= 960. && inner.height() >= 600. {
                            self.state.settings.vlc_window.geometry = Some([outer.left().round() as i32,
                                outer.top().round() as i32, inner.width().round() as i32, inner.height().round() as i32]);
                        }
                    }
                }
                if normal && window.fit_video && !separate {
                    let snapshot = self.player.snapshot();
                    let snap = snapshot.read();
                    if self.fitted_video != Some(snap.token) && matches!(snap.state, PlaybackState::Playing | PlaybackState::Paused) {
                        let pixels = egui::vec2(snap.video_width as f32, snap.video_height as f32);
                        let token = snap.token;
                        drop(snap);
                        if let Some(size) = fit_window(pixels / ctx.pixels_per_point(), screen) {
                            self.fitted_video = Some(token);
                            tracing::debug!(token, "Fitting window to video");
                            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                        }
                    }
                }
            }
        }
        if !(vlc && window.tray || self.state.settings.valor_share.run_in_background && self.server_running()) {
            self.tray_icon.take();
            self.tray_show_id = None;
            self.tray_quit_id = None;
        } else if self.tray_icon.is_none() && self.tray_retry_at.is_none_or(|at| at <= std::time::Instant::now()) {
            self.tray_retry_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            let menu = tray_icon::menu::Menu::new();
            let show_item = tray_icon::menu::MenuItem::new("Open Valor", true, None);
            let quit_item = tray_icon::menu::MenuItem::new("Quit Valor", true, None);
            let _ = menu.append(&show_item);
            let _ = menu.append(&quit_item);
            self.tray_show_id = Some(show_item.id().clone());
            self.tray_quit_id = Some(quit_item.id().clone());
            let rgba = image::load_from_memory(include_bytes!("../../../assets/valor.png"))
                .ok()
                .map(|img| img.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).into_rgba8().into_raw());
            if let Some(rgba) = rgba.and_then(|rgba| tray_icon::Icon::from_rgba(rgba, 32, 32).ok()) {
                match tray_icon::TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip("Valor — left-click to open; right-click for Open or Quit")
                    .with_icon(rgba)
                    .build()
                {
                    Ok(tray) => {
                        self.tray_icon = Some(tray);
                        self.tray_retry_at = None;
                    }
                    Err(error) => tracing::warn!(%error, "Could not create Valor tray icon"),
                }
            }
        }
        if first && vlc && window.tray && window.start_in_tray && self.tray_icon.is_some()
            && self.tray_menu_events.is_some() && self.player.snapshot().read().path.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if vlc && !self.is_pip && !separate {
            let (token, playing, video) = {
                let snapshot = self.player.snapshot();
                let snap = snapshot.read();
                (snap.token, snap.state == PlaybackState::Playing, snap.video_width > 0 && snap.video_height > 0)
            };
            if minimized && !self.window_minimized && window.pause_minimized && playing && video {
                if let Err(error) = self.player.send(PlayerCommand::Pause { token }) {
                    tracing::warn!(token, %error, "Could not pause minimized video");
                }
            }
            if playing && self.focused_playback != Some(token) && (video || window.focus_mode != 0) {
                self.focused_playback = Some(token);
                if window.focus_mode < 2 && !minimized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }
        self.window_minimized = minimized;
        if ctx.input(|i| i.viewport().close_requested()) {
            self.close_window(ctx, true);
            return;
        }
        while let Some(ev) = self.tray_menu_events.as_ref().and_then(|rx| rx.try_recv().ok()) {
            if self.tray_show_id.as_ref() == Some(&ev.id) {
                Self::show_main_window(ctx);
            } else if self.tray_quit_id.as_ref() == Some(&ev.id) {
                self.request_quit(ctx);
                return;
            }
        }
        while let Some(ev) = self.tray_events.as_ref().and_then(|rx| rx.try_recv().ok()) {
            if matches!(
                ev,
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    ..
                } | tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
            ) {
                Self::show_main_window(ctx);
            }
        }
        while let Some(message) = self.ipc_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            if let crate::ipc::IpcMessage::Open(paths) = message {
                #[cfg(target_os = "macos")]
                if self.state.settings.skin_id == "vlc"
                    && (!self.state.settings.vlc_open.single_window || !self.state.settings.vlc_open.apply_from_fm)
                    && (self.music.has_queue() || !self.player.snapshot().read().queue.is_empty())
                {
                    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe)
                        .arg("--new-window").args(&paths).spawn()) {
                        Ok(mut child) => {
                            std::thread::spawn(move || { let _ = child.wait(); });
                            continue;
                        }
                        Err(error) => tracing::warn!(cause = ?error.kind(), "Opening files in current window after launch failed"),
                    }
                }
                let music_only = paths.iter().all(|p| valor_core::path_utils::audio_mime(p).is_some());
                if !paths.is_empty() { self.open_media_paths(paths); }
                if music_only {
                    self.state.selected_nav = NavItem::Music;
                    self.state.selected_folder = None;
                }
            }
            Self::show_main_window(ctx);
        }
    }

    fn process_library_scans(&mut self, ctx: &egui::Context) {
        let enabled = self.state.settings.vlc_open.use_library;
        let roots = folder_open::index_roots(enabled, &self.folders, &mut self.watches,
            &mut self.pending_scans, &self.scanning);
        for root in roots {
            if self.state.mount_sources.contains_key(root) { continue; }
            match self.watches.get(root) {
                Some(Ok(_)) => continue,
                Some(Err(retry)) if *retry > std::time::Instant::now() => continue,
                _ => {}
            }
            let tx = self.scan_tx.clone();
            let wake = ctx.clone();
            let path = root.clone();
            match valor_library::watcher::RootWatch::start(root.clone(), move || {
                let _ = tx.send(ScanUiEvent::Changed(path.clone()));
                wake.request_repaint();
            }) {
                Ok(watch) => { self.watches.insert(root.clone(), Ok(watch)); }
                Err(error) => {
                    tracing::warn!(%error, "Cannot start folder watcher");
                    let delay = std::time::Duration::from_secs(30);
                    self.watches.insert(root.clone(), Err(std::time::Instant::now() + delay));
                    ctx.request_repaint_after(delay);
                    self.pending_scans.insert(root.clone());
                }
            }
        }
        while let Ok(event) = self.scan_rx.try_recv() {
            match event {
                ScanUiEvent::Mounted(path, source, result) => self.accept_mount(path, source, result),
                ScanUiEvent::Changed(path) => {
                    if enabled { self.pending_scans.insert(path); }
                }
                ScanUiEvent::Progress(path, progress) => {
                    self.state.scan_status.insert(
                        path,
                        format!(
                            "Scanning: {} media files found · {} added/updated · {} errors",
                            progress.files_seen, progress.files_new, progress.errors_count
                        ),
                    );
                    if progress.files_new > 0
                        && self.last_scan_refresh.elapsed() >= std::time::Duration::from_millis(500)
                    {
                        self.refresh_scanned_items();
                        self.last_scan_refresh = std::time::Instant::now();
                    }
                }
                ScanUiEvent::Finished(path, result) => {
                    let cancelled = self.scanning.remove(&path)
                        .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed));
                    if cancelled && result.is_ok() {
                        self.state.scan_status.insert(path, "Scan stopped".into());
                        self.refresh_library_data();
                        ctx.request_repaint();
                        continue;
                    }
                    if let Some(root)=self.state.root_folders.iter_mut().find(|r| r.path==path) {
                        root.is_missing = result.is_err();
                    }
                    match result {
                        Ok(progress) => {
                            self.state.scan_status.insert(
                                path,
                                format!(
                                    "Scan complete · {} media files · {} added/updated · {} errors",
                                    progress.files_seen, progress.files_new, progress.errors_count
                                ),
                            );
                        }
                        Err(error) => {
                            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                            let message = if error.starts_with("Folder unavailable.") {
                                format!("“{name}” is unavailable.\nReconnect the drive or check this path.\n{}", path.display())
                            } else if error.starts_with("Folder access denied.") {
                                format!("Access denied for “{name}”.\nReview folder access in Settings → Permissions, then retry.\n{}", path.display())
                            } else {
                                format!("Couldn’t scan “{name}”.\n{error}\n{}", path.display())
                            };
                            self.state.status_toast = Some((message, std::time::Instant::now()));
                            self.state
                                .scan_status
                                .insert(path, format!("Scan failed: {error}"));
                            tracing::error!("Folder scan failed: {error}");
                        }
                    }
                    self.refresh_library_data();
                    self.refresh_exclusions();
                }
            }
            ctx.request_repaint();
        }
        for path in std::mem::take(&mut self.pending_scans) {
            if !self.folders.contains(&path) { continue; }
            if self.scanning.contains_key(&path) {
                self.pending_scans.insert(path);
            } else {
                self.start_scan(path);
            }
        }
        if !self.scanning.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn process_peer_updates(&mut self) {
        // Each poll carries its own completion, including timeout and failure.
        let mut cache_changed = false;
        while let Ok(msg) = self.server_rx.try_recv() {
            let msg = match msg {
                ServerWorkerMsg::Manual { server_id, connect, result } => {
                    if connect {
                        self.state.network_connecting_server = false;
                        self.state.connect_result = Some(result.is_ok());
                        self.state.network_connect_error = result.as_ref().err().cloned();
                    } else {
                        self.state.sync_results.insert(server_id.clone(), Some(result.is_ok()));
                    }
                    match result {
                        Ok(msg) => *msg,
                        Err(error) => ServerWorkerMsg::Error {server_id,error},
                    }
                }
                ServerWorkerMsg::Polled { id, base, session, result } => {
                    let Some(msg) = self.finish_poll(id, base, session, result) else { continue };
                    msg
                }
                msg => msg,
            };
            match msg {
                ServerWorkerMsg::Polled { .. } | ServerWorkerMsg::Manual { .. } => unreachable!(),
                ServerWorkerMsg::Delta { server_id, items, removed } => {
                    self.state.set_server_connected(&server_id, true);
                    if items.is_empty() && removed.is_empty() { continue; }
                    spawn_remote_thumbnail_cache(&items);
                    let active = self.state.active_server_id.as_ref() == Some(&server_id);
                    let removed = removed.into_iter().collect();
                    if active {
                        lan::merge_delta(&mut self.state.server_items, &server_id, items.clone(), &removed);
                    }
                    lan::merge_delta(&mut self.state.all_remote_items, &server_id, items, &removed);
                    if active {
                        let names = self.state.server_items.iter().map(|i| i.lib_name.as_str())
                            .collect::<std::collections::BTreeSet<_>>();
                        self.state.server_libraries = names.into_iter().map(|name|
                            valor_ui::shell_state::ServerLibraryItem {
                                id: name.into(), name: name.into(), kind: "mixed".into(),
                            }).collect();
                        if !self.state.server_libraries.iter().any(|lib|
                            Some(&lib.id) == self.state.active_server_lib_id.as_ref()) {
                            self.state.active_server_lib_id = self.state.server_libraries.first().map(|l| l.id.clone());
                        }
                    }
                    self.state.bump_data_revision();
                    cache_changed = true;
                }
                ServerWorkerMsg::Connected {
                    server,
                    libs,
                    first_lib_id,
                    items,
                    sync_all,
                } => {
                    if let Some(pos) = self
                        .state
                        .settings
                        .media_servers
                        .iter()
                        .position(|s| {
                            (!server.device_id.is_empty() && s.device_id == server.device_id)
                                || s.id == server.id
                                || s.base_url == server.base_url
                        })
                    {
                        self.state.settings.media_servers[pos] = server.clone();
                    } else {
                        self.state.settings.media_servers.push(server.clone());
                    }
                    // Successful poll: stamp last_seen (drives the
                    // 7-day cache purge) and remember this Valor
                    // device as found-on-LAN for the discovery phase.
                    let now_unix = chrono::Utc::now().timestamp();
                    if let Some(saved) = self
                        .state
                        .settings
                        .media_servers
                        .iter_mut()
                        .find(|s| s.id == server.id || (!server.device_id.is_empty() && s.device_id == server.device_id))
                    {
                        saved.last_seen_at = now_unix;
                        if !sync_all { self.lan.invalidate(&saved.id); }
                    }
                    // Sync-all replies must not jump the active server or
                    // rewrite settings N times — cache once per reply,
                    // settle flags only when the batch finishes.
                    self.state.persist_settings();
                    self.state.set_server_connected(&server.id, true);
                    spawn_remote_thumbnail_cache(&items);
                    if !sync_all {
                        self.state.active_server_id = Some(server.id.clone());
                        self.state.server_libraries = libs;
                        self.state.active_server_lib_id = first_lib_id;
                    }
                    if !sync_all || self.state.active_server_id.as_ref() == Some(&server.id) {
                        self.state.server_items = items.clone();
                    }
                    self.state.all_remote_items.retain(|r| r.server_id != server.id);
                    let mut seen_keys = std::collections::HashSet::new();
                    for it in items {
                        let k = if !it.fingerprint.is_empty() {
                            it.fingerprint.clone()
                        } else {
                            it.stream_url.clone()
                        };
                        if seen_keys.insert(k) {
                            self.state.all_remote_items.push(it);
                        }
                    }
                    cache_changed = true;
                    if !sync_all {
                        if self.state.server_edit_id.as_ref() == Some(&server.id) {
                            self.state.reset_server_form();
                        }
                        self.state.server_status = Some("Connected!".to_string());
                    }
                }
                ServerWorkerMsg::DetailReady { server_id, fingerprint, detail } => {
                    if let Some(it) = self.state.all_remote_items.iter_mut().find(|r| r.server_id == server_id && r.fingerprint == fingerprint) {
                        apply_detail_to_remote_item(it, &detail);
                    }
                    if let Some(it) = self.state.server_items.iter_mut().find(|r| r.server_id == server_id && r.fingerprint == fingerprint) {
                        apply_detail_to_remote_item(it, &detail);
                    }
                    cache_changed = true;
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                }
                ServerWorkerMsg::DetailReadyAndPlay {
                    request,
                    server_id,
                    fingerprint,
                    detail,
                    resume_secs,
                    fallback_url,
                } => {
                    if request != self.opening_token || self.opening_media.is_none() {continue;}
                    let mut resolved_url = fallback_url;
                    if let Some(it) = self.state.all_remote_items.iter_mut().find(|r| r.server_id == server_id && r.fingerprint == fingerprint) {
                        apply_detail_to_remote_item(it, &detail);
                        if !it.stream_url.is_empty() {
                            resolved_url = it.stream_url.clone();
                        }
                    }
                    if let Some(it) = self.state.server_items.iter_mut().find(|r| r.server_id == server_id && r.fingerprint == fingerprint) {
                        apply_detail_to_remote_item(it, &detail);
                    }
                    cache_changed = true;
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                    let (open_path, server_started) =
                        self.valor_open_url(std::path::Path::new(&resolved_url), resume_secs, Some("auto"));
                    let _ = self.player.send(PlayerCommand::Open {
                        paths: self.playback_paths(std::path::Path::new(&resolved_url), open_path),
                        start_index: 0,
                        start_position_secs: resume_secs,
                        origin: valor_player::OpenOrigin {
                            collection_id: None,
                        },
                        server_started,
                    });
                }
                ServerWorkerMsg::DetailFailed { request, title, error } => {
                    if request != self.opening_token || self.opening_media.is_none() {continue;}
                    self.opening_media = None;
        self.pending_leave_confirm = None;
                    self.player_error = Some(format!("VAL-101: Cannot play {title} — {error}"));
                    tracing::warn!("Server handshake/detail failed for {title}: {error}");
                }
                ServerWorkerMsg::LibraryItems {
                    server_id,
                    lib_id,
                    items,
                } => {
                    self.state.set_server_connected(&server_id, true);
                    self.state
                        .all_remote_items
                        .retain(|r| !(r.server_id == server_id && (lib_id.is_empty() || r.lib_id == lib_id)));
                    self.state.all_remote_items.extend(items.clone());
                    cache_changed = true;
                    if self.state.active_server_id.as_deref() == Some(server_id.as_str()) {
                        self.state.active_server_lib_id = Some(lib_id);
                        self.state.server_items = items;
                        self.state.server_status = None;
                    }
                }
                ServerWorkerMsg::Error { server_id, error: err } => {
                    self.state.set_server_connected(&server_id, false);
                    self.state.server_status = Some(format!("Error: {err}"));
                }
            }
        }
        if cache_changed {
            self.state.bump_data_revision();
            self.lan.cache(&self.state.all_remote_items);
        }
        if self.state.network_scanning_lan {
            let timed_out = self
                .state
                .network_lan_scan_started_at
                .map(|t| t.elapsed() > std::time::Duration::from_secs(3))
                .unwrap_or(false);
            if timed_out {
                self.state.network_scanning_lan = false;
                self.state.network_lan_scan_done = true;
                self.state.network_lan_scan_started_at = None;
                self.state.network_last_scan_peers = self.state.discovered_valor_peers.len();
                self.state.network_last_scan_secs = Some(3.0);
                self.state.network_last_scan_at = Some(std::time::Instant::now());
                self.lan.scan = self.lan.scan.wrapping_add(1);
            }
        }
        while let Ok((generation, peers, interfaces,error)) = self.lan_scan_rx.try_recv() {
            if generation != self.lan.scan { continue; }
            if error.is_some() && !self.lan.automatic_scan {
                self.state.status_toast=Some(("Discovery failed · Check Settings → Permissions".into(),std::time::Instant::now()));
            }
            self.state.lan_access_error=error;
            self.valor_share.refresh_lan_urls(&interfaces);
            self.state.share_server_url = self.valor_share.listen_url.clone();
            self.state.share_server_urls = filter_lan_only_urls(&self.valor_share.listen_urls);
            // Scan is the source of truth for a peer's address: match saved
            // servers by device_id and rewrite base_url (IP may have moved
            // via DHCP). Servers added by typing a URL have no device_id
            // until their first connect — backfill it here too, so the
            // *next* scan can match them even if the name/IP both change.
            // Cached remote items embed the old base_url in
            // stream_url/thumb_url, so rebase those as well, otherwise
            // the list shows the new IP but playback still hits the old.
            let mut updated_saved_ip = false;
            let mut rebases: Vec<(String, String)> = Vec::new();
            for p in &peers {
                if p.device_id.is_empty() {
                    continue;
                }
                let matched = self
                    .state
                    .settings
                    .media_servers
                    .iter_mut()
                    .find(|s| {
                        s.kind == "valor"
                            && ((!s.device_id.is_empty() && s.device_id == p.device_id)
                                || (s.device_id.is_empty()
                                    && s.base_url.trim_end_matches('/')
                                        == p.base_url.trim_end_matches('/')))
                    });
                if let Some(saved) = matched {
                    if saved.device_id.is_empty() {
                        saved.device_id = p.device_id.clone();
                        updated_saved_ip = true;
                    }
                    if saved.base_url.trim_end_matches('/') != p.base_url.trim_end_matches('/') {
                        rebases.push((saved.base_url.trim_end_matches('/').to_string(), p.base_url.trim_end_matches('/').to_string()));
                        self.lan.invalidate(&saved.id);
                        saved.base_url = p.base_url.clone();
                        updated_saved_ip = true;
                    }
                }
            }
            if updated_saved_ip {
                self.state.persist_settings();
            }
            if !rebases.is_empty() {
                let mut changed_cache = false;
                for (old, new) in &rebases {
                    self.player.network_changed(Some((old, new)));
                }
                for item in self.state.all_remote_items.iter_mut().chain(self.state.server_items.iter_mut()) {
                    for (old_b, new_b) in &rebases {
                        if let Some(rest) = item.stream_url.strip_prefix(old_b.as_str()).filter(|s| s.starts_with('/')) {
                            item.stream_url = format!("{new_b}{rest}");
                            changed_cache = true;
                        }
                        if let Some(t) = &item.thumb_url {
                            if let Some(rest) = t.strip_prefix(old_b.as_str()).filter(|s| s.starts_with('/')) {
                                item.thumb_url = Some(format!("{new_b}{rest}"));
                                changed_cache = true;
                            }
                        }
                    }
                }
                if changed_cache {
                    self.lan.cache(&self.state.all_remote_items);
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                }
            }
            self.state.discovered_valor_peers = peers
                .into_iter()
                .map(|p| valor_ui::shell_state::DiscoveredValorPeer {
                    device_id: p.device_id,
                    name: p.name,
                    base_url: p.base_url,
                    open_count: p.open_count,
                    protected_count: p.protected_count,
                })
                .collect();
            self.lan.prompts.update(&self.state.discovered_valor_peers,
                &self.state.settings.media_servers, self.lan.automatic_scan);
            self.state.network_scanning_lan = false;
            self.state.network_lan_scan_done = true;
            self.state.network_last_scan_peers = self.state.discovered_valor_peers.len();
            self.state.network_last_scan_secs = self
                .state
                .network_lan_scan_started_at
                .map(|t| t.elapsed().as_secs_f64());
            self.state.network_last_scan_at = Some(std::time::Instant::now());
            self.state.network_lan_scan_started_at = None;
        }
    }

    fn sync_share_server(&mut self, ctx: &egui::Context) {
        let enabled_rules_count = self
            .state
            .settings
            .valor_share
            .rules
            .iter()
            .filter(|r| r.enabled)
            .count();
        let share_sig = (
            self.state.data_revision,
            self.state.settings.valor_share.enabled,
            self.state.settings.valor_share.private_sharing,
            self.state.settings.valor_share.client_compatibility,
            self.state.settings.valor_share.port,
            (self.state.settings.valor_share.rules.len(), enabled_rules_count),
            self.items.len(),
            self.positions.len(),
        );
        let share_sig_id = egui::Id::unique("valor_share_sync_sig");
        let prev_share_sig = ctx.data_mut(|d| {
            d.get_temp::<(u64, bool, bool, bool, u16, (usize, usize), usize, usize)>(share_sig_id)
        });
        if prev_share_sig != Some(share_sig) {
            ctx.data_mut(|d| d.insert_temp(share_sig_id, share_sig));
            self.refresh_share_catalog();
            self.state.share_server_url = self.valor_share.listen_url.clone();
            self.state.share_server_urls = filter_lan_only_urls(&self.valor_share.listen_urls);
        }
    }
}

impl eframe::App for ValorShellApp {
    fn on_exit(&mut self, _gl: Option<&egui_glow::glow::Context>) {
        #[cfg(target_os = "macos")]
        playback_priority::stop();
        if self.state.settings.skin_id == "vlc" && self.state.settings.vlc_window.remember_geometry {
            self.state.persist_settings();
        }
        // mpv_render_context_free deletes GL objects. Both renderers must be
        // released here while eframe still owns the current graphics context.
        self.sound.flush(&mut self.state);
        if let Some(prefs) = &mut self.file_preferences { prefs.flush(&self.db); }
        self.state.flush_pending_settings();
        self.hero_preview.shutdown();
        self.trakt_presence.shutdown(self.state.settings.trakt_access_token.trim());
        self.player.shutdown(std::time::Duration::from_millis(300));
    }

    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if raw.hovered_files.is_empty() && raw.dropped_files.is_empty() { return; }
        unsafe extern "C" {
            fn valor_finder_position(x: *mut f64, y: *mut f64) -> bool;
        }
        let (mut x, mut y) = (0., 0.);
        // AppKit runs on the UI thread. Both outputs are valid for this call.
        if unsafe { valor_finder_position(&mut x, &mut y) } {
            let pos = egui::pos2(x as f32, y as f32) / ctx.zoom_factor();
            raw.events.push(egui::Event::PointerMoved(pos));
        }
        if !raw.hovered_files.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    // eframe skips ui() for hidden windows. Keep tray actions, discovery,
    // catalog changes and peer polling on the same scheduled logic loop.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.quit_requested { return; }
        valor_player::disk_cache::configure_media_tls(&self.state.settings);
        #[cfg(target_os = "macos")]
        mac_window::opacity(_frame, &self.state.settings, self.is_pip);
        self.handle_window_events(ctx);
        #[cfg(target_os = "macos")]
        self.update_lastfm(ctx);
        if let Some(key) = self.remote.poll(self.state.settings.vlc_remote, ctx) {
            let (token, state) = {
                let snapshot = self.player.snapshot();
                let snap = snapshot.read();
                (snap.token, snap.state.clone())
            };
            if matches!(state, PlaybackState::Playing | PlaybackState::Paused) {
                let command = match key {
                    2 => PlayerCommand::Next { token },
                    3 => PlayerCommand::Prev { token },
                    _ => PlayerCommand::Toggle { token },
                };
                if let Err(error) = self.player.send(command) {
                    tracing::warn!(token, key, %error, "Remote transport command failed");
                }
            } else if self.music.has_queue() {
                self.music.transport_key(key);
            }
        }
        #[cfg(target_os = "macos")]
        self.check_other_audio(ctx);
        self.music.set_mixer_role((self.state.settings.skin_id == "vlc")
            .then_some(self.state.settings.vlc_window.media_role));
        self.poll_folder_open();
        if let Some(message) = self.diagnostic_log.update(&self.state.settings) {
            self.state.status_toast = Some((message.clone(), std::time::Instant::now()));
            self.player_ui.playback_notice = Some((message, std::time::Instant::now() + std::time::Duration::from_secs(4)));
        }
        self.update_permissions(ctx);
        if self.quit_requested { return; }
        // eframe may skip ui() entirely while the window is minimized.
        self.player.pump();
        self.track_popup.update(ctx, &self.state.settings, &self.player.snapshot().read(), &self.music);
        if ctx.input(|i| i.viewport().minimized.unwrap_or(false) || !i.viewport().visible().unwrap_or(true)) {
            self.was_focused = false;
            let state = self.player.snapshot().read().state;
            self.update_playback_power(state);
            if matches!(state, PlaybackState::Playing | PlaybackState::Seeking | PlaybackState::Loading | PlaybackState::Buffering) {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        self.poll_download(ctx);
        self.player_ui.downloading = self.state.downloading;
        self.player_ui.download_is_resumable = self.download.as_ref().is_some_and(|job| job.resumable);
        self.player_ui.download_message.clone_from(&self.state.download_message);
        self.update_mounts(ctx);
        self.process_library_scans(ctx);
        self.process_peer_updates();
        self.sync_share_server(ctx);
        if !self.state.settings.valor_share.enabled {
            self.state.companion_enabled = false;
        }
        if !self.state.companion_enabled {
            self.state.companion_pin.clear();
        } else if self.state.companion_pin.is_empty() {
            self.state.companion_pin = crate::valor_share::generate_random_hex(5).to_uppercase();
        }
        let code = self.state.active_sync_room.as_ref().filter(|r| r.is_host)
            .map(|r| r.room_code.as_str()).unwrap_or("");
        let enabled = self.state.settings.valor_share.enabled && (self.state.companion_enabled || !code.is_empty());
        if enabled { ctx.request_repaint_after(std::time::Duration::from_millis(200)); }
        if (enabled && self.companion_tick.is_none_or(|t| t.elapsed().as_millis() >= 150))
            || (!enabled && self.companion_tick.is_some()) {
            self.companion_tick = enabled.then(std::time::Instant::now);
            let snap = self.player.snapshot().read().clone();
            if let Some(dispatch) = self.valor_share.companion_tick(&self.state.companion_pin, if enabled {code} else {""}, &snap) {
                dispatch.finish(|command| self.player.send(command).is_ok());
            }
        }
        self.poll_lan_servers(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        valor_ui::skins::vlc::languages::select(&self.state.settings.vlc_language);
        valor_ui::icons::Icon::set_theme(ui.ctx(), &self.state.settings.skin_id);
        if self.quit_requested { return; }
        self.track_popup.show(ui.ctx(), &self.state.settings);
        if self.confirm_quit {
            match stream_ui::confirm_quit(ui.ctx()) {
                Some(true) => self.request_quit(ui.ctx()),
                Some(false) => self.confirm_quit = false,
                None => {}
            }
            return;
        }
        self.state.flush_settings_on_leave();
        if ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("vlc_pick_skin"))) == Some(true)
            && self.state.settings.skin_id == "vlc" {
            if let Some(path) = rfd::FileDialog::new().add_filter("Valor skin", &["json"]).pick_file() {
                use std::io::Read;
                let error_id = egui::Id::unique("vlc_skin_error");
                let load = || {
                    if !path.is_file() { return Err("Select a regular JSON file"); }
                    let mut bytes = Vec::new();
                    std::fs::File::open(&path).and_then(|f| f.take(262145).read_to_end(&mut bytes))
                        .map_err(|error| {
                            tracing::warn!(cause = ?error.kind(), "Could not read VLC skin");
                            "Cannot read skin file"
                        })?;
                    valor_ui::skins::vlc::tokens::import_colors(&bytes,
                        path.file_name().and_then(|v| v.to_str()).unwrap_or("Valor skin"))
                };
                match load() {
                    Ok(skin) => {
                        ui.data_mut(|d| d.remove::<String>(error_id));
                        self.state.settings.vlc_skin = skin;
                        self.state.persist_settings();
                        tracing::info!("Imported VLC skin palette");
                    }
                    Err(reason) => {
                        tracing::warn!(reason, "Rejected VLC skin");
                        ui.data_mut(|d| d.insert_temp(error_id, reason.to_owned()));
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        if ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("vlc_log_browse"))) == Some(true) {
            let html = self.state.settings.vlc_log.log_format_idx == 1;
            let name = if html { "Valor.html" } else { "Valor.log" };
            if let Some(file) = rfd::FileDialog::new().set_file_name(name).save_file() {
                if let Some(path) = file.to_str() {
                    self.state.settings.vlc_log.log_file = path.into();
                    self.state.persist_settings();
                }
            }
        }
        if ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("vlc_open_config"))) == Some(true) {
            tracing::debug!("Opening Valor configuration folder");
            let result = valor_core::settings::Settings::config_path()
                .map_err(|_| std::io::ErrorKind::NotFound)
                .and_then(|file| reveal_config_folder(&file, open_url_in_browser).map_err(|e| e.kind()));
            if let Err(cause) = result {
                self.persistence_error("Could not open configuration folder", cause);
            }
        }
        if ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("vlc_timeshift_browse"))) == Some(true) {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                if let Some(folder) = path.to_str() {
                    self.state.settings.vlc_timeshift_folder = folder.into();
                    self.state.persist_settings();
                } else {
                    self.state.notices.push(("error", "Choose a folder with a UTF-8 name.".into(), std::time::Instant::now()));
                }
            }
        }
        if let Some(recording) = ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("vlc_capture_folder_request"))) {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                if let Some(folder) = path.to_str() {
                    let capture = &mut self.state.settings.vlc_capture;
                    if recording { capture.recording_folder = folder.into(); }
                    else { capture.folder = folder.into(); }
                    self.state.persist_settings();
                } else {
                    tracing::warn!("Capture directory is not UTF-8");
                    self.state.notices.push(("error", "Choose a folder with a UTF-8 name.".into(), std::time::Instant::now()));
                }
            }
        }
        let active_token = self.player.snapshot().read().token;
        if let Some(message) = self.capture.poll(ui.ctx(), active_token) {
            self.player_ui.playback_notice = Some((message.into(), std::time::Instant::now() + std::time::Duration::from_secs(3)));
        }
        ShellRenderer::new(&self.tokens, &self.icons).show_notices(ui, &mut self.state);
        if self.updates.show(ui.ctx(), &mut self.state) {
            self.request_quit(ui.ctx());
            return;
        }
        self.player.set_network_cache(self.state.settings.network_cache);
        if let Some(stream) = &self.network.stream {
            stream.set_network_cache(self.state.settings.network_cache);
        }
        let casting = self.state.cast_snapshot.device.is_some();
        self.sound.update(ui.ctx(), &self.player, &mut self.state);
        self.handle_media_input(ui.ctx());
        ui.ctx().all_styles_mut(|s| {
            s.interaction.tooltip_delay = 31_536_000.;
            s.interaction.tooltip_grace_time = 0.;
        });
        let ctx = ui.ctx().clone();
        // Route Escape before preparing playback, fullscreen or page shortcuts can see it.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            let handled = if egui::Popup::is_any_open(&ctx) {
                egui::Popup::close_all(&ctx);
                true
            } else {
                self.file_dialog.take().is_some() || self.matcher.take().is_some()
                    || self.music.dismiss_dialog() || self.state.dismiss_overlay(&ctx)
            };
            if handled {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                ctx.request_repaint();
            }
        }
        // Clear the entire client area, including strips outside a panel's
        // previous clip rectangle during a resize or layout change.
        let viewport = ctx.input(|i| i.viewport_rect());
        ctx.layer_painter(egui::LayerId::background())
            .with_clip_rect(viewport)
            .rect_filled(viewport, 0., egui::Color32::BLACK);
        let previous = ctx.data_mut(|d| {
            let id = egui::Id::unique("valor_client_bounds");
            let old = d.get_temp::<egui::Rect>(id);
            d.insert_temp(id, viewport);
            old
        });
        if previous != Some(viewport) {
            ctx.request_repaint();
        }
        // Process pending cast actions from UI
        let cast_actions: Vec<_> = std::mem::take(&mut self.state.cast_actions);
        for ca in cast_actions {
            use valor_ui::cast_ui::CastUiAction;
            match ca {
                CastUiAction::Rescan => self.cast.rescan(),
                CastUiAction::ChooseVideo { device_id } => {
                    if let Some(path) = rfd::FileDialog::new().set_title("Choose a video to cast")
                        .add_filter("Video", &["mp4","mkv","mov","avi","webm","m4v","ts","wmv","mpeg","mpg"])
                        .pick_file() {
                        self.state.cast_target_path = Some(path.clone());
                        self.state.cast_target_start_secs = 0.;
                        self.cast.start_cast(device_id, path, 0., self.state.settings.cast_preferences(),
                            self.state.settings.default_audio_lang.clone(), self.state.settings.default_sub_lang.clone());
                    }
                }
                CastUiAction::AddManual { ip, name, protocol } => {
                    self.cast.add_manual_device(&ip, (!name.is_empty()).then_some(name), protocol);
                }
                CastUiAction::StartCast { device_id, path, start_secs } => {
                    self.cast.start_cast(
                        device_id,
                        path,
                        start_secs,
                        self.state.settings.cast_preferences(),
                        self.state.settings.default_audio_lang.clone(),
                        self.state.settings.default_sub_lang.clone(),
                    );
                }
                CastUiAction::SwitchDevice { device_id } => {
                    self.cast.switch_device(device_id, self.state.settings.cast_preferences());
                }
                CastUiAction::TogglePlayPause => self.cast.toggle_play_pause(),
                CastUiAction::Seek(s) => self.cast.seek(s),
                CastUiAction::SetVolume(v) => self.cast.set_volume(v),
                CastUiAction::ToggleMute => self.cast.toggle_mute(),
                CastUiAction::ToggleLoop => self.cast.toggle_loop(),
                CastUiAction::SelectAudio(idx) => {
                    self.cast.select_audio(idx, self.state.settings.cast_preferences());
                }
                CastUiAction::SelectSubtitle(idx) => {
                    self.cast.select_subtitle(idx, self.state.settings.cast_preferences());
                }
                CastUiAction::ContinueHere => {
                    if let Some((path, pos)) = self.cast.disconnect() {
                        let _ = self.player.send(PlayerCommand::Open {
                            paths: self.expand_single(vec![path]),
                            start_index: 0,
                            start_position_secs: pos,
                            origin: valor_player::OpenOrigin::default(),
                server_started: false,
                        });
                    }
                }
                CastUiAction::Disconnect => {
                    let _ = self.cast.disconnect();
                    self.state.cast_snapshot = self.cast.snapshot();
                    self.state.cast_modal_open = false;
                    self.state.cast_target_path = None;
                    ctx.request_repaint();
                    break;
                }
                CastUiAction::SavePrefs => {
                    self.state.persist_settings();
                }
            }
        }
        let cast_active = self.state.cast_modal_open || self.state.tour.active() || (self.state.in_settings() && valor_ui::settings_page::SETTINGS_CATEGORIES.get(self.state.settings_section).is_some_and(|tab|tab.id=="permissions"))
            || self.state.cast_snapshot.scanning
            || self.state.cast_snapshot.device.is_some();
        // When a cast is active, polling every frame cloned the whole
        // device list + snapshot (tracks vectors included) on every egui
        // repaint — that alone could peg a core during playback at 60fps.
        // Throttle to ~4 Hz even when active; position updates don't need
        // to be frame-accurate in the picker UI.
        let cast_ts_id = egui::Id::unique("valor_cast_poll_ts");
        if cast_active {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let refresh_cast = ctx.data_mut(|d| {
            let now = std::time::Instant::now();
            let interval = if cast_active {
                std::time::Duration::from_millis(250)
            } else {
                std::time::Duration::from_secs(1)
            };
            match d.get_temp::<std::time::Instant>(cast_ts_id) {
                Some(t) if now.duration_since(t) < interval => false,
                _ => {
                    d.insert_temp(cast_ts_id, now);
                    true
                }
            }
        });
        if refresh_cast {
            if let Some(devices) = self.cast.try_devices() {
                self.state.cast_devices = devices;
            }
            if let Some(snapshot) = self.cast.try_snapshot() {
                if self.state.settings.skin_id == "vlc" && !self.state.settings.vlc_cast.play_locally
                    && snapshot.stage == valor_cast::CastPrepStage::Playing
                    && (self.state.cast_snapshot.stage != snapshot.stage || self.state.cast_snapshot.media_path != snapshot.media_path)
                {
                    let local = self.player.snapshot().read().clone();
                    if local.state == PlaybackState::Playing && local.path.is_some() && local.path == snapshot.media_path {
                        if let Err(error) = self.player.send(PlayerCommand::Pause { token: local.token }) {
                            tracing::warn!(token = local.token, "Could not pause local playback during cast");
                            self.player_error = Some(error);
                        }
                    }
                }
                self.state.cast_snapshot = snapshot;
            }
            if let Some(caps) = self.cast.detected_encoders() {
                self.state.available_encoders.clone_from(caps);
            }
        }

        let dialog_theme = (self.state.settings.skin_id == "vlc").then(|| {
            use valor_ui::skins::vlc::tokens::{VlcPalette,raw};
            let accent = self.state.settings.vlc_player_accent.map(|[r,g,b]| egui::Color32::from_rgb(r,g,b)).unwrap_or(raw::DARK_ACCENT_MAIN);
            VlcPalette::custom(&ctx,&self.state.settings.vlc_appearance,accent,&self.state.settings.vlc_skin).tokens
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("vlc_dialog_theme"),dialog_theme));
        self.poll_clipboard(&ctx);
        self.poll_network(ui);
        let archive_overlay = self.network.archive.is_some()
            .then(|| valor_ui::hero_preview::take_overlay(&ctx)).flatten();
        self.poll_torrent_ui(&ctx);
        let is_focused = ctx.input(|i| i.viewport().focused.unwrap_or(true)
            && !i.viewport().minimized.unwrap_or(false));
        if is_focused && !self.was_focused {
            Self::refresh_skin_layouts(&mut self.state);
            ctx.request_repaint();
        }
        if self.is_fullscreen && !self.was_focused && is_focused && !detached::enabled(&ctx, &self.state.settings) {
            let viewport_is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if !viewport_is_fullscreen {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        }
        if casting != self.state.cast_snapshot.device.is_some() {
            self.state.notify(if casting { "Device disconnected" } else { "Device connected" }, "Valor Cast");
        }
        self.was_focused = is_focused;
        while let Ok((service_id, generation, status)) = self.api_check_rx.try_recv() {
            if self.api_check_generation.get(&service_id) != Some(&generation) { continue; }
            if !self.state.api_connection_checking.remove(&service_id) { continue; }
            let Ok(status) = status else {
                self.disconnect_trakt(true);
                continue;
            };
            self.state.api_connection_status.insert(service_id, status);
            self.state.bump_data_revision();
        }
        if self.state.history_ui.trakt.syncing || !self.state.history_ui.trakt.pending.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        while let Ok(ev) = self.trakt_rx.try_recv() {
            match ev {
                valor_ui::history::trakt::TraktSyncEvent::RatingsUpdated(ratings) => {
                    self.state.trakt_ratings = ratings;
                    self.state.bump_data_revision();
                }
                other => {
                    let success = matches!(&other, valor_ui::history::trakt::TraktSyncEvent::MarkSucceeded { .. });
                    self.state.history_ui.cached_snapshot = None;
                    let error = self.state.history_ui.trakt.apply_event(other);
                    if let Some(err_msg) = error.or_else(|| success.then(|| "Synced to Trakt".into())) {
                        self.state.notify(if success { "Marked watched" } else { "Trakt sync failed" }, err_msg);
                    }
                }
            }
        }
        while let Ok((key, finished, info_opt)) = self.tmdb_rx.try_recv() {
            if finished {
                self.state.tmdb_pending.remove(&key);
                self.state.bump_data_revision();
            }
            if let Some(info) = info_opt {
                // Store under the canonical key so a fetch triggered by a
                // library card is found again from the detail page or the
                // player, whatever shape their series key has.
                let canon = valor_ui::shell_state::ShellState::tmdb_cache_key(&key);
                let canon = if canon.is_empty() { key } else { canon };
                if self.confirmed_series.get(&canon).is_some_and(|&id| id != info.tmdb_id) { continue; }
                self.state.tmdb_series_cache.insert(canon, info);
                // Nudge the UI so the series page swaps the offline placeholder
                // for the fetched overview even if the user is already viewing it.
                self.state.bump_data_revision();
            }
        }
        while let Ok((fp, tmdb_id, genres, vote, details)) = self.telemetry_rx.try_recv() {
            if self.state.tmdb_library_details.get(&fp).is_some_and(|old| old.tmdb_id == tmdb_id && old.fetched_at > details.fetched_at) { continue; }
            if self.state.media_telemetry.get(&fp).and_then(|t| t.tmdb_id).is_some_and(|id| id != tmdb_id) { continue; }
            let raw = match serde_json::to_string(&details) {
                Ok(raw) => raw,
                Err(error) => {
                    tracing::warn!(%error, "Could not serialize title details");
                    continue;
                }
            };
            if let Err(error) = self.db.save_tmdb_details(&fp, tmdb_id, &genres, vote, &raw) {
                tracing::warn!(%error, "Could not save title details");
                continue;
            }
            self.state.tmdb_library_details.insert(fp.clone(), details.clone());
            if valor_core::network_history::is_network(&fp) {
                self.rebuild_network_tiles();
            }
            self.state.bump_data_revision();
            let entry = self.state.media_telemetry.entry(fp.clone()).or_insert_with(|| valor_core::models::MediaTelemetry {
                fingerprint: fp.clone(),
                ..Default::default()
            });
            entry.tmdb_id = Some(tmdb_id);
            entry.genres = genres;
            entry.vote_average = vote;
            // Adopt the match into the in-memory item immediately, so
            // tab placement (Movies vs Videos, Series grouping) is
            // correct this frame instead of next rescan.
            let is_tv = details.media_type.eq_ignore_ascii_case("tv");
            if let Some(item) = self.items.iter_mut().find(|it| it.fingerprint == fp) {
                if is_tv {
                    let series_title = if details.name.trim().is_empty() {
                        item.series_id.clone().unwrap_or_else(|| item.title.clone())
                    } else {
                        details.name.clone()
                    };
                    let ov = valor_core::models::MetadataOverride {
                        fingerprint: fp.clone(),
                        title: Some(series_title.clone()),
                        year: details.release_year.parse().ok(),
                        series_title: Some(series_title),
                        season_number: item.season_number,
                        episode_number: item.episode_number,
                        updated_at: chrono::Utc::now(),
                    };
                    valor_ui::view_models::accept_override_locally(item, &ov);
                    self.state.tmdb_overrides.insert(fp.clone(), ov);
                } else {
                    let ov = valor_core::models::MetadataOverride {
                        fingerprint: fp.clone(),
                        title: Some(if details.name.trim().is_empty() { item.title.clone() } else { details.name.clone() }),
                        year: details.release_year.parse().ok(),
                        series_title: None,
                        season_number: None,
                        episode_number: None,
                        updated_at: chrono::Utc::now(),
                    };
                    valor_ui::view_models::accept_override_locally(item, &ov);
                    self.state.tmdb_overrides.insert(fp.clone(), ov);
                    if item.series_id.is_some() && item.season_number.is_none() && item.episode_number.is_none() {
                        item.series_id = None;
                    }
                }
            }
        }
        while let Ok(recs) = self.recs_rx.try_recv() {
            let total_time_secs: f64 = self
                .state
                .media_telemetry
                .values()
                .map(|t| t.time_spent_secs)
                .sum();
            if total_time_secs >= 30.0 * 3600.0 {
                self.state.tmdb_recommendations = recs;
            } else {
                self.state.tmdb_recommendations.clear();
            }
        }
        while let Ok(res) = self.bookmark_sync_rx.try_recv() {
            if self.player_ui.bookmark_fingerprint.as_deref() == Some(res.fingerprint.as_str())
                && self.player_ui.bookmark_tmdb.is_none_or(|id| res.tmdb_id == Some(id)) {
                if res.tmdb_rating.is_some() {
                    self.player_ui.active_tmdb_rating = res.tmdb_rating;
                }
                if let Some(id) = res.tvdb_id {
                    if let Err(error) = self.db.set_kv(&format!("tvdb/{}", res.fingerprint), &id.to_string()) {
                        tracing::warn!(%error, "Could not cache TVDB identifier");
                    }
                }
                self.player_ui.no_outro = res.no_outro;
                if res.tidb_synced {
                    self.player_ui.active_tidb_synced = true;
                }
                let mut changed = false;
                for bm in res.bookmarks {
                    if bm.id.starts_with("tidb-") || bm.id.starts_with("introdb-") {
                        if let Some(old) = self.player_ui.bookmarks.iter_mut().find(|b| b.id == bm.id) {
                            if (old.start_secs, old.end_secs) != (bm.start_secs, bm.end_secs) {
                                if let Err(error) = self.db.save_bookmark(&bm) {
                                    tracing::warn!(%error, "Could not save synchronized bookmark");
                                    continue;
                                }
                                *old = bm;
                                changed = true;
                            }
                            continue;
                        }
                    }
                    let dup = self.player_ui.bookmarks.iter().any(|existing| {
                        existing.id == bm.id
                            || (existing.category.eq_ignore_ascii_case(&bm.category)
                                && (existing.start_secs - bm.start_secs).abs() < 2.0)
                    });
                    if !dup {
                        if let Err(error) = self.db.save_bookmark(&bm) {
                            tracing::warn!(%error, "Could not save synchronized bookmark");
                            continue;
                        }
                        self.player_ui.bookmarks.push(bm);
                        changed = true;
                    }
                }
                if changed {
                    self.player_ui
                        .bookmarks
                        .sort_by(|a, b| a.start_secs.total_cmp(&b.start_secs));
                }
            }
        }

        while let Ok(msg) = self.sync_rx.try_recv() {
            match msg {
                SyncWorkerMsg::Joined { host_base_url, room } => {
                    self.state.network_sync_room_error = None;
                    let stream_url = room.stream_path.clone();
                    self.state.active_sync_room = Some(valor_ui::shell_state::SyncPlayRoomState {
                        host_base_url,
                        room_code: room.room_code,
                        title: room.title,
                        stream_url: stream_url.clone(),
                        is_host: false,
                        position_secs: room.position_secs,
                        is_playing: room.is_playing,
                        participants: room.participants,
                    });
                    if stream_url.starts_with("http://") || stream_url.starts_with("https://") {
                        // SyncPlay guests get the same Auto + resume
                        // treatment as a normal remote open; the room
                        // position is the media time to start at.
                        let start = room.position_secs.max(0.0);
                        let (open_path, server_started) =
                            self.valor_open_url(&PathBuf::from(stream_url), start, Some("auto"));
                        let _ = self.player.send(PlayerCommand::Open {
                            paths: vec![open_path],
                            start_index: 0,
                            start_position_secs: start,
                            origin: valor_player::OpenOrigin::default(),
                            server_started,
                        });
                    }
                }
                SyncWorkerMsg::PollDone => self.lan.sync_play_pending = false,
                SyncWorkerMsg::StateUpdated(room) => {
                    if let Some(ref mut active) = self.state.active_sync_room {
                        if active.room_code == room.room_code {
                            active.position_secs = room.position_secs;
                            active.is_playing = room.is_playing;
                            active.participants = room.participants;
                            if !active.is_host {
                                let snap = self.player.snapshot().read().clone();
                                if snap.state != PlaybackState::Idle {
                                    let is_local_playing = snap.state == PlaybackState::Playing;
                                    if is_local_playing != room.is_playing {
                                        if room.is_playing {
                                            let _ = self.player.send(PlayerCommand::Play { token: snap.token });
                                        } else {
                                            let _ = self.player.send(PlayerCommand::Pause { token: snap.token });
                                        }
                                    }
                                    if (snap.position_secs - room.position_secs).abs() > 1.8 {
                                        let _ = self.player.send(PlayerCommand::Seek {
                                            token: snap.token,
                                            seconds: room.position_secs.max(0.0),
                                            exact: false,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                SyncWorkerMsg::InviteSent(msg) => {
                    self.state.status_toast = Some((msg, std::time::Instant::now()));
                }
                SyncWorkerMsg::Error(err) => {
                    self.state.network_sync_room_error = Some(err);
                }
            }
        }
        if self.last_sync_poll.elapsed() >= std::time::Duration::from_millis(900) {
            self.last_sync_poll = std::time::Instant::now();
            if self.state.pending_sync_invite.is_none() {
                if let Some(inv) = self.valor_share.take_pending_invites().into_iter().next() {
                    self.state.pending_sync_invite = Some(valor_ui::shell_state::SyncPlayInvite {
                        host_base_url: inv.host_base_url,
                        from_name: inv.from_name,
                        room_code: inv.room_code,
                        title: inv.title,
                        stream_url: inv.stream_path,
                        position_secs: inv.position_secs,
                    });
                }
            }
            if let Some(ref mut active) = self.state.active_sync_room {
                if active.is_host {
                    let snap = self.player.snapshot().read().clone();
                    if snap.state != PlaybackState::Idle {
                        active.position_secs = snap.position_secs;
                        active.is_playing = snap.state == PlaybackState::Playing;
                    }
                    if let Some(mut room) = self.valor_share.get_sync_room(&active.room_code) {
                        room.position_secs = active.position_secs;
                        room.is_playing = active.is_playing;
                        room.updated_at_ms = chrono::Utc::now().timestamp_millis();
                        active.participants = room.participants.clone();
                        let guests = self.valor_share.mobile_guests(&active.room_code);
                        active.participants.extend((1..=guests).map(|n| format!("iPhone {n}")));
                        self.valor_share.upsert_sync_room(room);
                    }
                } else if !self.lan.sync_play_pending {
                    self.lan.sync_play_pending = true;
                    let host = active.host_base_url.clone();
                    let code = active.room_code.clone();
                    let tx = self.sync_tx.clone();
                    std::thread::spawn(move || {
                        if let Ok(room) = crate::valor_share::sync_play_state(&host, &code) {
                            let _ = tx.send(SyncWorkerMsg::StateUpdated(room));
                        }
                        let _ = tx.send(SyncWorkerMsg::PollDone);
                    });
                }
            }
        }

        if self.last_token_setting != self.state.settings.tmdb_api_key
            || self.last_tmdb_enabled != self.state.settings.tmdb_enabled
        {
            self.last_tmdb_enabled = self.state.settings.tmdb_enabled;
            self.last_token_setting = self.state.settings.tmdb_api_key.clone();
            self.tmdb_token = load_tmdb_token(&self.last_token_setting);
            self.state.tmdb_external_key = self.last_token_setting.trim().is_empty() && !self.tmdb_token.is_empty();
            if !self.last_tmdb_enabled { self.tmdb_token.clear(); }
            self.state.movie_logos = None;
            self.last_detail_request = None;
            self.state.tmdb_pending.clear();
            self.state.tmdb_attempted_at.clear();
            self.state.bump_data_revision();
            if !self.tmdb_token.is_empty() {
                let match_items: Vec<_> = if self.state.library_cache.active_items.is_empty() {
                    self.state.network_tiles.values().cloned().chain(self.items.iter().cloned()).collect()
                } else {
                    self.state.library_cache.active_items.iter().cloned().collect()
                };
                self.refresh_matches(match_items);
            }
        }

        {
            self.prioritize_open_movie(&ctx);
            let tmdb_usable = !self.tmdb_token.is_empty();
            if tmdb_usable {
            if self.last_backfill.elapsed().as_secs() >= 45 {
                self.last_backfill = std::time::Instant::now();
                // Candidates: classified Movie/Series, PLUS feature-length
                // OtherMedia with a clean title. The classifier now
                // promotes those to Movie, but rows cached before that
                // fix (and files under 5 MiB the scan skipped are never
                // here) still need a pass; the resolver re-classifies
                // and skips true clips/captures on its own via
                // classify_media_item_with_overrides.
                let backfill_source: &[valor_core::models::MediaItem] = if self.state.library_cache.active_items.is_empty() {
                    &self.items
                } else {
                    self.state.library_cache.active_items.as_slice()
                };
                let missing = backfill_source.iter().filter(|item| {
                    if item.is_missing { return false; }
                    if self.has_cached_match(&item.fingerprint) {
                        return false;
                    }
                    match valor_ui::view_models::classify_media_item_with_overrides(item, &self.state.tmdb_overrides) {
                        valor_ui::view_models::MediaCategory::OtherMedia => {
                            item.duration >= 2400.0
                                && !item.title.trim().is_empty()
                                && item.title.chars().any(|c| c.is_alphabetic())
                        }
                        _ => true,
                    }
                }).cloned().collect::<Vec<_>>();
                if !missing.is_empty() { self.refresh_matches(missing); }
            }
            let now_unix = chrono::Utc::now().timestamp();
            let detail = self.network.archive.as_ref().and_then(|a| a.selection()).or(self.state.netflix_detail.as_ref());
            let open_series = detail.and_then(|d| d.series.clone()).or_else(|| self.state.selected_series.clone());
            let open_season = detail.and_then(|d| d.season).or(self.state.selected_series_season);
            let tmdb_sig = (self.state.data_revision, self.items.len() + self.state.all_remote_items.len() + self.state.network_tiles.len(), open_series.clone(), open_season, now_unix / 60);
            let tmdb_sig_id = egui::Id::unique("valor_tmdb_series_scan_sig");
            let should_scan = ctx.data(|d| d.get_temp::<(u64, usize, Option<String>, Option<u32>, i64)>(tmdb_sig_id)) != Some(tmdb_sig.clone());
            if should_scan {
                ctx.data_mut(|d| d.insert_temp(tmdb_sig_id, tmdb_sig));
                let catalog = &self.state.library_cache.active_items;
                let source_items: &[valor_core::models::MediaItem] = if catalog.is_empty() { &self.items } else { catalog.as_slice() };
                let mut series_cards = valor_ui::view_models::build_series_card_view_models(
                    source_items,
                    &self.positions,
                    &self.state.tmdb_overrides,
                );
                if let Some(card) = self.network.archive.as_ref().and_then(|a| a.selected_series()) {
                    series_cards.insert(0, card.clone());
                }
                series_cards.sort_by_key(|c| open_series.as_ref() != Some(&c.series_key));
                for card in series_cards {
                    let open = open_series.as_ref() == Some(&card.series_key);
                    if self.state.tmdb_pending.len() >= if open { 4 } else { 3 } { break; }
                    let selected = open_season.filter(|_| open);
                    if self.state.tmdb_info_for(&card.series_key).is_some_and(|info| {
                        (!open || now_unix - info.fetched_at < 3600) && card.episodes.iter().map(|ep| ep.season_number.unwrap_or(1)).chain(selected).all(|season|
                            info.episode_details.keys().any(|(s, _)| *s == season))
                    }) {
                        continue;
                    }
                    if self.state.tmdb_pending.contains(&card.series_key) {
                        continue;
                    }
                    // Backoff: retry a failed fetch at most once per 60s so a
                    // transient curl/network hiccup self-heals instead of
                    // pinning the series to the offline placeholder forever.
                    let last_try = self
                        .state
                        .tmdb_attempted_at
                        .get(&card.series_key)
                        .copied();
                    if let Some(t) = last_try {
                        if now_unix - t < 60 {
                            continue;
                        }
                    }
                    self.state.tmdb_pending.insert(card.series_key.clone());
                    self.state
                        .tmdb_attempted_at
                        .insert(card.series_key.clone(), now_unix);
                    let tx = self.tmdb_tx.clone();
                    let token = self.tmdb_token.clone();
                    let key = card.series_key.clone();
                    let title = card.title.clone();
                    let known = card.episodes.iter().find_map(|ep| {
                        ep.peer_metadata.and_then(|p|p.tmdb_id).or_else(|| self.state.media_telemetry.get(&ep.fingerprint).and_then(|t| t.tmdb_id))
                            .or_else(|| valor_library::parser::parse_media_filename(&ep.file_path).tmdb_id.map(u64::from))
                    });
                    let remote = card.episodes.iter().any(network_titles::is_remote);
                    let year = card.episodes.iter().find_map(|ep| ep.peer_metadata?.year);
                    let seasons: Vec<u32> = card
                        .episodes
                        .iter()
                        .map(|e| e.season_number.unwrap_or(1))
                        .chain(selected)
                        .collect();
                    let repaint = ctx.clone();
                    std::thread::spawn(move || {
                        if open { FRESH_TMDB.set(true); }
                        let lookup = || if remote {
                            if known.is_some() { return None; }
                            network_titles::search_id(&token, "tv", &title, year)
                        } else {
                            search_tmdb_id(&token, "tv", &title, None)
                        };
                        let mut info = fetch_tmdb_series_info(&token, &title, known, lookup, &seasons, tmdb_get_json, |partial| {
                            let _ = tx.send((key.clone(), false, Some(partial.clone())));
                            repaint.request_repaint();
                        });
                        if let Some(result) = &mut info { result.fetched_at = chrono::Utc::now().timestamp(); }
                        let _ = tx.send((key, true, info));
                        repaint.request_repaint();
                    });
                }
            }
            }
        }

        while let Ok(event) = self.player.events().try_recv() {
            match event {
                PlayerEvent::Fatal(message) => {
                    tracing::error!("Player backend unavailable: {message}");
                    self.player_error = Some(message);
                    self.opening_media = None;
        self.pending_leave_confirm = None;
                }
                PlayerEvent::LoadFailed { reason, .. } => {
                    self.player_error = Some(reason);
                    self.opening_media = None;
        self.pending_leave_confirm = None;
                }
                PlayerEvent::ItemChanged { path, .. } => {
                    self.player_ui.playback_notice = None;
                    self.focus_torrent_item(&path);
                    self.playback_started_at = chrono::Utc::now();
                    self.resume_save_state.last_completed = false;
                    self.ensure_media_item_registered(&path);
                    if let Some(item) = self
                        .items
                        .iter()
                        .find(|item| std::path::Path::new(&item.file_path) == path)
                    {
                        if let Some(cache_dir) =
                            directories::ProjectDirs::from("com", "valor", "Valor")
                        {
                            let thumbnail = cache_dir
                                .cache_dir()
                                .join("thumbnails")
                                .join(format!("{}.jpg", item.fingerprint));
                            if !thumbnail.exists() {
                                self.pending_thumbnail = Some(thumbnail);
                            }
                        }
                    }
                }
                PlayerEvent::EndOfItem {
                    path,
                    position_secs,
                    duration_secs,
                    ..
                } => {
                    self.save_playback_session(&path, position_secs, duration_secs);
                }
                PlayerEvent::EndOfQueue { token } => {
                    let ended = self.player.snapshot().read().clone();
                    if ended.token != token || ended.state != PlaybackState::Finished {
                        continue;
                    }
                    if self.state.settings.skin_id == "vlc" && self.state.settings.vlc_output.stop_after_each {
                        ctx.request_repaint();
                        continue;
                    }
                    if self.state.quit_at_end_of_playlist {
                        self.request_quit(&ctx);
                    } else if self.state.settings.end_of_collection_action == "replay" && !ended.queue.is_empty() {
                        let _ = self.player.send(PlayerCommand::JumpToQueue { token, index: 0 });
                    } else if self.state.settings.end_of_collection_action != "stay_open"
                        && !(self.is_pip && self.state.settings.skin_id.eq_ignore_ascii_case("vlc")) {
                        self.leave_video(&ctx, &ended);
                    }
                    ctx.request_repaint();
                }
                PlayerEvent::Position { .. } => {}
                PlayerEvent::StateChanged {
                    token,
                    state: PlaybackState::Playing,
                } => {
                    // Ignore stale Playing events emitted by the previous media while
                    // a newly pasted/opened source is still loading.
                    if token != self.player.snapshot().read().token {
                        continue;
                    }
                    self.player_error = None;
                    tracing::debug!(token, "player entered playing state");
                    self.opening_media = None;
        self.pending_leave_confirm = None;
                    self.resolving_magnet = None;
                }
                PlayerEvent::StateChanged {
                    state: PlaybackState::Paused,
                    ..
                } => {
                    let snap = self.player.snapshot().read().clone();
                    if let Some(path) = snap.path.as_deref().filter(|_| {
                        snap.position_secs > 1.0 && !snap.retry_in_progress
                    }) {
                        self.save_playback_session(path, snap.position_secs, snap.duration_secs);
                    }
                }
                PlayerEvent::StateChanged {
                    state: PlaybackState::Buffering,
                    ..
                } => {
                    if self.player.snapshot().read().retry_in_progress {
                        self.player_error = None;
                    }
                }
                PlayerEvent::Toast(message) => {
                    if self.state.settings.skin_id == "vlc" && message.starts_with("Stream failed to load — retrying") {
                        tracing::debug!("Stream retry in progress");
                        continue;
                    }
                    tracing::info!("Player notification received");
                    self.player_ui.playback_notice = Some((
                        message,
                        std::time::Instant::now() + std::time::Duration::from_secs(3),
                    ));
                    ctx.request_repaint();
                }
                _ => {}
            }
        }
        let mut snapshot = self.player.snapshot().read().clone();
        if matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Paused)
            && snapshot.position_secs > 1.0
            && !snapshot.retry_in_progress
            && self.resume_save_state.last_saved_at.elapsed() >= std::time::Duration::from_secs(10)
        {
            if let Some(path) = snapshot.path.as_deref() {
                self.save_playback_session(path, snapshot.position_secs, snapshot.duration_secs);
            }
        }
        self.state.file_share.update(&snapshot);
        let video_playing = snapshot.state == PlaybackState::Playing;
        let activity = if video_playing { Some("Watching video") }
            else if self.music.playing() { Some("Listening to music") } else { None };
        self.presence.update(&mut self.state, &ctx, activity, false);
        let transport_active = self.state.settings.system_media_controls
            && (video_playing || snapshot.state == PlaybackState::Paused || self.music.has_queue());
        #[cfg(target_os = "macos")]
        let key = {
            extern "C" { fn valor_transport_key(enabled: bool) -> i32; }
            // eframe calls ui on the AppKit main thread.
            unsafe { valor_transport_key(transport_active) }
        };
        #[cfg(windows)]
        let key = {
            #[link(name = "user32")]
            extern "system" { fn GetAsyncKeyState(key: i32) -> i16; }
            let mut pressed = 0;
            for (vk, code) in [(0xB3, 1), (0xB0, 2), (0xB1, 3)] {
                let id = egui::Id::unique(("media_key",vk));
                let down = transport_active && ctx.input(|i| i.focused) && unsafe { GetAsyncKeyState(vk) < 0 };
                ctx.data_mut(|d| {
                    if down && !d.get_temp::<bool>(id).unwrap_or(false) { pressed = code; }
                    d.insert_temp(id,down);
                });
            }
            pressed
        };
        #[cfg(not(any(windows,target_os="macos")))]
        let key = 0;
        if transport_active {
            ctx.request_repaint_after(std::time::Duration::from_millis(90));
            if key != 0 {
                if snapshot.state == PlaybackState::Idle {
                    self.music.transport_key(key);
                } else {
                    let token = snapshot.token;
                    let _ = self.player.send(match key {
                        2 => PlayerCommand::Next { token },
                        3 => PlayerCommand::Prev { token },
                        _ => PlayerCommand::Toggle { token },
                    });
                }
            }
        }
        // Local proxies report loopback traffic to mpv. Use upstream counters instead.
        let source = snapshot.path.as_deref().and_then(|p| p.to_str()).unwrap_or_default();
        let torrent_hash = source.strip_prefix("http://127.0.0.1:")
            .and_then(|s| s.split_once("/valor-torrent/"))
            .and_then(|(_, route)| route.split('/').next());
        let torrent_playback = torrent_hash.is_some();
        if source.starts_with("http://127.0.0.1:") && source.contains("/valor-zip/") {
            if let Some(stream) = &self.network.stream {
                if stream.access_denied(source) {
                    snapshot.state = PlaybackState::Error;
                    snapshot.error_message = Some("VAL-102".into());
                }
                snapshot.transfer = stream.transfer(source);
                snapshot.zip_connections = stream.connections(source);
                snapshot.range_stats = stream.range_stats(source);
                let cache_id = egui::Id::unique("valor_zip_disk_ranges_cache");
                let cached = ctx.data(|d| {
                    d.get_temp::<(u64, std::time::Instant, Vec<(f64, f64)>)>(cache_id)
                });
                let ranges = match cached {
                    Some((tok, at, prev))
                        if tok == snapshot.token
                            && at.elapsed() < std::time::Duration::from_millis(250) =>
                    {
                        prev
                    }
                    _ => {
                        let fresh = stream.buffered(source, snapshot.duration_secs);
                        ctx.data_mut(|d| {
                            d.insert_temp(
                                cache_id,
                                (snapshot.token, std::time::Instant::now(), fresh.clone()),
                            );
                        });
                        fresh
                    }
                };
                // Only contiguous bytes at the reader can relieve playback pressure.
                let disk_ahead = snapshot.range_stats
                    .filter(|stats| stats.media_bytes_per_second > 0)
                    .map_or(0.0, |stats| stats.ready_bytes as f64 / stats.media_bytes_per_second as f64);
                self.player.set_zip_disk_ahead(snapshot.token, disk_ahead);
                snapshot.disk_ranges = ranges;
            }
        } else if let Some(hash) = torrent_hash {
            snapshot.transfer = self.torrent.progress().filter(|p| p.info_hash == hash)
                .and_then(|p| Some(valor_player::TransferStats {
                    bytes: p.fetched_bytes?,
                    bytes_per_second: p.download_speed_bps,
                    estimated: false,
                }));
        }
        if self.state.settings.skin_id != "vlc" && snapshot.state == PlaybackState::Playing
            && snapshot.path.as_deref().is_some_and(valor_player::is_network_source) {
            let id = egui::Id::unique("valor_link_notice");
            if ctx.data_mut(|d| {
                let changed = d.get_temp::<u64>(id) != Some(snapshot.token);
                d.insert_temp(id, snapshot.token);
                changed
            }) {
                let title = snapshot.title.as_deref().filter(|s| !s.is_empty() && !s.contains("://") && !s.contains('?'))
                    .unwrap_or("Network playback started");
                self.state.notify("Playing from link", title);
            }
        }
        valor_ui::motion::player(ui, snapshot.state != PlaybackState::Idle || self.opening_media.is_some(),
            matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Paused),
            self.state.settings_reduce_motion);
        self.music.tick(&ctx, snapshot.state != PlaybackState::Idle || self.opening_media.is_some());
        #[cfg(target_os = "macos")]
        if let Some(track) = self.music.lastfm_ready.take() {
            self.lastfm.submit(track, &ctx);
        }
        self.update_playback_power(snapshot.state);
        // Do not append remote_zip::Stream::buffered (linear byte->time estimate) into
        // snapshot.ram_ranges: mpv's demuxer-cache-state.seekable-ranges already provides
        // exact PTS-aligned RAM ranges for /valor-zip/ streams without VBR offset gaps.
        let peer_index = snapshot.path.as_deref().and_then(|p| p.to_str())
            .filter(|url| url.contains("/api/valor/stream/") || url.contains("/valor-zip/") || url.contains("/valor-torrent/"))
            .and_then(|url| self.state.all_remote_items.iter().position(|r| r.matches_stream(url)));
        if let Some(item) = peer_index.and_then(|i| self.state.all_remote_items.get(i)) {
            snapshot.duration_secs = snapshot.duration_secs.max(item.duration_secs);
            let title = item.playback_title();
            if let Some(entry) = snapshot.queue.get_mut(snapshot.queue_index) {
                entry.title = title.clone();
            }
            snapshot.title = Some(title);
        }
        self.update_trakt_presence(&snapshot);
        self.player_ui.skip_secs = self.state.settings.skip_secs.max(1) as f64;
        self.player_ui.auto_skip_intro = self.state.settings.auto_skip_intro;
        self.player_ui.auto_skip_outro = self.state.settings.auto_skip_outro;
        self.player_ui.trakt_connected = !self.state.settings.trakt_access_token.trim().is_empty();
        // The stats panel is the only consumer. URL inspection and library lookups
        // need not run at video frame rate while the panel is closed.
        if !self.player_ui.stats_open || snapshot.path.is_none() {
            self.stats_refresh = None;
            self.player_ui.stats_meta = None;
        } else if let Some(path) = snapshot.path.as_ref().filter(|path| {
            self.stats_refresh.as_ref().is_none_or(|(token, previous, at)| {
                *token != snapshot.token || previous != *path || at.elapsed().as_secs() >= 1
            })
        }) {
            self.stats_refresh = Some((snapshot.token, path.clone(), std::time::Instant::now()));
            self.player_ui.stats_meta = snapshot.path.as_deref().and_then(|p| p.to_str()).map(|p_str| {
                let resolved_fp = peer_index
                    .and_then(|i| self.state.all_remote_items.get(i))
                    .map(|r| r.fingerprint.clone())
                    .or_else(|| self.fingerprint_for_path(std::path::Path::new(p_str)))
                    .unwrap_or_default();
                let orig_url = if p_str.contains("/valor-zip/") {
                    self.network
                        .saved
                        .get(&resolved_fp)
                        .map(|s| s.as_ref().split_whitespace().next().unwrap_or(p_str).to_owned())
                        .unwrap_or_else(|| p_str.to_owned())
                } else if p_str.contains("/valor-torrent/") {
                    self.torrent_ui
                        .saved_sources
                        .get(&resolved_fp)
                        .cloned()
                        .unwrap_or_else(|| p_str.to_owned())
                } else {
                    p_str.to_owned()
                };
                let url = valor_ui::media_stats::inspect_url(&orig_url);
                let archive_info = self
                    .archive_part_label(p_str)
                    .or_else(|| self.torrent_part_label(p_str));
                let source_count = self.state.sources_for_path(p_str).len()
                    .max(self.state.sources_for_fingerprint(&resolved_fp).len());
                let file_size_bytes = peer_index
                    .and_then(|i| self.state.all_remote_items.get(i))
                    .map_or(snapshot.file_size_bytes, |r| r.size_bytes.max(snapshot.file_size_bytes));
                valor_ui::media_stats::PlayerStatsMeta {
                    url,
                    original_url: orig_url,
                    archive_info,
                    source_count,
                    file_size_bytes,
                    bitrate_hint_kbps: snapshot.measured_bw_kbps,
                }
            });
        }
        if snapshot.state == PlaybackState::Finished {
            let fp = snapshot.path.as_deref().and_then(|path| self.fingerprint_for_path(path));
            let trakt = &self.state.history_ui.trakt;
            self.player_ui.trakt_sync_pending = fp.as_ref().is_some_and(|key| trakt.pending.contains(key));
            self.player_ui.trakt_synced_done = fp.as_ref().is_some_and(|key|
                trakt.confirmed_marks.contains(key) || trakt.watched_keys.contains(key));
        }
        // Lazily (once) pull Trakt ratings when connected + sync on, so the
        // fallback rating source is populated without needing a re-pair.
        if self.player_ui.trakt_connected
            && self.state.settings.trakt_sync_ratings
            && self.state.trakt_ratings.is_empty()
            && !self.trakt_ratings_requested
        {
            self.trakt_ratings_requested = true;
            let token = self.state.settings.trakt_access_token.clone();
            let username = self.state.settings.trakt_username.clone();
            let tx = self.trakt_tx.clone();
            std::thread::Builder::new()
                .name("valor-trakt-ratings".into())
                .spawn(move || {
                    let ratings = fetch_trakt_ratings(&token, &username);
                    if !ratings.is_empty() {
                        let _ = tx.send(valor_ui::history::trakt::TraktSyncEvent::RatingsUpdated(ratings));
                    }
                })
                .ok();
        }
        if snapshot.state == PlaybackState::Playing {
            if let Some(p_str) = snapshot.path.as_deref().and_then(|p| p.to_str()) {
                self.record_link_stat(p_str, peer_index, &snapshot, true, false);
            }
        }
        let cinema_video = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
        let corner_video = cinema_video || self.state.settings.skin_id.eq_ignore_ascii_case("vlc");
        let available = !self.is_pip && snapshot.state != PlaybackState::Idle;
        let reduced = self.state.settings.prefers_reduced_motion;
        let stream_reduced = stream_ui::reduced_motion(&self.state);
        let mini_requested = available && self.player_ui.mini_player;
        let mini_t = player_transition(&ctx, "video_corner", mini_requested,
            reduced || !available || !corner_video);
        let trim = player_transition(&ctx, "cinema_trim",
            self.player_ui.cinema_zoom != CinemaZoom::Off, reduced);
        let fill = player_transition(&ctx, "cinema_fill",
            self.player_ui.cinema_zoom == CinemaZoom::Fill, reduced);
        // Keep the library behind the moving picture until expansion completes.
        let mini_video_active = available && (mini_requested || mini_t > 0.);
        let in_player = snapshot.state != PlaybackState::Idle && !mini_video_active;
        #[cfg(target_os = "macos")]
        wallpaper::show(&ctx, &self.state.settings, &snapshot);
        let separate = in_player && detached::enabled(&ctx, &self.state.settings);
        #[cfg(target_os = "macos")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            extern "C" {
                fn valor_position_window_buttons(view: *mut std::ffi::c_void, x: f64, y: f64, hidden: bool);
            }
            if let Ok(handle) = _frame.window_handle() {
                if let RawWindowHandle::AppKit(handle) = handle.as_raw() {
                    let netflix = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
                    let (x, y) = if self.state.settings.skin_id.eq_ignore_ascii_case("vlc") {
                        (20., 20.)
                    } else if !netflix {
                        (20., 15.)
                    } else if self.state.is_nav_collapsed {
                        (20., 19.)
                    } else {
                        (24., 36.)
                    };
                    // eframe owns the view for this UI pass on AppKit's main thread.
                    unsafe { valor_position_window_buttons(handle.ns_view.as_ptr(), x, y, in_player && !separate) };
                }
            }
        }
        let player_settings = in_player && self.state.in_settings() && self.state.settings.skin_id == "vlc";
        if in_player && (!player_settings || separate) {
            if separate {
                self.set_window_pinned(&ctx, false);
            }
            let decorations = self.state.settings.vlc_window.decorations;
            detached::show(ui, separate, decorations, |ui| {
            let ctx = ui.ctx().clone();
            if separate {
                self.is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                self.player_ui.is_fullscreen = self.is_fullscreen;
                if ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    if self.needs_sequential_leave_warning(&snapshot) {
                        self.pending_leave_confirm = Some(PendingLeave::Back);
                    } else {
                        self.leave_video(&ctx, &snapshot);
                        return;
                    }
                }
                if !self.is_pip {
                    detached::window_events(&ctx, &self.state.settings.vlc_window, &snapshot, &self.player);
                }
            }
            let fullscreen = self.is_fullscreen || ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            let pinned = pin_video_window(self.is_pip || self.state.settings.always_on_top, fullscreen);
            self.set_window_pinned(&ctx, pinned);
            self.hero_preview.stop();
            self.hero_autoplay = Default::default();
            // Preload next episode/item segments when <10 min remain so
            // "play next" is instant (server-side HLS warmed via HEAD-less
            // GET of the playlist through the share session cache). Local
            // files: nothing to fetch. Best-effort, once per title.
            if snapshot.duration_secs > 0.0
                && snapshot.duration_secs - snapshot.position_secs < 600.0
                && snapshot.position_secs > 0.0
            {
                if let Some(fp) = snapshot.path.as_ref().and_then(|pp| self.fingerprint_for_path(pp)) {
                    if self.preloaded_fp.as_deref() != Some(fp.as_str()) {
                        self.preloaded_fp = Some(fp);
                        if let Some(next_path) = self.next_item_path(&snapshot) {
                            self.preload_item(&next_path);
                        }
                    }
                }
            }
            let render_error = self.player_render_error.lock().clone();
            let waiting = matches!(snapshot.state, PlaybackState::Loading | PlaybackState::Buffering | PlaybackState::Seeking);
            let cancel_wait = waiting && !self.state.cast_modal_open && ctx.input(|i|i.key_pressed(egui::Key::Escape));
            let wait_id = egui::Id::unique(("playback_wait", snapshot.token));
            let is_remote = snapshot.path.as_deref().is_some_and(valor_player::is_network_source);
            let buffered_ahead = snapshot
                .ram_ranges
                .iter()
                .filter(|(start, end)| *start <= snapshot.position_secs + 1.0 && *end > snapshot.position_secs)
                .map(|(_, end)| (end - snapshot.position_secs).max(0.0))
                .fold(0.0_f64, f64::max);
            let timed_out = ctx.data_mut(|d| {
                if !waiting {
                    d.remove::<(std::time::Instant, f64)>(wait_id);
                    return false;
                }
                let now = std::time::Instant::now();
                let entry = d.get_temp_mut_or_insert_with(wait_id, || (now, buffered_ahead));
                if snapshot.state == PlaybackState::Buffering && is_remote {
                    // Keep waiting while a starving remote stream is actively refilling
                    // its 10-15s cushion or executing automatic retries.
                    if snapshot.retry_in_progress || buffered_ahead > entry.1 + 0.25 {
                        *entry = (now, buffered_ahead);
                    }
                    entry.0.elapsed().as_secs() >= 90
                } else {
                    entry.1 = buffered_ahead;
                    entry.0.elapsed().as_secs() >= if is_remote { 60 } else { 35 }
                }
            });
            // Use the user-supplied URL, never an arbitrary Location header or
            // the local cache proxy address. Only launch after a button click.
            let web_issue = snapshot.error_message.as_deref()
                .filter(|code| snapshot.state == PlaybackState::Error && matches!(*code, "VAL-102" | "VAL-114" | "VAL-116"))
                .zip(snapshot.path.as_deref().and_then(|path| path.to_str()))
                .filter(|(_, url)| clipboard::browser_target(url));
            if render_error.is_some() || timed_out || web_issue.is_some() {
                if !matches!(
                    snapshot.state,
                    PlaybackState::Idle | PlaybackState::Paused | PlaybackState::Error
                ) {
                    let pause_id = egui::Id::unique(("error_modal_paused", snapshot.token));
                    let already_paused =
                        ctx.data(|d| d.get_temp::<bool>(pause_id).unwrap_or(false));
                    if !already_paused {
                        ctx.data_mut(|d| d.insert_temp(pause_id, true));
                        let _ = self.player.send(PlayerCommand::Pause {
                            token: snapshot.token,
                        });
                    }
                }
                self.opening_media = None;
        self.pending_leave_confirm = None;
                let message=render_error.as_deref().unwrap_or("VAL-107");
                let cinema = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
                let choice = if let Some((code, url)) = web_issue {
                    let page = valor_player::remote_zip::provider_page(url);
                    stream_ui::remote_issue(ui, stream_reduced, code, stream_ui::Recovery::Browser(&mut || {
                        if let Err(err) = open_url_in_browser(page.as_deref().unwrap_or(url)) {
                            tracing::warn!("Could not launch the browser: {err}");
                        }
                    }))
                } else if is_remote && render_error.is_none() {
                    stream_ui::remote_issue(ui, stream_reduced, message, stream_ui::Recovery::Back)
                } else {
                    valor_ui::playback_dialog::terminal(&ctx, message, cinema)
                };
                if choice.is_some() {
                    let _=self.player.send(PlayerCommand::Stop{token:snapshot.token});
                    *self.player_render_error.lock()=None;
                    self.player_error=None;
                    self.opening_token=self.opening_token.wrapping_add(1);
                    self.exit_pip(&ctx);
                    if self.is_fullscreen {
                        self.is_fullscreen=false;
                        self.player_ui.is_fullscreen=false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            let matched_item = snapshot.path.as_ref().and_then(|path| {
                if !self.playback_item_lookup.as_ref().is_some_and(|(previous, _)| previous == path) {
                    let path_str = path.to_string_lossy();
                    let index = self.items.iter().position(|item| {
                        std::path::Path::new(&item.file_path) == path ||
                            item.file_path.eq_ignore_ascii_case(&path_str)
                    });
                    self.playback_item_lookup = Some((path.clone(), index));
                }
                self.playback_item_lookup.as_ref()?.1.and_then(|i| self.items.get(i))
            });
            let peer = peer_index.and_then(|i| self.state.all_remote_items.get(i));
            let fingerprint = snapshot.path.as_ref().map(|path| {
                matched_item
                    .as_ref()
                    .map(|item| item.fingerprint.clone())
                    .or_else(|| peer.map(|r| r.fingerprint.clone()).filter(|fp| !fp.is_empty()))
                    .unwrap_or_else(|| path.to_string_lossy().to_string())
            });
            // A stream can acquire its first useful name only after demuxing.
            let direct = peer.is_none() && fingerprint.as_deref().is_some_and(valor_core::network_history::is_network);
            let mut named = false;
            if direct && snapshot.state != PlaybackState::Loading {
                let fp = fingerprint.as_ref().unwrap().clone();
                let actual_url = snapshot.path.as_ref().map(|p| p.to_string_lossy().to_string());
                if let Some(ref u) = actual_url {
                    if !valor_core::network_history::reusable(&fp) {
                        let changed = self
                            .state
                            .live_temp_links
                            .get(&fp)
                            .is_none_or(|(old_u, _)| old_u != u);
                        if changed {
                            let exp = valor_ui::media_stats::inspect_url(u).expires_at_unix;
                            self.remote_stream_urls.insert(fp.clone(), u.clone());
                            self.state.live_temp_links.insert(fp.clone(), (u.clone(), exp));
                            Self::save_live_temp_links(&self.db, &mut self.state.live_temp_links, &mut self.remote_stream_urls);
                        }
                    }
                }
                let src = actual_url.as_deref().unwrap_or(fp.as_str());
                if self.remote_name_cache.get(&fp).and_then(|n| n.as_ref()).is_none() {
                    let candidate = actual_url
                        .as_deref()
                        .and_then(|u| self.remote_name_cache.get(u).and_then(|n| n.as_deref()))
                        .or(snapshot.title.as_deref());
                    if let Some(name) = network_titles::title(src, candidate) {
                        self.remote_name_cache.insert(fp.clone(), Some(name));
                        named = network_titles::title(src, None).is_none();
                    }
                }
            }
            let remember = snapshot.path.as_deref().is_some_and(|path|
                history_policy::Policy::for_path(&self.state.settings, path).history);
            if !remember || fingerprint != self.player_ui.bookmark_fingerprint || snapshot.state != PlaybackState::Playing {
                self.last_telemetry_tick = std::time::Instant::now();
            }
            let resolved_id = fingerprint.as_ref().and_then(|fp| self.state.tmdb_library_details.get(fp))
                .map(|info| info.tmdb_id);
            let match_changed = resolved_id.is_some() && resolved_id != self.player_ui.bookmark_tmdb;
            if named || match_changed || fingerprint != self.player_ui.bookmark_fingerprint {
                self.player_ui.bookmark_tmdb = resolved_id;
                if let Some(fp) = fingerprint.as_ref().filter(|_| remember && fingerprint != self.player_ui.bookmark_fingerprint) {
                    if let Err(error) = self.db.record_media_play(fp) {
                        tracing::warn!(%error, "Could not record playback start");
                    } else {
                        let entry = self.state.media_telemetry.entry(fp.clone()).or_insert_with(|| valor_core::models::MediaTelemetry {
                            fingerprint: fp.clone(),
                            ..Default::default()
                        });
                        entry.last_played_at = Some(chrono::Utc::now());
                    }
                }
                self.player_ui.bookmark_fingerprint = fingerprint.clone();
                self.player_ui.active_tmdb_rating = None;
                self.player_ui.active_tidb_synced = false;
                self.player_ui.no_outro = false;
                self.player_ui.skipped_segment_ids.clear();
                self.player_ui.dismissed_segment_ids.clear();
                self.player_ui.active_skip_prompt_started = None;
                self.player_ui.skip_toast = None;
                match fingerprint.as_deref().map(|fp| self.db.get_bookmarks(fp)).transpose() {
                    Ok(bookmarks) => self.player_ui.bookmarks = bookmarks.unwrap_or_default(),
                    Err(error) => {
                        self.player_ui.bookmarks.clear();
                        tracing::warn!(%error, "Could not load bookmarks");
                        self.state.status_toast = Some(("Could not load bookmarks".into(), std::time::Instant::now()));
                    }
                }

                if let Some(fp) = fingerprint.clone() {
                    for b in self.network.take_zip_markers(&fp) {
                        self.player_ui.bookmarks.retain(|old| old.id != b.id);
                        self.player_ui.bookmarks.push(b);
                    }
                    let tx = self.bookmark_sync_tx.clone();
                    let tmdb_token = self.tmdb_token.clone();
                    let local = matched_item.and_then(|i| library_match(i, &self.state));
                    let details = self.state.tmdb_library_details.get(&fp).or_else(|| {
                        let name = local.as_ref()?.series.as_deref()?;
                        self.state.tmdb_series_cache.get(&valor_ui::shell_state::ShellState::tmdb_cache_key(name))
                    });
                    // Jellyfin episode ProviderIds identify an episode, not its parent show.
                    let identity = peer.filter(|p| matches!(p.server_kind.as_str(), "valor" | "network-zip" | "network-direct") || p.episode_number.is_none());
                    let mut lookup = segments::Lookup {
                        tmdb: resolved_id.or_else(|| identity.and_then(|p|p.tmdb_id)).or_else(||local.as_ref()?.metadata.tmdb_id)
                            .or_else(||self.state.media_telemetry.get(&fp)?.tmdb_id)
                            .or_else(|| details.map(|d| d.tmdb_id)),
                        imdb: identity.and_then(|p|p.imdb_id.clone()).or_else(||details?.imdb_id.clone()),
                        rating: peer.and_then(|p|p.tmdb_rating).or_else(||details.map(|d| d.vote_average)),
                        tvdb: None, mapping: None,
                        introdb: self.state.settings.introdb_enabled,
                        theintrodb: self.state.settings.theintrodb_enabled,
                    };
                    let actual_url = snapshot.path.as_ref().map(|p| p.to_string_lossy().to_string());
                    let stream_title = direct
                        .then(|| self.resolved_network_title(&fp, actual_url.as_deref()))
                        .flatten();
                    let name = if direct {
                        stream_title.as_deref().unwrap_or_default()
                    } else {
                        peer.and_then(|p| p.file_name.as_deref())
                            .or_else(|| snapshot.path.as_ref()?.file_name()?.to_str()).unwrap_or_default()
                    };
                    let rematched = self.db.get_kv(&format!("rematched/{fp}")).ok().flatten().is_some();
                    if !rematched {
                        lookup.tags(name);
                    } else if details.is_some_and(|d| Some(d.tmdb_id) != lookup.tmdb) {
                        lookup.imdb = None;
                        lookup.rating = None;
                    }
                    let parsed = if direct { network_titles::parse(name) } else { valor_library::parser::parse_media_filename(name) };
                    let allow = |id: &str| (!id.starts_with("tidb-") || lookup.theintrodb)
                        && (!id.starts_with("introdb-") || lookup.introdb);
                    self.player_ui.bookmarks.retain(|b| allow(&b.id));
                    let title = matched_item
                        .as_ref()
                        .map(|i| i.title.clone())
                        .or_else(|| {
                            snapshot.path.as_ref().and_then(|p| {
                                p.file_stem().map(|s| s.to_string_lossy().to_string())
                            })
                        })
                        .unwrap_or_default();
                    let season = local.as_ref().and_then(|m|m.season).or_else(||matched_item?.season_number).or_else(|| peer?.season_number).or(parsed.season);
                    let episode = local.as_ref().and_then(|m|m.episode).or_else(||matched_item?.episode_number).or_else(|| peer?.episode_number).or(parsed.episode);
                    let duration_secs = if snapshot.duration_secs > 1. { snapshot.duration_secs }
                        else { matched_item.map(|i|i.duration).or_else(||peer.map(|p|p.duration_secs)).unwrap_or_default() };
                    let title = if direct { parsed.title.clone() } else { title };
                    let network_peer = peer.is_some_and(|p| matches!(p.server_kind.as_str(), "network-zip" | "network-direct"));
                    let search = peer.is_none() && !direct;
                    let art = self.telemetry_tx.clone();
                    let cached = details.is_some_and(|d| d.poster_path.as_ref().is_some_and(|p| p.is_file()) && !d.overview.is_empty());
                    if direct {
                        lookup.tmdb = lookup.tmdb.or_else(|| details.map(|d| d.tmdb_id));
                    }
                    std::thread::spawn(move || {
                        let kind = if episode.is_some() || season.is_some() { "tv" } else { "movie" };
                        if (network_peer || (direct && stream_title.is_some())) && lookup.tmdb.is_none() && !tmdb_token.is_empty() {
                            lookup.tmdb = network_titles::search_id(&tmdb_token, kind, &parsed.title, parsed.year);
                        }
                        let artwork_id = lookup
                            .tmdb
                            .filter(|_| direct && !cached && !tmdb_token.is_empty());

                        let res = fetch_web_db_and_tidb_bookmarks(
                            &fp,
                            lookup,
                            search,
                            rematched,
                            BookmarkMedia { title: &title, season, episode, duration_secs },
                            &tmdb_token,
                        );
                        let _ = tx.send(res);
                        if let Some(id) = artwork_id {
                            if let Some(info) = fetch_title_details(&tmdb_token, kind, id, None) {
                                let _ = art.send((fp, id, info.genres.clone(), info.vote_average, info));
                            }
                        }
                    });
                }
            }
            if let Some(fp) = fingerprint.as_deref() {
                if remember && snapshot.state == PlaybackState::Playing && self.last_telemetry_tick.elapsed().as_secs_f64() >= 5.0 {
                    let delta = self.last_telemetry_tick.elapsed().as_secs_f64();
                    self.last_telemetry_tick = std::time::Instant::now();
                    if let Err(error) = self.db.add_media_time_and_skips(fp, delta, 0) {
                        tracing::warn!(%error, "Could not record playback time");
                    } else {
                        let entry = self.state.media_telemetry.entry(fp.to_string()).or_insert_with(|| valor_core::models::MediaTelemetry {
                            fingerprint: fp.to_string(),
                            ..Default::default()
                        });
                        entry.time_spent_secs += delta;
                        entry.last_played_at = Some(chrono::Utc::now());
                    }
                }
                if !snapshot.tracks.is_empty() && self.track_retry_at.is_none_or(|at| std::time::Instant::now() >= at) {
                    self.track_retry_at = None;
                    if self.restored_tracks_token != snapshot.token {
                        self.pending_track_restore = None;
                        let prefs = match self.db.get_track_prefs(fp) {
                            Ok(prefs) => {
                                self.restored_tracks_token = snapshot.token;
                                self.last_saved_tracks = None;
                                prefs
                            }
                            Err(error) => {
                                self.track_retry_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                                self.persistence_error("Could not load track preferences", error);
                                None
                            }
                        };
                        if let Some((saved_audio, saved_sub)) = prefs {
                            let mut sent_any = false;
                            if let Some(aid) = saved_audio {
                                if snapshot.tracks.iter().any(|t| t.kind == "audio" && t.id == aid)
                                    && !snapshot.tracks.iter().any(|t| t.kind == "audio" && t.id == aid && t.selected)
                                {
                                    let _ = self.player.send(PlayerCommand::SelectTrack {
                                        token: snapshot.token,
                                        id: aid,
                                        kind: "audio".to_string(),
                                    });
                                    sent_any = true;
                                }
                            }
                            if let Some(sid) = saved_sub {
                                if sid < 0 {
                                    if snapshot.tracks.iter().any(|t| t.kind == "sub" && t.selected) {
                                        let _ = self.player.send(PlayerCommand::DisableSubtitles {
                                            token: snapshot.token,
                                        });
                                        sent_any = true;
                                    }
                                } else if snapshot.tracks.iter().any(|t| t.kind == "sub" && t.id == sid)
                                    && !snapshot.tracks.iter().any(|t| t.kind == "sub" && t.id == sid && t.selected)
                                {
                                    let _ = self.player.send(PlayerCommand::SelectTrack {
                                        token: snapshot.token,
                                        id: sid,
                                        kind: "sub".to_string(),
                                    });
                                    sent_any = true;
                                }
                            }
                            if sent_any {
                                // Guard against mpv's stale default snapshot overwriting saved prefs
                                // before the async SelectTrack / DisableSubtitles command settles.
                                self.pending_track_restore = Some((
                                    snapshot.token,
                                    saved_audio,
                                    saved_sub,
                                    std::time::Instant::now(),
                                ));
                            }
                        }
                    } else {
                        let cur_audio_track = snapshot.tracks.iter().find(|t| t.kind == "audio" && t.selected);
                        let cur_sub_track = snapshot.tracks.iter().find(|t| t.kind == "sub" && t.selected);
                        let cur_audio = cur_audio_track.map(|t| t.id);
                        let cur_sub = cur_sub_track.map(|t| t.id).or(Some(-1));
                        let mut skip_save = false;
                        if let Some((tok, exp_a, exp_s, sent_at)) = self.pending_track_restore {
                            if tok == snapshot.token {
                                let a_ok = exp_a.is_none() || cur_audio == exp_a;
                                let s_ok = exp_s.is_none() || cur_sub == exp_s;
                                if a_ok && s_ok {
                                    self.pending_track_restore = None;
                                    self.last_saved_tracks = Some((fp.to_string(), cur_audio, cur_sub));
                                    skip_save = true;
                                } else if sent_at.elapsed().as_secs_f32() < 2.5 {
                                    skip_save = true;
                                } else {
                                    self.pending_track_restore = None;
                                }
                            } else {
                                self.pending_track_restore = None;
                            }
                        }
                        if !skip_save {
                            let key = (fp.to_string(), cur_audio, cur_sub);
                            if self.last_saved_tracks.as_ref() != Some(&key) {
                                let a_lang = cur_audio_track.and_then(|t| t.language.clone()).unwrap_or_default();
                                let s_lang = cur_sub_track.and_then(|t| t.language.clone()).unwrap_or_else(|| "off".to_string());
                                match self.db.save_track_selection(fp, cur_audio, cur_sub, &a_lang, &s_lang) {
                                    Ok(()) => {
                                        let entry = self.state.media_telemetry.entry(fp.to_string()).or_default();
                                        entry.fingerprint = fp.to_string();
                                        if !a_lang.is_empty() {
                                            entry.audio_lang = a_lang;
                                        }
                                        entry.sub_lang = s_lang;
                                        self.last_saved_tracks = Some(key);
                                    }
                                    Err(error) => {
                                        self.track_retry_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                                        self.persistence_error("Could not save track preferences", error);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let zip_opening = self.zip_opening(&snapshot);
            if self.is_pip && self.state.settings.skin_id.eq_ignore_ascii_case("vlc") {
                self.render_in_app_mini_video(&ctx, 1., 0., 0.);
                return;
            }
            let tokens = &self.tokens;
            let icons = &self.icons;
            let full_layout = !self.is_pip && valor_ui::player_ui::fullscreen_layout(&ctx, self.is_fullscreen);
            let player_rect = if full_layout { ctx.viewport_rect() } else { ui.max_rect() };
            if self.is_pip {
                let border = 7.0;
                if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                    let on_l = (pos.x - player_rect.left()).abs() <= border;
                    let on_r = (player_rect.right() - pos.x).abs() <= border;
                    let on_t = (pos.y - player_rect.top()).abs() <= border;
                    let on_b = (player_rect.bottom() - pos.y).abs() <= border;
                    let resize_dir = match (on_l, on_r, on_t, on_b) {
                        (true, _, true, _) => Some((egui::ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe)),
                        (_, true, true, _) => Some((egui::ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw)),
                        (true, _, _, true) => Some((egui::ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw)),
                        (_, true, _, true) => Some((egui::ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe)),
                        (true, _, _, _) => Some((egui::ResizeDirection::West, egui::CursorIcon::ResizeHorizontal)),
                        (_, true, _, _) => Some((egui::ResizeDirection::East, egui::CursorIcon::ResizeHorizontal)),
                        (_, _, true, _) => Some((egui::ResizeDirection::North, egui::CursorIcon::ResizeVertical)),
                        (_, _, _, true) => Some((egui::ResizeDirection::South, egui::CursorIcon::ResizeVertical)),
                        _ => None,
                    };
                    if let Some((dir, cursor)) = resize_dir {
                        ctx.set_cursor_icon(cursor);
                        if ctx.input(|i| i.pointer.primary_pressed()) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
                        }
                    } else if pos.y > player_rect.top() + 40.0
                        && pos.y < player_rect.bottom() - 58.0
                        && !self.player_ui.is_seeking
                        && ctx.input(|i| i.pointer.primary_down() && i.pointer.delta().length_sq() > 2.0)
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                }
            }
            let pip_state = ctx.data_mut(|d| {
                let id = egui::Id::unique("cinema_next_ep_pip_state");
                let v = d.get_temp::<(egui::Rect, f32)>(id);
                d.remove::<(egui::Rect, f32)>(id);
                v
            });
            let poster_alpha_state = ctx.data_mut(|d| {
                let id = egui::Id::unique("cinema_next_ep_poster_alpha");
                let v = d.get_temp::<f32>(id);
                d.remove::<f32>(id);
                v
            });
            let (video_rect, pip_dim) = if let Some((pip_rect, t)) = pip_state.filter(|(_, t)| *t > 0.001) {
                let t = t.clamp(0.0, 1.0);
                let min = egui::pos2(
                    egui::lerp(player_rect.left()..=pip_rect.left(), t),
                    egui::lerp(player_rect.top()..=pip_rect.top(), t),
                );
                let max = egui::pos2(
                    egui::lerp(player_rect.right()..=pip_rect.right(), t),
                    egui::lerp(player_rect.bottom()..=pip_rect.bottom(), t),
                );
                (egui::Rect::from_min_max(min, max), t)
            } else {
                (player_rect, 0.0)
            };
            let mut player_ui = ui.new_child(egui::UiBuilder::new().max_rect(player_rect));
            if full_layout { player_ui.set_clip_rect(player_rect); }
            ctx.data_mut(|d| {
                let id = egui::Id::unique("cinema_next_ep_rendered_rect");
                if pip_dim > 0.001 {
                    d.insert_temp(id, (video_rect, pip_dim));
                } else {
                    d.remove::<(egui::Rect, f32)>(id);
                }
            });
            // Pre-resolve & pre-warm the Next Episode full-bleed backdrop during playback so it
            // is already decoded in GPU VRAM the exact instant the credits shrink animation starts.
            let next_ep_backdrop_tex = if let Some(series) = self.player_ui.series_data.as_deref() {
                let next_ep = series.next_episode.as_ref();
                if let Some(u) = next_ep.and_then(|e| e.thumbnail_url.as_deref()) {
                    if u.starts_with('/') && !std::path::Path::new(u).is_file() {
                        valor_ui::media_pages::request_still_fetch(&player_ui, u);
                    }
                }
                let existing_file = |p: Option<&std::path::Path>| -> Option<PathBuf> {
                    let p = p?;
                    p.is_file().then(|| p.to_path_buf())
                };
                let cur_fp = self.player_ui.bookmark_fingerprint.as_deref().unwrap_or("");
                let series_key = valor_ui::shell_state::ShellState::tmdb_cache_key(&series.series_title);
                let next_tmdb = next_ep.and_then(|e| self.state.tmdb_library_details.get(&e.fingerprint));
                let cur_tmdb = (!cur_fp.is_empty()).then(|| self.state.tmdb_library_details.get(cur_fp)).flatten();
                let show_tmdb = self.state.tmdb_series_cache.get(&series_key);
                let resolved_path = next_ep
                    .and_then(|e| valor_ui::media_pages::thumbnail_path(&e.fingerprint))
                    .or_else(|| {
                        let u = next_ep?.thumbnail_url.as_deref()?;
                        existing_file(Some(std::path::Path::new(u)))
                            .or_else(|| valor_ui::media_pages::still_path_for(u).filter(|p| p.is_file()))
                    })
                    .or_else(|| existing_file(next_tmdb.and_then(|d| d.backdrop_path.as_deref())))
                    .or_else(|| existing_file(cur_tmdb.and_then(|d| d.backdrop_path.as_deref())))
                    .or_else(|| existing_file(show_tmdb.and_then(|d| d.backdrop_path.as_deref())))
                    .or_else(|| existing_file(next_tmdb.and_then(|d| d.poster_path.as_deref())))
                    .or_else(|| existing_file(cur_tmdb.and_then(|d| d.poster_path.as_deref())))
                    .or_else(|| existing_file(show_tmdb.and_then(|d| d.poster_path.as_deref())));
                resolved_path.and_then(|path| {
                    let key = format!("next_ep_bg:{}", path.display());
                    self.textures
                        .get_or_request(&ctx, &key, Some(&path))
                        .map(|tex| (tex.id(), tex.size_vec2()))
                })
            } else {
                None
            };
            if pip_dim > 0.001 {
                player_ui.painter().rect_filled(player_rect, 0.0, egui::Color32::BLACK);
                let poster_alpha = poster_alpha_state.unwrap_or(pip_dim).clamp(0.0, 1.0);
                valor_ui::skins::cinema::next_ep::paint_next_ep_poster_backdrop(
                    player_ui.painter(),
                    player_rect,
                    next_ep_backdrop_tex,
                    pip_dim,
                    poster_alpha,
                );
            }
            let bridge = self.player.render_bridge();
            let callback_error = std::sync::Arc::clone(&self.player_render_error);
            let fit = if cinema_video {
                SurfaceFit::Cinema {
                    trim,
                    fill,
                    video: (snapshot.video_width, snapshot.video_height),
                    transition_source: (pip_dim > 0.001).then_some(player_rect.size()),
                }
            } else if full_layout && !snapshot.zoom_to_fill {
                SurfaceFit::TrimHeight
            } else {
                SurfaceFit::Original
            };
            let frame_id = egui::Id::unique("remote_first_render");
            let token = snapshot.token;
            let started = self.opening_since;
            let waiting = self.opening_art.is_some()
                && ctx.data(|data| data.get_temp::<u64>(frame_id)) != Some(token);
            let wake = (waiting && snapshot.video_width > 0 && matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Paused))
                .then(|| ctx.clone());
            let mut video_shape = video_surface(video_rect, callback_error, Some(token), 0., fit, Some(ctx.clone()),
                move |fbo, w, h, cached| {
                    let fresh = bridge.render_frame(fbo, w, h, cached && wake.is_none())?;
                    if let Some(ctx) = wake.as_ref().filter(|_| fresh) {
                        ctx.data_mut(|data| data.insert_temp(frame_id, token));
                        tracing::info!(token, elapsed_ms = started.elapsed().as_millis() as u64, "first remote frame rendered");
                        ctx.request_repaint();
                    }
                    Ok(fresh)
                });
            // Use a single overlay under the controls. A prepared decoder
            // already has a frame, so it doesn't need the full open animation.
            let now = std::time::Instant::now();
            let alpha = if self.opening_art.is_some() || self.state.settings_reduce_motion || snapshot.video_transition.is_some() {
                self.video_fade_done_token = snapshot.token;
                self.video_fade_started = None;
                snapshot.video_transition.filter(|_| !self.state.settings_reduce_motion)
                    .map_or(0, |transition| video_fade(transition, now))
            } else if self.video_fade_done_token != snapshot.token {
                let elapsed = now.duration_since(*self.video_fade_started.get_or_insert(now)).as_secs_f32();
                if elapsed >= 0.18 {
                    self.video_fade_done_token = snapshot.token;
                    self.video_fade_started = None;
                    0
                } else {
                    (255. * (1. - valor_ui::ui_helpers::arke_ease_out(elapsed / 0.18))) as u8
                }
            } else { 0 };
            if alpha > 0 {
                video_shape = egui::Shape::Vec(vec![video_shape, egui::Shape::rect_filled(
                    video_rect, 0., egui::Color32::from_black_alpha(alpha),
                )]);
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            let player = &self.player;
            // Prefer the player core's friendly message (set with retry
            // state); fall back to event-driven errors.
            let player_error_display = snapshot
                .error_message
                .clone()
                .or_else(|| self.player_error.clone());
            let player_error = &mut self.player_error;
            self.player_ui.scrub_preview_texture = None;
            let mut audio_changes = Vec::new();
            let active_series_key = self
                .player_ui
                .series_data
                .as_ref()
                .map(|s| s.series_title.clone())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    snapshot.path.as_deref().and_then(|p| {
                        let ps = p.to_string_lossy();
                        self.state.library_cache.active_items.iter()
                            .find(|m| m.file_path == ps.as_ref())
                            .and_then(|m| m.series_id.clone())
                    })
                });
            if let Some(ref sk) = active_series_key {
                self.sound.series_tracks.reset_for_new_token(snapshot.token);
                self.sound.series_tracks.maybe_apply(sk, snapshot.token, &snapshot.tracks, &self.player);
            }
            let mut track_changes: Vec<PlayerCommand> = Vec::new();
            let mut send = |command: PlayerCommand| {
                let audio = sound::preference_change(&command);
                if matches!(
                    &command,
                    PlayerCommand::SelectTrack { .. } | PlayerCommand::DisableSubtitles { .. }
                ) {
                    track_changes.push(command.clone());
                }
                if let Err(error) = player.send(command) {
                    tracing::error!("Player command failed: {error}");
                    *player_error = Some(error);
                } else if let Some(change) = audio {
                    audio_changes.push(change);
                }
            };
            if self.player_ui.vlc_recording
                && (self.state.settings.skin_id != "vlc"
                    || self.player_ui.vlc_loaded_token != Some(snapshot.token))
            {
                if let Err(error) = self.capture.stop_clip(&self.player) {
                    tracing::warn!(%error, "Could not finalize recording on source change");
                } else {
                    self.player_ui.vlc_recording = false;
                }
            }
            if self.state.settings.skin_id == "vlc" {
                use valor_ui::skins::vlc::data::{Preferences,Entry};
                self.player_ui.vlc_preferences = Preferences::read(&self.state.settings);
                self.player_ui.waveform_enabled = self.state.settings.vlc_waveform_seekbar;
                self.player_ui.sub_timeline_enabled = self.state.settings.vlc_subtitle_timeline;
                if let Some((done_path, peaks, cues)) = self.vlc_extract_slot.lock().take() {
                    if snapshot.path.as_ref() == Some(&done_path) {
                        if !peaks.is_empty() {
                            self.player_ui.waveform_path = Some(done_path.clone());
                            self.player_ui.waveform_peaks = peaks;
                        }
                        if !cues.is_empty() {
                            self.player_ui.sub_timeline_path = Some(done_path);
                            self.player_ui.sub_timeline_cues = cues;
                        }
                    }
                }
                let want_wave = self.state.settings.vlc_waveform_seekbar;
                let want_subs = self.state.settings.vlc_subtitle_timeline;
                let active_key = snapshot
                    .path
                    .as_ref()
                    .filter(|p| !valor_player::is_network_source(p) && p.is_file())
                    .map(|p| (p.clone(), want_wave, want_subs));
                if active_key != self.vlc_extract_path {
                    let prev_path = self.vlc_extract_path.as_ref().map(|k| k.0.clone());
                    let next_path = active_key.as_ref().map(|k| k.0.clone());
                    let need_wave = want_wave && (prev_path != next_path || self.player_ui.waveform_peaks.is_empty());
                    let need_subs = want_subs && (prev_path != next_path || self.player_ui.sub_timeline_cues.is_empty());
                    self.vlc_extract_path = active_key.clone();
                    if prev_path != next_path {
                        self.player_ui.waveform_peaks.clear();
                        self.player_ui.waveform_path = None;
                        self.player_ui.sub_timeline_cues.clear();
                        self.player_ui.sub_timeline_path = None;
                    }
                    if let Some((target, _, _)) = active_key {
                        if need_wave || need_subs {
                            let slot = Arc::clone(&self.vlc_extract_slot);
                            let ctx_clone = ctx.clone();
                            std::thread::Builder::new()
                                .name("vlc-media-extract".into())
                                .spawn(move || {
                                    let peaks = if need_wave {
                                        valor_player::audio_graph::extract_waveform_peaks(&target, 120)
                                            .unwrap_or_default()
                                    } else {
                                        Vec::new()
                                    };
                                    let cues = if need_subs {
                                        let sidecar =
                                            valor_player::audio_graph::find_sidecar_subtitle(&target)
                                                .map(|sp| {
                                                    valor_player::audio_graph::parse_subtitle_cues(&sp)
                                                })
                                                .unwrap_or_default();
                                        if !sidecar.is_empty() {
                                            sidecar
                                        } else {
                                            valor_player::audio_graph::extract_embedded_subtitle_cues(
                                                &target,
                                            )
                                        }
                                    } else {
                                        Vec::new()
                                    };
                                    *slot.lock() = Some((target, peaks, cues));
                                    ctx_clone.request_repaint();
                                })
                                .ok();
                        }
                    }
                }
                if self.player_ui.sub_timeline_enabled
                    && self.player_ui.sub_timeline_cues.is_empty()
                    && !self.player_ui.current_subtitle_cue.trim().is_empty()
                    && snapshot.position_secs.is_finite()
                {
                    let pos = snapshot.position_secs.max(0.0);
                    let cues = &mut self.player_ui.sub_timeline_cues;
                    if let Some(last) = cues.last_mut() {
                        if pos >= last.0 && pos <= last.1 + 0.8 {
                            last.1 = last.1.max(pos + 2.0);
                        } else if cues.len() < 2000 {
                            cues.push((pos, pos + 2.0));
                        }
                    } else {
                        cues.push((pos, pos + 2.0));
                    }
                }
                let lib=&mut self.player_ui.vlc_library;
                let rev=(self.state.data_revision,self.items.len(),self.state.playlists.len(),self.sessions.len(),self.folders.len());
                if lib.revision!=Some(rev) {
                    lib.files=std::sync::Arc::new(self.items.iter().filter(|m|!m.is_missing).map(|m|{
                        let path=PathBuf::from(&m.file_path);
                        let pos=self.positions.get(&m.fingerprint);
                        Entry{title:m.title.clone(),audio:valor_core::path_utils::audio_mime(&path).is_some(),path,fingerprint:m.fingerprint.clone(),duration:m.duration,
                            progress:pos.map_or(0.,|v|(v.position_secs/v.duration_secs.max(1.)) as f32),watched:pos.is_some_and(|v|v.completed)}
                    }).collect());
                    let mut folder_list = self.folders.clone();
                    for item in self.items.iter().filter(|m| !m.is_missing) {
                        if let Some(parent) = PathBuf::from(&item.file_path).parent() {
                            if !folder_list.iter().any(|f| path_is_within(parent, f)) && !folder_list.contains(&parent.to_path_buf()) {
                                folder_list.push(parent.to_path_buf());
                            }
                        }
                    }
                    folder_list.sort();
                    lib.folders = folder_list;
                    let mut seen_recent = std::collections::HashSet::new();
                    let mut recent_entries = Vec::new();
                    for session in &self.sessions {
                        if !seen_recent.insert(session.fingerprint.clone()) {
                            continue;
                        }
                        let pos = self.positions.get(&session.fingerprint);
                        let resolved_path = self
                            .items
                            .iter()
                            .find(|item| item.fingerprint == session.fingerprint && !item.is_missing)
                            .map(|m| PathBuf::from(&m.file_path))
                            .or_else(|| self.remote_stream_urls.get(&session.fingerprint).map(PathBuf::from))
                            .or_else(|| {
                                self.state
                                    .network_tiles
                                    .get(&session.fingerprint)
                                    .filter(|m| !m.file_path.is_empty())
                                    .map(|m| PathBuf::from(&m.file_path))
                            })
                            .or_else(|| {
                                valor_core::network_history::is_network(&session.fingerprint)
                                    .then(|| PathBuf::from(&session.fingerprint))
                            });
                        let Some(path) = resolved_path else { continue };
                        let title = if !session.item_title.trim().is_empty() {
                            session.item_title.clone()
                        } else {
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        };
                        let dur = pos.map_or(session.end_pos_secs.max(0.), |p| p.duration_secs.max(0.));
                        let prog = pos.map_or(0., |p| {
                            if p.duration_secs > 0. {
                                (p.position_secs / p.duration_secs).clamp(0., 1.) as f32
                            } else {
                                0.
                            }
                        });
                        recent_entries.push(Entry {
                            title,
                            audio: valor_core::path_utils::audio_mime(&path).is_some(),
                            path,
                            fingerprint: session.fingerprint.clone(),
                            duration: dur,
                            progress: prog,
                            watched: session.completed || pos.is_some_and(|p| p.completed),
                        });
                        if recent_entries.len() >= 30 {
                            break;
                        }
                    }
                    lib.recent = std::sync::Arc::new(recent_entries);
                    lib.network = self
                        .state
                        .network_tiles
                        .values()
                        .filter(|m| !m.file_path.is_empty())
                        .map(|m| {
                            let pos = self.positions.get(&m.fingerprint);
                            Entry {
                                title: m.title.clone(),
                                audio: false,
                                path: PathBuf::from(&m.file_path),
                                fingerprint: m.fingerprint.clone(),
                                duration: m.duration,
                                progress: pos.map_or(0., |v| {
                                    (v.position_secs / v.duration_secs.max(1.)).clamp(0., 1.) as f32
                                }),
                                watched: pos.is_some_and(|v| v.completed),
                            }
                        })
                        .collect();
                    lib.playlists=self.state.playlists.iter().map(|p|(p.id.clone(),p.name.clone())).collect();
                    lib.playlist_counts = self.state.playlists.iter().map(|p|(p.id.clone(), p.item_ids.len())).collect();
                    lib.playlist_items = self
                        .state
                        .playlists
                        .iter()
                        .map(|p| {
                            let entries = p
                                .item_ids
                                .iter()
                                .filter_map(|id| {
                                    if let Some(m) = self.items.iter().find(|it| it.id == *id || it.file_path == *id) {
                                        let pos = self.positions.get(&m.fingerprint);
                                        let path = std::path::PathBuf::from(&m.file_path);
                                        let audio = valor_core::path_utils::audio_mime(&path).is_some();
                                        return Some(valor_ui::skins::vlc::data::Entry {
                                            path,
                                            title: m.title.clone(),
                                            fingerprint: m.fingerprint.clone(),
                                            duration: m.duration,
                                            audio,
                                            progress: pos.map_or(0., |v| (v.position_secs / v.duration_secs.max(1.)).clamp(0., 1.) as f32),
                                            watched: pos.is_some_and(|v| v.completed),
                                        });
                                    }
                                    if id.starts_with("http://") || id.starts_with("https://") {
                                        let path = std::path::PathBuf::from(id);
                                        let matched_remote = self
                                            .state
                                            .all_remote_items
                                            .iter()
                                            .find(|r| r.matches_stream(id));
                                        let title = matched_remote
                                            .map(|r| r.playback_title())
                                            .unwrap_or_else(|| {
                                                id.rsplit('/').next().unwrap_or(id).split('?').next().unwrap_or(id).to_string()
                                            });
                                        let fp = matched_remote
                                            .map(|r| r.fingerprint.clone())
                                            .unwrap_or_else(|| id.clone());
                                        let pos = self.positions.get(&fp);
                                        return Some(valor_ui::skins::vlc::data::Entry {
                                            path,
                                            title,
                                            fingerprint: fp,
                                            duration: pos.map_or(0., |v| v.duration_secs),
                                            audio: false,
                                            progress: pos.map_or(0., |v| (v.position_secs / v.duration_secs.max(1.)).clamp(0., 1.) as f32),
                                            watched: pos.is_some_and(|v| v.completed),
                                        });
                                    }
                                    None
                                })
                                .collect();
                            (p.id.clone(), entries)
                        })
                        .collect();
                    lib.favorites=self.state.favourites.clone();
                    lib.revision=Some(rev);
                }
            }
            if self.state.settings.skin_id == "vlc"
                && (self.player_ui.vlc_loaded_token != Some(snapshot.token)
                    || snapshot.video_width > 0 && !self.player_ui.vlc_video_ready)
            {
                self.player_ui.vlc_loaded_token = Some(snapshot.token);
                self.player_ui.vlc_video_ready = snapshot.video_width > 0;
                self.player_ui.vlc_video_tracks = self.player.video_tracks();
                self.player_ui.vlc_recent = self
                    .player_ui
                    .vlc_library
                    .recent
                    .iter()
                    .take(15)
                    .map(|e| e.path.clone())
                    .collect();
            }

            self.player_ui.auto_next = self.state.settings.auto_next
                && !(self.state.settings.skin_id == "vlc" && self.state.settings.vlc_output.stop_after_each);
            self.player_ui.auto_skip_intro = self.state.settings.auto_skip_intro;
            self.player_ui.auto_skip_outro = self.state.settings.auto_skip_outro;
            self.player_ui.skip_secs = f64::from(self.state.settings.skip_secs.max(1));
            self.player_ui.timeline_peek = self.state.settings.timeline_peek;
            self.player_ui.ambiance_glow = self.state.settings.ambiance_glow;
            self.player_ui.hdr_tm_enabled = self.state.settings.tone_mapping_mode != "clip";
            self.player_ui.vlc_subtitle_gap = self.state.settings.vlc_subtitle_gap.clamp(4, 44);
            self.player_ui.player_skin = if self.state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                "cinema".to_string()
            } else if self.state.settings.skin_id.eq_ignore_ascii_case("vlc") {
                "vlc".to_string()
            } else if self.state.settings.skin_id.eq_ignore_ascii_case("tissuepaper") {
                "tissuepaper".to_string()
            } else {
                "default".to_string()
            };
            self.player_ui.preferred_audio_lang = self.state.settings.default_audio_lang.clone();
            self.player_ui.preferred_sub_lang = self.state.settings.default_sub_lang.clone();
            self.player_ui.prefers_reduced_motion = self.state.settings.prefers_reduced_motion;

            let ser_sig = (
                snapshot.token,
                snapshot.path.clone(),
                self.state.data_revision,
                self.player_ui.bookmarks.len(),
                self.state.tmdb_series_cache.len(),
            );
            let cur_path_str = snapshot
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let base_stream_url = cur_path_str
                .split("&quality=")
                .next()
                .and_then(|s| s.split("?quality=").next())
                .unwrap_or(&cur_path_str);
            let matched_remote = peer_index.and_then(|i| self.state.all_remote_items.get(i))
                .or_else(|| self.state.all_remote_items.iter().find(|r|
                    r.stream_url == cur_path_str || r.stream_url == base_stream_url));
            let mut refresh_network_tiles = false;
            while let Ok((head_url, resolved)) = self.remote_name_rx.try_recv() {
                if let Some(ref title) = resolved {
                    if cur_path_str == head_url && self.player_ui.remote_title.is_none() {
                        self.player_ui.bookmark_fingerprint = None;
                        self.player_ui.remote_title = Some(title.clone());
                    }
                    if self.opening_media.as_deref() == Some("Remote Media") {
                        self.opening_media = Some(title.clone());
                    }
                }
                let resolved_fp = valor_core::network_history::key(&head_url);
                if let Some(ref title) = resolved {
                    self.remote_name_cache.insert(resolved_fp, Some(title.clone()));
                }
                self.remote_name_cache.insert(head_url, resolved);
                refresh_network_tiles = true;
            }
            if matched_remote.is_none() && (cur_path_str.starts_with("http://") || cur_path_str.starts_with("https://")) {
                maybe_queue_remote_head(&cur_path_str, &mut self.remote_name_cache, &self.remote_name_tx);
            }
            self.player_ui.remote_title = matched_remote
                .map(|r| r.playback_title())
                .or_else(|| self.remote_name_cache.get(&cur_path_str).and_then(|v| v.clone()));
            if let Some(rm) = matched_remote {
                if rm.stream_url.contains("/api/valor/stream/") {
                    // Ladder from the server detail/items payload when
                    // available (exact rungs below the source height);
                    // Auto is always first and is the playback default.
                    let ladder: Vec<String> = if !rm.quality_ladder.is_empty() {
                        rm.quality_ladder.clone()
                    } else {
                        let mut v = vec!["Auto".to_string(), "Original".to_string()];
                        let h = rm.height.unwrap_or(1080);
                        for q in [1080u32, 720, 480, 360] {
                            if q < h { v.push(format!("{q}p")); }
                        }
                        v
                    };
                    let base_u = rm.stream_url.clone();
                    // Strip any existing quality params: the switch handler
                    // rebuilds the token via valor_open_url; these URLs are
                    // display/navigation fallbacks.
                    let clean_base = base_u.split("&quality=").next().unwrap_or(&base_u).split("?quality=").next().unwrap_or(&base_u).to_string();
                    let sep = if clean_base.contains('?') { '&' } else { '?' };
                    self.player_ui.remote_resolutions = ladder
                        .iter()
                        .map(|label| {
                            let tok = label.to_ascii_lowercase();
                            if tok == "original" {
                                (label.clone(), clean_base.clone())
                            } else {
                                (label.clone(), format!("{clean_base}{sep}quality={tok}"))
                            }
                        })
                        .collect();
                    // Active highlight follows what the player core is
                    // actually delivering (snapshot token), so Auto shows
                    // selected on open and a concrete rung after an
                    // Auto switch lands.
                    let active_tok = snapshot.active_quality.to_ascii_lowercase();
                    if let Some(idx) = self.player_ui.remote_resolutions.iter().position(|(label, _)| {
                        let t = label.to_ascii_lowercase();
                        t == active_tok || (!active_tok.is_empty() && t == "auto" && active_tok == "auto")
                    }) {
                        self.player_ui.active_remote_resolution_idx = idx;
                    }
                } else {
                    self.player_ui.remote_resolutions = rm.resolutions.clone();
                }
            } else {
                self.player_ui.remote_resolutions.clear();
            }
            let ser_sig_id = egui::Id::unique("valor_player_series_sig");
            let prev_ser_sig: Option<(u64, Option<PathBuf>, u64, usize, usize)> =
                ctx.data(|d| d.get_temp(ser_sig_id));
            if prev_ser_sig.as_ref() != Some(&ser_sig) {
                ctx.data_mut(|d| d.insert_temp(ser_sig_id, ser_sig));
                // Direct links live in history and archive entries can have stale server metadata.
                // Use the same mapped inventory as the show detail page.
                let mapped = if valor_core::network_history::is_network(&cur_path_str) {
                    self.state.library_cache.series.iter().find(|card| card.episodes.iter().any(|ep| {
                        ep.file_path == cur_path_str && self.state.tmdb_overrides.get(&ep.fingerprint)
                            .is_some_and(|ov| ov.series_title.is_some())
                    }))
                } else { None };
                self.player_ui.series_data = valor_ui::series_provider::build_series_data(
                    snapshot.path.as_deref(),
                    mapped.map_or(self.items.as_slice(), |card| card.episodes.as_slice()),
                    if mapped.is_some() { &[] } else { &self.state.all_remote_items },
                    &self.positions,
                    &self.player_ui.bookmarks,
                    &self.state.tmdb_series_cache,
                ).map(Arc::new);
            }
            let mut artwork = |ep: &valor_ui::series_provider::EpisodeInfo| {
                let fingerprint = if ep.fingerprint.is_empty() && snapshot.queue.get(snapshot.queue_index + 1).is_some_and(|entry| entry.path.to_string_lossy() == ep.id) {
                    self.items.iter().find(|item| valor_ui::series_provider::norm_path_eq(&item.file_path, &ep.id))
                        .map(|item| item.fingerprint.as_str()).unwrap_or("")
                } else {
                    &ep.fingerprint
                };
                let path = valor_ui::media_pages::thumbnail_path(fingerprint).or_else(|| {
                    let url = ep.thumbnail_url.as_deref()?;
                    let path = std::path::Path::new(url);
                    if path.is_file() { Some(path.to_owned()) } else { valor_ui::media_pages::still_path_for(url) }
                });
                let key = if fingerprint.is_empty() { &ep.id } else { fingerprint };
                self.textures.get_or_request(&ctx, key, path.as_ref()).map(|tex| tex.id())
            };
            valor_ui::cast_ui::begin_player_cast(&ctx, &mut self.state);
            // Handle remote failures once, before the skin can open a second error layer.
            let remote_error = player_error_display.as_deref()
                .filter(|_| is_remote && snapshot.state == PlaybackState::Error);
            if self.state.settings.skin_id == "vlc" && snapshot.path.is_some() {
                file_preferences::Active::begin(&mut self.file_preferences, &self.db, &ctx,
                    &snapshot, &mut self.player_ui, player, &self.state.settings);
            } else if let Some(mut prefs) = self.file_preferences.take() {
                prefs.flush(&self.db);
                sound::SoundPreferences::default().restore(player, &mut self.player_ui, &self.state.settings);
                player.set_video_preferences((&self.state.settings).into());
            }
            let mut action = valor_ui::player_ui::show_with_artwork(
                &mut player_ui,
                &snapshot,
                tokens,
                icons,
                Some(video_shape),
                &mut self.player_ui,
                player_error_display.as_deref().filter(|_| remote_error.is_none()),
                &mut send,
                Some(&mut artwork),
            );
            if waiting && remote_error.is_none() && snapshot.video_width > 0 && player_error_display.is_none() {
                let art = self.opening_art.as_ref().and_then(|fp| self.state.tmdb_library_details.get(fp));
                if let Some(path) = art.and_then(|info| info.backdrop_path.as_ref().or(info.poster_path.as_ref())) {
                    if let Some(tex) = self.textures.get_or_request(&ctx, &path.to_string_lossy(), Some(path)) {
                        valor_ui::design_tokens::paint_cover_image(ui, tex, video_rect, egui::CornerRadius::ZERO);
                    }
                }
                ui.painter().rect_filled(video_rect, 0, egui::Color32::from_black_alpha(155));
                valor_ui::spinner::playback_spinner(ui, video_rect.center(),
                    valor_ui::spinner::cinema_radius(video_rect), stream_ui::RED, stream_reduced);
            }
            if let Some(raw) = remote_error {
                use valor_ui::playback_dialog::Choice;
                match stream_ui::remote_issue(ui, stream_reduced, raw, stream_ui::Recovery::Retry) {
                    Some(Choice::Retry) => {
                        if let Some(stream) = &self.network.stream {
                            if let Some(url) = snapshot.path.as_deref().and_then(|p| p.to_str()) {
                                stream.retry_access(url);
                            }
                        }
                        send(PlayerCommand::Retry { token: snapshot.token });
                        action.retry_playback = true;
                    }
                    Some(Choice::Back) => action.leave = true,
                    None => {}
                }
            }
            if cur_path_str.starts_with("http://127.0.0.1:") && cur_path_str.contains("/valor-zip/") {
                let marker = self.player_ui.zip_auto_skip(&snapshot, &mut |cmd| {
                    action.skips_delta = action.skips_delta.saturating_add(1);
                    send(cmd);
                });
                // Metadata lookup must not throttle playable opening packets.
                let until_skip = if self.player_ui.skip_transition.is_some() {
                    Some(0.)
                } else {
                    marker.map(|(distance, _)| distance)
                };
                // Keep the small startup/skip window until the decoder has
                // moved off the old range, even if the UI already shows the target.
                let ready = snapshot.duration_secs > 1.0
                    && snapshot.state != PlaybackState::Loading && !snapshot.seek_in_progress;
                if ready {
                    player.update_zip_buffer(snapshot.token, until_skip);
                }
                if let Some(stream) = &self.network.stream {
                    if let Some(end) = self.player_ui.zip_landing {
                        stream.warm_skip(&cur_path_str, end, snapshot.duration_secs);
                    }
                    stream.update_playback(&cur_path_str, &snapshot, until_skip,
                        self.player_ui.auto_next, marker.is_some_and(|(_, terminal)| terminal), &zip_opening);
                    player.prepare_zip_next(stream, &cur_path_str, snapshot.token);
                }
            } else if (cur_path_str.starts_with("http://") || cur_path_str.starts_with("https://"))
                && snapshot.duration_secs > 1.0
            {
                let outro_secs = (self.player_ui.auto_skip_outro && !self.player_ui.no_outro)
                    .then(|| {
                        self.player_ui
                            .bookmarks
                            .iter()
                            .filter(|b| {
                                !self.player_ui.skipped_segment_ids.contains(&b.id)
                                    && !self.player_ui.dismissed_segment_ids.contains(&b.id)
                                    && matches!(b.category.to_ascii_lowercase().as_str(), "credits" | "outro")
                                    && b.end_secs.unwrap_or(snapshot.duration_secs)
                                        >= snapshot.duration_secs - 0.5
                            })
                            .map(|b| b.start_secs)
                            .min_by(f64::total_cmp)
                    })
                    .flatten();
                player.update_disk_outro(snapshot.token, outro_secs);
            }
            if let Some(prefs) = &mut self.file_preferences {
                prefs.observe(&ctx, &self.db, &self.player_ui, &self.state.settings, &mut action,
                    &audio_changes, &track_changes, player);
                audio_changes.retain(|c| matches!(c, PlayerCommand::SetAudioDevice { .. }));
            } else if let Some(ref sk) = active_series_key {
                for tc in track_changes {
                    self.sound.series_tracks.record_command(sk, &snapshot.tracks, &tc, &self.db);
                }
            }
            for change in audio_changes {
                self.sound.remember(change, &self.player_ui, &mut self.state.settings);
                ctx.request_repaint();
            }
            if waiting && !self.state.cast_modal_open && player_error_display.is_none() {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                if cancel_wait {action.leave=true;}
            }
            if action.toggle_auto_next {
                self.state.settings.auto_next = self.player_ui.auto_next;
                self.state.persist_settings();
            }
            if action.retry_playback {
                // The player UIs already sent PlayerCommand::Retry; this
                // just clears the terminal error card so the retry
                // progress (Buffering) is what the user sees.
                self.player_error = None;
            }
            if action.open_cast_picker {
                self.state.cast_modal_open = !self.state.cast_modal_open;
                if self.state.cast_modal_open {
                    self.state.cast_target_path = snapshot.path.clone();
                    if self.state.settings.discover_cast() { self.cast.rescan(); }
                }
                ctx.request_repaint();
            }
            if self.state.cast_modal_open {
                self.state.cast_target_start_secs = snapshot.position_secs.max(0.0);
            }
            valor_ui::cast_ui::render_player_cast(&mut player_ui, player_rect, &mut self.state, tokens);
            if action.download_clicked {
                if self.download.is_some() {
                    self.state.pause_download = true;
                } else if let Some(url) = snapshot.path.as_deref().and_then(|p| p.to_str()) {
                    self.download_current(url, snapshot.title.as_deref(), peer_index);
                }
            }
            if refresh_network_tiles {
                self.rebuild_network_tiles();
            }
            if let Some(q_idx) = action.switch_remote_resolution {
                if let Some((qlabel, next_url)) = self.player_ui.remote_resolutions.get(q_idx).cloned() {
                    self.player_ui.active_remote_resolution_idx = q_idx;
                    let pos = self
                        .player_ui
                        .position_preview
                        .unwrap_or(snapshot.position_secs)
                        .max(0.0);
                    let quality_owned = qlabel.to_ascii_lowercase();
                    // Explicit popover choice always wins over the Auto
                    // default in `valor_open_url` — including Original.
                    let quality = Some(quality_owned.as_str());
                    let (open_url, server_started) =
                        self.valor_open_url(&PathBuf::from(next_url), pos, quality);
                    if !self.player.switch_quality(open_url.clone()) {
                        self.begin_opening(
                            snapshot
                                .title
                                .clone()
                                .unwrap_or_else(|| "Switching quality…".to_string()),
                        );
                        let _ = self.player.send(PlayerCommand::Open {
                            paths: std::iter::once(open_url).chain(snapshot.queue.iter().skip(snapshot.queue_index + 1).map(|e| e.path.clone())).collect(),
                            start_index: 0,
                            start_position_secs: pos,
                            origin: valor_player::OpenOrigin::default(),
                            server_started,
                        });
                    }
                }
            }
            if let Some(item_id) = action.play_item_id {
                if let Some(path) = snapshot.path.as_deref() {
                    self.save_playback_session(
                        path,
                        snapshot.position_secs,
                        snapshot.duration_secs,
                    );
                }
                let resume_pos = if self.state.settings.save_playback_progress && !self.is_local_clip(std::path::Path::new(&item_id)) {
                    self.player_ui
                        .series_data
                        .as_ref()
                        .and_then(|s| s.seasons.iter().flat_map(|se| se.episodes.iter()).find(|e| e.id == item_id))
                        .map(|e| e.resume_position)
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                if let Some(index)=snapshot.queue.iter().position(|q|q.path.to_str()==Some(&item_id) && (item_id.contains("/valor-zip/") || item_id.contains("/valor-torrent/"))){
                    let _=self.player.send(PlayerCommand::JumpToQueue{token:snapshot.token,index});
                    return;
                }
                if self.resume_archive(std::path::Path::new(&item_id),resume_pos){return;}
                if self.resume_torrent(std::path::Path::new(&item_id),resume_pos){return;}
                let (open_path, server_started) = self.valor_open_url(&PathBuf::from(item_id.clone()), resume_pos, None);
                let _ = self.player.send(PlayerCommand::Open {
                    paths: self.playback_paths(std::path::Path::new(&item_id), open_path),
                    start_index: 0,
                    start_position_secs: resume_pos,
                    origin: valor_player::OpenOrigin::default(),
                server_started,
                });
            }
            if separate && action.close_window {
                action.close_window = false;
                action.leave = true;
            }
            if action.close_window {
                if let Some(path) = snapshot.path.as_deref() {
                    self.save_playback_session(
                        path,
                        snapshot.position_secs,
                        snapshot.duration_secs,
                    );
                }
                self.close_window(&ctx, false);
                return;
            }
            if action.minimize_window {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if action.maximize_window {
                let is_fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                if is_fs {
                    self.is_fullscreen = false;
                    self.player_ui.is_fullscreen = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                } else {
                    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
            }
            if self.state.settings.skin_id == "vlc" && self.state.settings.vlc_output.fullscreen
                && self.state.settings.vlc_output.video && !self.is_pip && !self.player_ui.audio_only
                && snapshot.video_width > 0 && snapshot.video_height > 0 {
                let key = egui::Id::unique("vlc_fullscreen_started");
                if ctx.data(|d| d.get_temp::<u64>(key)) != Some(snapshot.token) {
                    ctx.data_mut(|d| d.insert_temp(key, snapshot.token));
                    if !self.is_fullscreen { action.toggle_fullscreen.get_or_insert(true); }
                }
            }
            if let Some(fullscreen) = action.toggle_fullscreen {
                self.is_fullscreen = fullscreen;
                self.player_ui.is_fullscreen = fullscreen;
                if fullscreen {
                    self.set_window_pinned(&ctx, false);
                    #[cfg(target_os = "macos")]
                    if !separate { mac_window::prepare_fullscreen(_frame, &self.state.settings); }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
            if action.toggle_pip {
                if !self.is_pip {
                    if self.is_fullscreen {
                        self.is_fullscreen = false;
                        self.player_ui.is_fullscreen = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    self.pre_pip_inner_size =
                        ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
                    self.is_pip = true;
                    if self.state.settings.skin_id.eq_ignore_ascii_case("vlc") {
                        self.pre_pip_position = ctx.input(|i| i.viewport().outer_rect.map(|r| r.min));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(320., 290.)));
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(391., 339.)));
                        if let Some(pos) = self.pip_position {
                            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                        }
                        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("vlc_pip_queue"), false));
                        tracing::debug!(token=snapshot.token,"entering VLC PiP");
                    } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(260.0, 146.0)));
                    ctx.request_repaint();
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(420.0, 236.0)));
                    }
                } else {
                    self.exit_pip(&ctx);
                }
            }
            if let Some((rating_key, rating_val)) = action.episode_rating_update.take() {
                if let Err(error) = self.db.set_episode_rating(&rating_key, rating_val.as_deref()) {
                    tracing::warn!(%error, key = %rating_key, "Could not save episode rating");
                }
            }
            if action.skips_delta > 0 && snapshot.path.as_deref().is_some_and(|path|
                history_policy::Policy::for_path(&self.state.settings, path).history) {
                if let Some(fp) = self.player_ui.bookmark_fingerprint.as_deref() {
                    if let Err(error) = self.db.add_media_time_and_skips(fp, 0.0, action.skips_delta as u64) {
                        tracing::warn!(%error, "Could not record skip count");
                    } else {
                        let entry = self.state.media_telemetry.entry(fp.to_string()).or_insert_with(|| valor_core::models::MediaTelemetry {
                            fingerprint: fp.to_string(),
                            ..Default::default()
                        });
                        entry.skips_used += action.skips_delta as u64;
                    }
                }
            }
            if action.sync_to_trakt {
                if let Some(fp) = snapshot.path.as_deref().and_then(|path| self.fingerprint_for_path(path)) {
                    self.mark_played_on_trakt(&fp, snapshot.title.as_deref().unwrap_or_default(), false);
                }
            }
            if !action.bookmarks_added.is_empty() || !action.bookmarks_deleted.is_empty() {
                match self.db.apply_bookmark_edits(&action.bookmarks_added, &action.bookmarks_deleted) {
                    Ok(()) if !action.bookmarks_added.is_empty() => {
                        let to_push = action.bookmarks_added.clone();
                        std::thread::spawn(move || push_bookmarks_to_web_db(&to_push));
                    }
                    Ok(()) => {}
                    Err(error) => {
                        self.persistence_error("Could not save bookmark changes", error);
                        if let Some(fp) = self.player_ui.bookmark_fingerprint.as_deref() {
                            match self.db.get_bookmarks(fp) {
                                Ok(saved) => self.player_ui.bookmarks = saved,
                                Err(error) => tracing::warn!(%error, "Could not reload bookmarks"),
                            }
                        }
                    }
                }
            }
            if self.player_ui.player_skin == "vlc" {
                if let Some(section) = action.vlc_open_settings {
                    self.state.open_settings();
                    self.state.settings_section = section;
                    ctx.request_repaint();
                }
                if let Some(settings)=action.vlc_settings.take(){
                    let before = valor_player::service::VideoPreferences::from(&self.state.settings);
                    settings.apply(&mut self.state.settings);
                    if before != (&self.state.settings).into() {
                        self.apply_video_preferences();
                    }
                    tracing::debug!("Updated player preferences");
                    self.state.persist_settings();
                }
                if let Some((name,paths))=action.vlc_playlist.take(){
                    self.create_playlist(name,paths);
                    self.player_ui.vlc_library.revision=None;
                }
                if action.vlc_updates {
                    self.state.update_check_requested = true;
                    self.state.update_open = true;
                }
                if action.vlc_action == Some(ShellAction::QuitApplication) {
                    if self.state.settings.confirm_quit_while_playing && matches!(snapshot.state, PlaybackState::Playing|PlaybackState::Buffering|PlaybackState::Seeking) {
                        self.confirm_quit=true;
                        ctx.request_repaint();
                    } else {
                        self.request_quit(&ctx);
                    }
                    return;
                }
                let mut result = Ok(());
                if let Some(id) = action.vlc_video {
                    result = self.player.select_video_track(id);
                    self.player_ui.vlc_video_tracks = self.player.video_tracks();
                }
                if let Some(enabled) = action.vlc_deinterlace {
                    result = self.player.set_deinterlace(enabled);
                }
                if action.vlc_record {
                    if self.player_ui.vlc_recording {
                        result = self.capture.stop_clip(&self.player);
                        if result.is_ok() {
                            self.player_ui.vlc_recording = false;
                        }
                    } else {
                        match capture::recording(&self.state.settings.vlc_capture) {
                            Ok(Some(path)) => {
                                result = self.capture.start_clip(&self.player, path, self.state.settings.vlc_capture.remux_only);
                                self.player_ui.vlc_recording = result.is_ok();
                            }
                            Ok(None) => {}
                            Err(message) => result = Err(message.into()),
                        }
                    }
                    if let Err(error) = &result {
                        tracing::warn!(token = snapshot.token, %error, "Recording action failed");
                    }
                }
                if let Err(e) = result {
                    self.player_ui.playback_notice = Some((
                        e,
                        std::time::Instant::now() + std::time::Duration::from_secs(4),
                    ));
                }
                if let Some(cmd) = action.vlc_action.take() {
                    match cmd {
                        ShellAction::PlayPlaylist(_)
                        | ShellAction::ShufflePlaylist(_)
                        | ShellAction::CreatePlaylistWithItems { .. }
                        | ShellAction::DeletePlaylist(_)
                        | ShellAction::RenamePlaylist { .. }
                        | ShellAction::AddToPlaylist { .. }
                        | ShellAction::RemoveFromPlaylist { .. }
                        | ShellAction::OpenAddToPlaylistModal(_)
                        | ShellAction::OpenInExplorer(_)
                        | ShellAction::MarkMovieWatched { .. }
                        | ShellAction::ToggleFavourite(_)
                        | ShellAction::EnqueueMedia(_)
                        | ShellAction::AddFolderPicker
                        | ShellAction::ScanAllFolders
                        | ShellAction::ClearHistory { .. } => {
                            self.apply_shell_action(cmd,&ctx);
                            self.player_ui.vlc_library.revision=None;
                        }
                        _=>self.vlc_media_action(cmd,&snapshot, &ctx),
                    }
                }
                if let Some(url) = action.vlc_url.take() {
                    self.play_any_source(&url);
                }
                if action.vlc_toggle_top {
                    self.state.settings.always_on_top = !self.state.settings.always_on_top;
                }
                if action.vlc_snapshot {
                    let pixels = video_rect.size() * ctx.pixels_per_point();
                    if let Err(msg) = self.capture.start(&self.player, self.state.settings.vlc_capture.clone(),
                        snapshot.token, (pixels.x.round() as u32, pixels.y.round() as u32), &ctx) {
                        self.player_ui.playback_notice = Some((
                            msg.into(),
                            std::time::Instant::now() + std::time::Duration::from_secs(3),
                        ));
                    }
                }
                self.media_source_dialog(&ctx, false);
            }
            if action.add_to_queue {
                if let Some(mut paths) = rfd::FileDialog::new()
                    .add_filter(
                        "Media",
                        &["mp4", "mkv", "webm", "mov", "avi", "m4v", "ts"].into_iter().chain(valor_core::path_utils::AUDIO_EXTENSIONS.iter().copied()).collect::<Vec<_>>(),
                    )
                    .pick_files()
                {
                    self.music.separate(&mut paths,true);
                    if !paths.is_empty() {
                        let _ = self.player.send(PlayerCommand::Enqueue {
                            token: snapshot.token,
                            paths,
                        });
                    }
                }
            }
            if action.choose_subtitle {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Subtitles", &["srt", "ass", "ssa", "vtt", "sub"])
                    .pick_file()
                {
                    if let Err(error) = self.player.send(PlayerCommand::LoadSubtitle {
                        token: snapshot.token,
                        path,
                    }) {
                        tracing::warn!(%error, "Could not load subtitle file");
                    }
                }
            }
            // 33ms (~30fps) is enough for the seek bar / timecode; 16ms forced
            // a full egui repaint + layout every frame even when nothing moved.
            // mpv wakes the UI for each video frame. Keep a watchdog for audio-only
            // playback, stalled streams and missed notifications.
            if matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Loading | PlaybackState::Buffering) {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            if action.leave {
                if self.needs_sequential_leave_warning(&snapshot) {
                    self.pending_leave_confirm = Some(if action.leave_to_home { PendingLeave::Home } else { PendingLeave::Back });
                } else {
                    self.leave_video(&ctx, &snapshot);
                    if action.leave_to_home {
                        valor_ui::shell::vlc_home(&ctx, &mut self.state);
                    }
                }
            }
            if let Some(pending) = self.pending_leave_confirm {
                let cinema = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
                if let Some(choice) = valor_ui::playback_dialog::confirm_sequential_leave(
                    &ctx,
                    cinema,
                    matches!(pending, PendingLeave::Close),
                ) {
                    self.pending_leave_confirm = None;
                    if matches!(choice, valor_ui::playback_dialog::LeaveChoice::Leave) {
                        match pending {
                            PendingLeave::Back => self.leave_video(&ctx, &snapshot),
                            PendingLeave::Home => {
                                self.leave_video(&ctx, &snapshot);
                                valor_ui::shell::vlc_home(&ctx, &mut self.state);
                            }
                            PendingLeave::Close => self.request_quit(&ctx),
                        }
                    }
                }
            }
            });
            if !separate { return; }
        }

        // Ensure PiP / always-on-top / mini player are exited whenever playback returns to Idle
        if snapshot.state == PlaybackState::Idle {
            self.player_ui.mini_player = false;
        }
        if !mini_video_active && !separate {
            self.exit_pip(&ctx);
        }
        // Keep repainting while a magnet resolves so the spinner +
        // status text stay alive without any input.
        if self.resolving_magnet.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if self.resolving_magnet.is_some() || torrent_playback {
            // Refresh peer transfer counters off the UI thread.
            let poll_due = self.last_progress_poll.is_none_or(|last| {
                last.elapsed() >= std::time::Duration::from_millis(400)
            });
            if poll_due && self.progress_poll.as_ref().is_none_or(|task| task.is_finished()) {
                let torrent = Arc::clone(&self.torrent);
                self.last_progress_poll = Some(std::time::Instant::now());
                self.progress_poll = Some(std::thread::spawn(move || torrent.poll_progress()));
            }
        }

        // The shell can still be resolving a remote URL before mpv starts.
        if self.opening_media.is_none() && self.player_error.as_deref().is_some_and(|e|e.starts_with("VAL-101:")) {
            if stream_ui::remote_issue(ui, stream_reduced, "VAL-101", stream_ui::Recovery::Back).is_some() {
                self.player_error = None;
            }
            return;
        }
        // Peer speed is useful here, but torrent completion cannot predict playback readiness.
        if self.opening_media.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || (self.resolving_magnet.is_none() && self.opening_since.elapsed().as_secs() >= 35) {
                self.opening_token=self.opening_token.wrapping_add(1);
                    self.opening_media=None;
                self.resolving_magnet=None;
                self.network.abort_resume();
                self.torrent_ui.pending = None;
                self.torrent_ui.pending_resume = None;
                ctx.request_repaint();
                return;
            }
            let netflix = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
            let status_line = if self.resolving_magnet.is_some() {
                match self.torrent.progress() {
                    Some(p) if !p.status_text.is_empty() => p.status_text,
                    Some(p) if p.ready && p.total_bytes > 0 => {
                        let mbps = if p.download_speed_bps > 0 {
                            format!(" · {:.1} MB/s", p.download_speed_bps as f64 / 1_048_576.0)
                        } else {
                            String::new()
                        };
                        format!("Connecting to peers…{mbps}")
                    }
                    _ => "Connecting to peers…".to_string(),
                }
            } else { String::new() };
            if netflix && self.resolving_magnet.is_some() {
                if valor_ui::netflix_library::details::show_loading(&ctx, stream_reduced, Some(&status_line)) {
                    self.opening_token = self.opening_token.wrapping_add(1);
                    self.opening_media = None;
                    self.resolving_magnet = None;
                    self.torrent_ui.pending = None;
                    self.torrent_ui.pending_resume = None;
                    ctx.request_repaint();
                }
                return;
            }
            let poster = self.opening_art.clone().or_else(|| snapshot.path.as_deref().and_then(|path| {
                if !self.opening_poster.as_ref().is_some_and(|(since, cached, _)| *since == self.opening_since && cached == path) {
                    self.opening_poster = Some((self.opening_since, path.to_owned(), self.fingerprint_for_path(path)));
                }
                self.opening_poster.as_ref()?.2.clone()
            })).and_then(|fp| {
                    if let Some(info) = self.state.tmdb_library_details.get(&fp) {
                        for path in [info.backdrop_path.as_ref(), info.poster_path.as_ref()].into_iter().flatten() {
                            if let Some(texture) = self.textures.get_or_request(&ctx, &path.to_string_lossy(), Some(path)) {
                                return Some(texture.clone());
                            }
                        }
                    }
                    let path = valor_ui::media_pages::thumbnail_path(&fp)?;
                    self.textures.get_or_request(&ctx, &fp, Some(&path)).cloned()
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
                .show(ui, |ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, egui::CornerRadius::ZERO, egui::Color32::BLACK);
                    if let Some(tex) = &poster {
                        valor_ui::design_tokens::paint_cover_image(ui, tex, rect, egui::CornerRadius::ZERO);
                    }
                    {
                        let center = rect.center();
                        let radius = valor_ui::spinner::cinema_radius(rect);
                        if netflix {
                            ui.painter().rect_filled(rect, 0, egui::Color32::from_black_alpha(155));
                        }
                        valor_ui::spinner::playback_spinner(ui, center, radius, stream_ui::RED,
                            self.state.settings.prefers_reduced_motion);
                    }
                });
            if self.state.settings.prefers_reduced_motion {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            } else {
                ctx.request_repaint();
            }
            return;
        }

        if !ctx.egui_wants_keyboard_input() && self.matcher.is_none() && self.file_dialog.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
            self.state.close_popup();
            self.file_dialog = Some((FileDialogKind::Stream, String::new()));
        }

        if !ctx.egui_wants_keyboard_input() && self.matcher.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::S)) {
            self.state.close_popup();
            self.state.toggle_settings();
        }

        if !ctx.egui_wants_keyboard_input() {
            let (ctrl, shift) = ctx.input(|i| (if self.state.settings.skin_id == "vlc" { i.modifiers.command } else { i.modifiers.ctrl }, i.modifiers.shift));
            if ctrl {
                if shift && ctx.input(|i| i.key_pressed(egui::Key::O)) {
                    self.open_multiple_files();
                } else if ctx.input(|i| i.key_pressed(egui::Key::O)) {
                    self.open_single_file();
                } else if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                    self.apply_shell_action(ShellAction::OpenFolderPicker, &ctx);
                } else if ctx.input(|i| i.key_pressed(egui::Key::D)) {
                    self.file_dialog = Some((FileDialogKind::Disc, self.state.settings.disc_dialog_path()));
                } else if ctx.input(|i| i.key_pressed(egui::Key::N)) {
                    self.network.cancel_resume();
                    self.stream_bar = Some(Default::default());
                } else if self.state.settings.skin_id != "vlc" && ctx.input(|i| i.key_pressed(egui::Key::V)) {
                    self.open_from_clipboard();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Y)) {
                    self.save_playlist_to_file();
                } else if ctx.input(|i| i.key_pressed(egui::Key::R)) {
                    self.file_dialog = Some((FileDialogKind::ConvertSave, String::new()));

                } else if ctx.input(|i| i.key_pressed(egui::Key::Q)) {
                    self.request_quit(&ctx);
                }
            }
        }

        if !separate && ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            let current = ctx.input(|i| i.viewport().fullscreen.unwrap_or(self.is_fullscreen));
            self.is_fullscreen = !current;
            self.player_ui.is_fullscreen = self.is_fullscreen;
            if self.is_fullscreen {
                #[cfg(target_os = "macos")]
                mac_window::prepare_fullscreen(_frame, &self.state.settings);
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
        let os_is_light = matches!(ctx.system_theme(), Some(egui::Theme::Light));
        let share_stats_ts_id = egui::Id::unique("valor_share_stats_ts");
        let refresh_share_stats = ctx.data_mut(|d| {
            let now = std::time::Instant::now();
            match d.get_temp::<std::time::Instant>(share_stats_ts_id) {
                Some(t) if now.duration_since(t) < std::time::Duration::from_millis(500) => false,
                _ => {
                    d.insert_temp(share_stats_ts_id, now);
                    true
                }
            }
        });
        if refresh_share_stats {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            let share_stats = self.valor_share.stats();
            self.state.share_clients_connected = share_stats.clients_connected;
            self.state.share_active_streams = share_stats.active_streams;
            self.state.share_outgoing_mbps = share_stats.outgoing_mbps;
            self.state.share_stream_detail = share_stats.active_stream_detail;
        }
        let tok_sig = (
            self.state.settings.skin_id.clone(),
            self.state.settings.custom_skin_path.clone(),
            self.state.settings.theme_accent.clone(),
            self.state.settings.theme_mode.clone(),
            self.state.settings.accent_color.clone(),
            self.state.settings.theme_background.clone(),
            os_is_light,
        );
        let tok_cache_id = egui::Id::unique("valor_cached_target_tokens");
        type ThemeSignature = (String, String, String, String, String, String, bool);
        let cached: Option<(ThemeSignature, valor_ui::shell_tokens::ShellTokens)> = ctx.data(|d| d.get_temp(tok_cache_id));
        let target_tokens = if let Some((_prev_sig, prev_tok)) = cached.filter(|(s, _)| s == &tok_sig) {
            prev_tok
        } else {
            let mut tt = if !self.state.settings.custom_skin_path.trim().is_empty()
                || !matches!(
                    self.state.settings.skin_id.as_str(),
                    "" | "amber-dark" | "cnx"
                )
            {
                ShellTokens::from_skin_and_path(
                    &self.state.settings.skin_id,
                    &self.state.settings.custom_skin_path,
                )
            } else {
                ShellTokens::from_accent_and_mode(
                    &self.state.settings.theme_accent,
                    &self.state.settings.theme_mode,
                    os_is_light,
                )
            };
            let fixed_palette = matches!(self.state.settings.skin_id.as_str(), "netflix" | "oled-black" | "tissuepaper");
            if !fixed_palette
                && self.state.settings.theme_background.is_ascii()
            {
                if let Some(base) = valor_ui::skin::parse_hex_color(&self.state.settings.theme_background) {
                    tt.apply_background(base);
                }
            }
            if !fixed_palette
                && !self.state.settings.accent_color.trim().is_empty()
            {
                tt.apply_accent_hex(&self.state.settings.accent_color);
            }
            ctx.data_mut(|d| d.insert_temp(tok_cache_id, (tok_sig, tt.clone())));
            tt
        };
        self.tokens = target_tokens;
        if self.state.settings.skin_id == "vlc" {
            let scale = vlc_library_zoom(&ctx, self.state.settings.text_scale_pct);
            if scale != self.state.settings.text_scale_pct {
                self.state.settings.text_scale_pct = scale;
                self.state.persist_settings();
            }
        }
        let text_scale = (self.state.settings.text_scale_pct.clamp(80, 150) as f32) / 100.0;
        if (ctx.zoom_factor() - text_scale).abs() > 0.001 {
            ctx.set_zoom_factor(text_scale);
        }
        let reduce_motion = self.state.settings.reduce_motion_mode == "on"
            || self.state.settings.prefers_reduced_motion;
        let style_sig_id = egui::Id::unique("valor_dark_style_reduce_motion");
        let palette = (reduce_motion, self.tokens.chrome_bg, self.tokens.field_fill, self.tokens.accent,
            self.tokens.text_primary,self.tokens.hover_fill,self.tokens.divider);
        if ctx.data(|d| d.get_temp(style_sig_id)) != Some(palette) {
            ctx.data_mut(|d| d.insert_temp(style_sig_id, palette));
            for theme in [egui::Theme::Dark, egui::Theme::Light] {
                ctx.style_mut_of(theme, |s| {
                    s.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
                    s.visuals.window_fill = self.tokens.chrome_bg;
                    s.visuals.panel_fill = self.tokens.chrome_bg;
                    s.visuals.extreme_bg_color = self.tokens.field_fill;
                    s.visuals.override_text_color = Some(self.tokens.text_primary);
                    s.visuals.selection.bg_fill = self.tokens.soft_accent;
                    s.visuals.window_stroke = egui::Stroke::new(1., self.tokens.divider);
                    for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered,
                        &mut s.visuals.widgets.open, &mut s.visuals.widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(8);
                        w.fg_stroke.color = self.tokens.text_primary;
                        w.bg_stroke = egui::Stroke::new(1.,self.tokens.divider);
                    }
                    s.visuals.widgets.inactive.weak_bg_fill = self.tokens.field_fill;
                    s.visuals.widgets.hovered.weak_bg_fill = self.tokens.hover_fill;
                    s.visuals.widgets.open.weak_bg_fill = self.tokens.soft_accent;
                    s.visuals.widgets.active.weak_bg_fill = self.tokens.soft_accent;
                    s.animation_time = if reduce_motion { 0. } else { 1. / 12. };
                });
            }
        }
        valor_ui::media_pages::STILL_FETCH.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<String>(48);
            std::thread::spawn(move || {
                while let Ok(image) = rx.recv() {
                    tmdb_artwork(0, "episode", "w500", Some(&image));
                }
            });
            tx
        });
        let netflix = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
        if netflix && self.state.movie_logos.is_none() && !self.tmdb_token.is_empty() {
            let token = self.tmdb_token.clone();
            let (tx, rx) = mpsc::sync_channel::<(u64, egui::Context)>(48);
            self.state.movie_logos = Some(tx);
            std::thread::spawn(move || {
                while let Ok((id, ctx)) = rx.recv() {
                    let url = format!("https://api.themoviedb.org/3/movie/{id}/images?include_image_language=en,null");
                    let path = tmdb_get_json(&token, &url).and_then(|images| tmdb_logo(id, &images));
                    valor_ui::title_art::movie_logo_ready(&ctx, id, path);
                }
            });
        }
        if !self.state.tour.active() && !ctx.egui_wants_keyboard_input() && !self.state.search_focused
            && self.state.active_popup.is_none() && !self.state.in_settings()
            && !self.state.cast_modal_open && !self.state.theme_modal_open
            && self.state.selected_media_info.is_none() && self.matcher.is_none()
            && self.file_dialog.is_none() && self.stream_bar.is_none() && !self.network.busy()
            && self.pending_remove.is_none() && self.file_op.is_none() && self.state.share_modal.is_none() {
            self.music.shortcuts(&ctx);
        }
        let vlc_music=self.state.settings.skin_id=="vlc";
        ctx.data_mut(|d|d.insert_temp(egui::Id::unique("vlc_music_skin"),vlc_music));
        if (vlc_music && self.state.selected_nav==valor_ui::shell_state::NavItem::Home) || self.state.search_focused || self.state.active_popup == Some(valor_ui::shell_state::ActivePopupMenu::SmallSearch)
            || (!self.state.search_query.is_empty() && !self.state.search_dropdown_dismissed) {
            self.state.music_search = self.music.search_entries(&self.items, &self.state);
        } else {
            self.state.music_search.clear();
        }
        let show_cover = self.state.settings.skin_id != "vlc" || self.state.settings.vlc_window.show_cover;
        if self.music.transport(ui, &self.icons, &self.tokens, netflix, self.state.settings.audio_lyrics, show_cover) {
            self.state.selected_nav = NavItem::Music;
            self.state.selected_folder = None;
        }
        let renderer = ShellRenderer::new(&self.tokens, &self.icons);
        let mut hero_source = AppHeroPreviewSource {
            radius: if netflix { 22. } else { 14. },
            gate: &mut self.hero_autoplay,
            bridge: self.hero_preview.bridge(),
            error: self.hero_preview_error.clone(),
            seen: false,
            request: None,
        };
        let video_before = self.state.in_settings()
            .then(|| valor_player::service::VideoPreferences::from(&self.state.settings));
        let repeat_id = egui::Id::unique("vlc_active_queue_repeat");
        ctx.data_mut(|data| {
            if player_settings {
                data.insert_temp(repeat_id, snapshot.repeat);
            } else {
                data.remove::<valor_player::queue::RepeatMode>(repeat_id);
            }
        });
        let touring = self.state.tour.active();
        let mut overlay_requested = false;
        let action = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let result = renderer.show_with_music(
                    ui,
                    &mut self.state,
                    self.items.len(),
                    0,
                    &self.items,
                    &self.history,
                    &self.sessions,
                    &self.positions,
                    &mut self.textures,
                    (!separate && !mini_video_active && !self.network.busy()).then_some(&mut hero_source as &mut dyn valor_ui::hero_preview::HeroPreviewSource),
                    |ui, state| self.music.library(ui, &self.items, state, &self.icons, &self.tokens, netflix),
                );
                let library_overlay = valor_ui::hero_preview::take_overlay(ui.ctx());
                let overlay = archive_overlay.or_else(|| library_overlay.filter(|_| !self.network.busy()));
                if let Some(request) = overlay.filter(|_| !mini_video_active && !separate) {
                    let Some(path) = self.network.preview_path(&request.path, self.state.settings.network_cache, ui.ctx()) else {
                        return result;
                    };
                    overlay_requested = true;
                    // Overlay playback takes precedence over the home billboard.
                    hero_source.request = Some((path,request.start));
                    hero_source.seen = true;
                    let bridge=hero_source.bridge.clone();
                    // Pump the renderer during loading too. It preserves the artwork until a frame is ready.
                    request.painter.set(request.slot,video_surface(request.rect,hero_source.error.clone(),None,10.,SurfaceFit::Original,None,
                        move |fbo,w,h,_|bridge.render_frame(fbo,w,h)));
                }
                result
            })
            .inner;
        if touring && !self.state.tour.active() {
            if let Err(error) = self.db.set_kv("quick-tour-v1", "seen") {
                tracing::warn!(%error, "Could not save tour completion");
            }
        }
        if player_settings {
            if let Some(mode) = ctx.data(|data| data.get_temp::<valor_player::queue::RepeatMode>(repeat_id)) {
                if mode != snapshot.repeat {
                    let _ = self.player.send(PlayerCommand::SetRepeat { token: snapshot.token, mode });
                }
            }
        }
        self.music.dialogs(ui.ctx(), &mut self.state.settings, &self.icons, &self.tokens);
        let on_home = ((self.state.selected_nav == NavItem::Home && !self.network.busy()) || overlay_requested)
            && (self.state.selected_folder.is_none() || overlay_requested)
            && !self.state.in_settings() && !self.state.cast_modal_open
            && ctx.input(|i| i.viewport().visible().unwrap_or(true)
                && !i.viewport().minimized.unwrap_or(false) && !i.viewport().close_requested())
            && !matches!(action, ShellAction::PlayMediaFromMiniBar { .. } | ShellAction::PlayMedia(_)
                | ShellAction::ShufflePlay(_) | ShellAction::CloseWindow | ShellAction::MinimizeWindow);
        if !on_home {
            *hero_source.gate = Default::default();
        } else if !hero_source.seen {
            hero_source.gate.hidden();
        }
        if let Some((path, start)) = hero_source.request.filter(|_| on_home) {
            self.hero_preview.set_muted(self.state.hero_preview_muted);
            if overlay_requested || self.state.hero_preview_playing {
                self.hero_preview.play(&path, start);
                self.hero_preview.set_paused(false);
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else if self.hero_preview.is_active_for(&path) {
                self.hero_preview.set_paused(true);
            } else {
                self.hero_preview.stop();
            }
        } else {
            self.hero_preview.stop();
        }
        if let Some(folder) = ctx.data_mut(|data| data.remove_temp::<PathBuf>(egui::Id::unique("vlc_music_folder"))) {
            self.register_media_folder(folder);
        }
        if video_before.is_some_and(|before| before != (&self.state.settings).into()) {
            self.apply_video_preferences();
        }
        let brightness = self.state.settings.interface_brightness.clamp(50, 100);
        if brightness < 100 {
            let dim_alpha = ((100 - brightness) as f32 / 100.0 * 255.0).round() as u8;
            let screen_rect = ctx.input(|i| i.viewport_rect());
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("comfort_brightness_dim"),
            ))
            .rect_filled(screen_rect, 0.0, egui::Color32::from_black_alpha(dim_alpha));
        }
        self.render_file_operation(&ctx);
        if let Some(path) = self.pending_remove.clone() {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            egui::Window::new("Remove folder from library?")
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false).resizable(false).show(&ctx, |ui| {
                    ui.label(format!("Remove {name} from library? Files on disk are not touched. Watch history and bookmarks are kept."));
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() { self.pending_remove = None; }
                        if ui.button("Remove").clicked() {
                            match self.db.remove_folder_from_library(&path) {
                                Ok(()) => {
                                    self.forget_mount(&path);
                                    self.watches.remove(&path);
                                    self.pending_scans.remove(&path);
                                    self.folders.retain(|folder| folder != &path);
                                    self.state.remove_folder(&path);
                                    self.refresh_library_data();
                                    self.refresh_exclusions();
                                    self.pending_remove = None;
                                }
                                Err(error) => { tracing::error!("Could not remove library folder: {error}"); self.pending_remove = None; }
                            }
                        }
                    });
                });
        }
        if let Some(mut picker) = self.matcher.take() {
            let mut close = false;
            let modal = stream_ui::dialog(egui::Id::unique("tmdb_picker"))
                .show(&ctx, |ui| {
                    ui.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
                    if let Some(hit) = picker.show(ui, &self.tmdb_token, &self.state, &mut close) {
                        let id = hit.id;
                        let is_series_match = hit.media_type == "tv";
                        let selection = picker.mapping.as_ref().and_then(|m| m.selection());
                        if is_series_match && picker.single_link && selection.is_none() { return; }
                        let overrides: Vec<_> = picker.files.iter().map(|fp| {
                            let item = self.state.library_cache.active_items.iter().chain(self.items.iter())
                                .find(|it| it.fingerprint == *fp);
                            let numbers = if !is_series_match { (None, None) }
                                else if let Some((s,e)) = selection { (Some(s), Some(e)) }
                                else { (item.and_then(|i| i.season_number), item.and_then(|i| i.episode_number)) };
                            valor_core::models::MetadataOverride {
                                fingerprint: fp.clone(),
                                title: Some(hit.title.clone()),
                                year: hit.year.parse().ok(),
                                series_title: is_series_match.then(|| hit.title.clone()),
                                season_number: numbers.0,
                                episode_number: numbers.1,
                                updated_at: chrono::Utc::now(),
                            }
                        }).collect();
                        if let Err(err) = self.db.save_tmdb_mapping(&overrides, id) {
                            picker.status = format!("Could not save match — {err}");
                            return;
                        }
                        if self.player_ui.bookmark_fingerprint.as_ref().is_some_and(|fp| picker.files.contains(fp)) {
                            // Discard in-flight results for the previous identity, even on an immediate replay.
                            (self.bookmark_sync_tx, self.bookmark_sync_rx) = mpsc::channel();
                            self.player_ui.bookmark_fingerprint = None;
                            self.player_ui.bookmarks.clear();
                            self.player_ui.series_data = None;
                            self.player_ui.active_skip_prompt_started = None;
                        }
                        let old_series_key = picker.series.clone();
                        for ov in &overrides {
                            let fp = &ov.fingerprint;
                            let entry = self.state.media_telemetry.entry(fp.clone()).or_default();
                            entry.fingerprint = fp.clone();
                            entry.tmdb_id = Some(id);
                            entry.genres.clear();
                            entry.vote_average = hit.rating;
                            if selection.is_none() || !self.state.tmdb_library_details.get(fp)
                                .is_some_and(|info| info.tmdb_id == id && info.media_type == "tv") {
                                self.state.tmdb_library_details.remove(fp);
                            }

                            let local_item = self.items.iter_mut().find(|it| it.fingerprint == *fp);
                            self.state.tmdb_overrides.insert(fp.clone(), ov.clone());
                            if let Some(item) = local_item {
                                valor_ui::view_models::accept_override_locally(item, ov);
                                if !is_series_match {
                                    item.series_id = None;
                                    item.season_number = None;
                                    item.episode_number = None;
                                }
                            }
                        }
                        if let Some((season, _)) = selection {
                            ctx.data_mut(|d| d.remove::<String>(egui::Id::unique("library_movie")));
                            self.state.selected_series = Some(hit.title.trim().to_lowercase());
                            self.state.selected_series_season = Some(season);
                            self.state.selected_media_info = None;
                        }
                        if let Some(key) = &old_series_key {
                            let canon = valor_ui::shell_state::ShellState::tmdb_cache_key(key);
                            if selection.is_none() || !self.state.tmdb_series_cache.get(&canon).is_some_and(|info| info.tmdb_id == id) {
                                self.state.tmdb_series_cache.remove(&canon);
                            }
                            self.state.tmdb_attempted_at.remove(key);
                            if !is_series_match {
                                self.confirmed_series.remove(&canon);
                            }
                        }
                        if is_series_match {
                            let new_canon = valor_ui::shell_state::ShellState::tmdb_cache_key(&hit.title);
                            if selection.is_none() || !self.state.tmdb_series_cache.get(&new_canon).is_some_and(|info| info.tmdb_id == id) {
                                self.state.tmdb_series_cache.remove(&new_canon);
                            }
                            self.state.tmdb_attempted_at.remove(&hit.title.to_lowercase());
                            self.confirmed_series.insert(new_canon, id);
                        }
                        self.last_detail_request = None;
                        self.state.bump_data_revision();
                        self.state.ensure_library_models(&self.items, &self.positions);
                        let matched_items: Vec<_> = self
                            .items
                            .iter()
                            .chain(self.state.library_cache.active_items.iter())
                            .filter(|it| picker.files.contains(&it.fingerprint))
                            .cloned()
                            .collect();
                        self.refresh_matches(matched_items);
                        close = true;
                    }
                });
            if !close && !modal.should_close() {
                self.matcher = Some(picker);
            }
        }
        // The player and opening screens return before this shell-only point.
        let action = self.network.detail_action.take().unwrap_or(action);
        let action = if action == ShellAction::None && snapshot.state == PlaybackState::Idle
            && self.opening_media.is_none() && self.matcher.is_none() && self.pending_remove.is_none() && self.file_op.is_none()
            && self.file_dialog.is_none() && self.stream_bar.is_none() && !self.network.busy()
            && self.clipboard_error.is_none() && self.clipboard_check.is_none()
            && !self.state.in_settings() && !self.state.cast_modal_open
            && !self.state.theme_modal_open && self.state.selected_media_info.is_none()
            && self.state.active_popup.is_none() && !self.state.network_connecting_server
            && self.state.share_modal.is_none()
            && ctx.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false))
            && self.lan.prompts.show(&ctx, &mut self.state, &self.tokens) {
            ShellAction::ConnectNewServer
        } else { action };
        self.apply_shell_action(action, &ctx);

        if let Some(mut bar) = self.stream_bar.take() {
            match bar.show_themed(&ctx, &self.tokens) {
                clipboard::StreamAction::Keep => self.stream_bar = Some(bar),
                clipboard::StreamAction::Close => self.network.cancel_resume(),
                clipboard::StreamAction::Play(url) => {
                    if self.network.resuming() {
                        self.network.submit(url);
                    } else {
                        self.play_any_source(&url);
                    }
                }
            }
        }
        self.media_source_dialog(&ctx, netflix);
        self.state.flush_settings_on_leave();
        if mini_video_active {
            self.render_in_app_mini_video(&ctx, mini_t, trim, fill);
        }
    }
}

impl ValorShellApp {
    fn media_source_dialog(&mut self, ctx: &egui::Context, netflix: bool) {
        if let Some((kind, mut input_val)) = self.file_dialog.take() {
            let (title, hint, action_lbl) = match kind {
                FileDialogKind::Disc => (
                    "Open Disc",
                    "Local drive path or ISO file",
                    "Play",
                ),
                FileDialogKind::CaptureDevice => (
                    "Open Capture Device",
                    "Capture source (e.g. desktop:// or dshow://)",
                    "Open",
                ),
                FileDialogKind::ConvertSave => (
                    "Convert / Save",
                    "Source media file path",
                    "Select Output...",
                ),
                FileDialogKind::Stream => {
                    ("Stream Media", "Stream source URL or file path", "Stream")
                }
                FileDialogKind::EnqueueStream => (
                    "Add Remote Media to Queue",
                    "Stream source URL or file path",
                    "Add to Queue",
                ),
            };
            let palette = valor_ui::music_eq::palette(&self.tokens, netflix);
            let mut submit = false;
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::unique("media_source_dialog"))
                .frame(
                    egui::Frame::new()
                        .fill(palette.chrome_bg)
                        .inner_margin(22)
                        .stroke(egui::Stroke::new(1., palette.divider))
                        .corner_radius(18),
                )
                .backdrop_color(egui::Color32::from_black_alpha(154))
                .show(ctx, |ui| {
                    use egui::{
                        vec2, Align, Align2, Button, FontId, Layout, Rect, RichText, Sense,
                    };
                    let width = (ctx.content_rect().width() - 80.).min(436.);
                    ui.set_width(width);
                    let (header, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
                    let badge = Rect::from_min_size(header.min, vec2(36., 36.));
                    ui.painter().rect_filled(badge, 10, palette.soft_accent);
                    self.icons.paint_icon(
                        ui,
                        if matches!(kind, FileDialogKind::Stream | FileDialogKind::EnqueueStream) {
                            "globe"
                        } else {
                            "folder-open"
                        },
                        badge.shrink(8.),
                        palette.accent,
                    );
                    ui.painter().text(
                        header.left_center() + vec2(48., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(20.),
                        palette.text_primary,
                    );
                    ui.add_space(14.);
                    ui.label(RichText::new(hint).size(13.).color(palette.text_secondary));
                    ui.add_space(3.);
                    let edit = egui::Frame::new()
                        .fill(palette.field_fill)
                        .corner_radius(10)
                        .stroke(egui::Stroke::new(1., palette.divider_strong))
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut input_val)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(width - 26.)
                                    .hint_text(if matches!(kind, FileDialogKind::Stream | FileDialogKind::EnqueueStream) {
                                        "https://…  or  /path/to/file"
                                    } else {
                                        ""
                                    })
                                    .text_color(palette.text_primary),
                            )
                        })
                        .inner;
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if !edit.has_focus() && !enter {
                        edit.request_focus();
                    }
                    ui.add_space(15.);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let valid = if kind == FileDialogKind::Disc {
                            valor_core::settings::Settings::valid_disc_path(input_val.trim())
                        } else {
                            !input_val.trim().is_empty()
                        };
                        let button = |name: &str, primary: bool| {
                            Button::new(RichText::new(name).size(13.).color(if primary {
                                palette.text_on_accent
                            } else {
                                palette.text_primary
                            }))
                            .min_size(vec2(94., 36.))
                            .corner_radius(10)
                            .fill(if primary {
                                palette.accent
                            } else {
                                palette.field_fill
                            })
                            .stroke(egui::Stroke::NONE)
                        };
                        submit = valid && enter;
                        submit |= ui.add_enabled(valid, button(action_lbl, true)).clicked();
                        cancel = ui.add(button("Cancel", false)).clicked();
                        if matches!(
                            kind,
                            FileDialogKind::Disc
                                | FileDialogKind::ConvertSave
                                | FileDialogKind::Stream
                                | FileDialogKind::EnqueueStream
                        ) && (self.state.settings.skin_id != "vlc" || self.state.settings.vlc_window.file_browser_in_open)
                            && ui.add(button("Browse…", false)).clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new().pick_file() {
                                input_val = path.to_string_lossy().into_owned();
                            }
                        }
                    });
                });
            if submit {
                let target = input_val.trim().to_string();
                if kind == FileDialogKind::EnqueueStream {
                    let token = self.player.snapshot().read().token;
                    let paths = self.expand_single(vec![PathBuf::from(target)]);
                    if !paths.is_empty() {
                        if let Err(error) = self.player.send(PlayerCommand::Enqueue { token, paths }) {
                            tracing::warn!(token, %error, "Could not enqueue remote stream");
                        }
                    }
                } else if matches!(kind, FileDialogKind::ConvertSave) {
                    if let Some(out) = rfd::FileDialog::new()
                        .set_file_name("converted.mp4")
                        .save_file()
                    {
                        let _ = std::process::Command::new(
                            valor_cast::find_binary("ffmpeg")
                                .unwrap_or_else(|| PathBuf::from("ffmpeg")),
                        )
                        .args(["-y", "-i", &target, "-c", "copy"])
                        .arg(&out)
                        .spawn();
                    }
                } else if cfg!(target_os = "macos") && kind == FileDialogKind::Disc
                    && self.state.settings.skin_id == "vlc" {
                    #[cfg(target_os = "macos")]
                    {
                        unsafe extern "C" { fn valor_disc_open(path: *const std::ffi::c_char, system: bool) -> i32; }
                        let result = std::ffi::CString::new(target.as_bytes()).map_or(1, |path| {
                            // The native controller copies the path synchronously on the AppKit thread.
                            unsafe { valor_disc_open(path.as_ptr(), self.state.settings.vlc_defaults.system_disc_menu) }
                        });
                        if result == 0 {
                            self.stop_foreground_activities(ctx);
                            tracing::info!("Opened embedded disc player");
                        } else {
                            tracing::warn!(result, "Embedded disc open failed");
                            let reason = match result {
                                1 => "Choose a mounted DVD or Blu-ray folder, or a local ISO file.",
                                2 => "Install the signed VideoLAN VLC 3 app in Applications to play disc menus.",
                                _ => "Could not start disc playback. Check the disc and try again.",
                            };
                            rfd::MessageDialog::new().set_title("Open Disc").set_description(reason).show();
                            self.file_dialog = Some((kind, input_val));
                        }
                    }
                } else if !self.music.open_files(&[PathBuf::from(&target)]) {
                    self.player_error = None;
                    self.playback_started_at = chrono::Utc::now();
                    let network = valor_player::is_network_source(std::path::Path::new(&target));
                    let resume = if network {
                        self.resume_secs_for(std::path::Path::new(&target))
                    } else {
                        0.0
                    };
                    if network {
                        self.begin_opening(valor_player::clean_remote_media_title(
                            &valor_player::display_name_from_url(&target),
                        ));
                        self.maybe_resolve_remote_name(&target);
                    }
                    let _ = self.player.send(PlayerCommand::Open {
                        paths: self.expand_single(vec![PathBuf::from(target)]),
                        start_index: 0,
                        start_position_secs: resume,
                        origin: valor_player::OpenOrigin::default(),
                        server_started: false,
                    });
                }
            } else if !cancel && !modal.should_close() {
                self.file_dialog = Some((kind, input_val));
            }
        }
    }

    fn check_discord_presence(&mut self, ctx: &egui::Context) {
        let activity = if self.player.snapshot().read().state == PlaybackState::Playing {
            Some("Watching video")
        } else if self.music.playing() {
            Some("Listening to music")
        } else {
            None
        };
        self.presence.update(&mut self.state, ctx, activity, true);
    }

    fn apply_shell_action(&mut self,action:ShellAction,ctx:&egui::Context) {
        match action {
            ShellAction::ChangeTmdb(ref fp) | ShellAction::MapEpisode(ref fp) => {
                let map_only = matches!(action, ShellAction::MapEpisode(_));
                let fp = fp.clone();
                let catalog = &self.state.library_cache.active_items;
                let source_items: Vec<_> = if catalog.is_empty() {
                    self.items.clone()
                } else {
                    catalog.iter().cloned().collect()
                };
                if let Some(item) = self.items.iter().chain(source_items.iter()).find(|it| it.fingerprint == fp) {
                    let direct = valor_core::network_history::is_network(&fp) || self.state.network_tiles.contains_key(&fp);
                    let mut picker = TmdbPicker { query: item.title.clone(), files: vec![fp.clone()], ..Default::default() };
                    if let Some(card) = valor_ui::view_models::build_series_card_view_models(&source_items, &self.positions, &self.state.tmdb_overrides)
                        .into_iter().find(|c| c.episodes.iter().any(|ep| ep.fingerprint == fp)) {
                        picker.primary_fingerprint = Some(card.primary_fingerprint);
                        picker.series = Some(card.series_key);
                        picker.query = card.title;
                        if !direct && !map_only {
                            picker.files = card.episodes.into_iter().map(|ep| ep.fingerprint).collect();
                        }
                    }
                    picker.single_link = picker.files.len() == 1 && valor_core::network_history::is_network(&item.file_path);
                    if map_only && picker.single_link {
                        let id = picker.series_metadata(&self.state).next().map(|info| info.tmdb_id)
                            .or_else(|| self.state.media_telemetry.get(&fp).and_then(|m| m.tmdb_id));
                        if let Some(id) = id.filter(|&id| id > 0) {
                            let hit = TmdbHit { id, media_type: "tv".into(), title: picker.query.clone(),
                                year: self.state.tmdb_overrides.get(&fp).and_then(|o| o.year).map(|y| y.to_string()).unwrap_or_default(),
                                rating: self.state.media_telemetry.get(&fp).map_or(0., |m| m.vote_average), overview: String::new() };
                            picker.mapping = Some(picker.mapping_for(hit, &self.state, &self.tmdb_token, &ctx));
                        }
                    }
                    self.matcher = Some(picker);
                    ctx.request_repaint();
                }
            }
            ShellAction::CloseWindow => self.close_window(&ctx, false),
            ShellAction::CheckAllApiConnections => {
                if self.state.can_check_integration("discord") {
                    self.check_discord_presence(ctx);
                }
                for id in ["tmdb", "omdb", "theintrodb", "introdb", "opensubtitles", "trakt"] {
                    if self.state.can_check_integration(id) {
                        self.start_api_check(id.into(), &ctx);
                    }
                }
                ctx.request_repaint();
            }
            ShellAction::CheckApiConnection(service_id) if self.state.can_check_integration(&service_id) => {
                if service_id == "discord" {
                    self.check_discord_presence(ctx);
                } else {
                    self.start_api_check(service_id, &ctx);
                }
                ctx.request_repaint();
            }
            ShellAction::CheckApiConnection(_) => {}
            ShellAction::StartTraktDeviceAuth => {
                if let Some((user_code, device_code, verify_url)) = request_trakt_device_code() {
                    let _ = open_url_in_browser(&verify_url);
                    self.state.trakt_status_msg = Some(format!(
                        "Opened {verify_url}. Enter code {user_code}, then click Verify Activation."
                    ));
                    self.state.trakt_device_code = Some((user_code, device_code, verify_url));
                } else {
                    self.state.trakt_status_msg = Some("Failed to request Trakt device code from backend.".to_string());
                }
            }
            ShellAction::PollTraktDeviceToken => {
                if let Some((_, ref device_code, _)) = self.state.trakt_device_code.clone() {
                    match poll_trakt_device_token(device_code) {
                        Ok((access_token, refresh_token, username)) => {
                            self.reset_trakt_account();
                            self.state.settings.trakt_access_token = access_token.clone();
                            self.state.settings.trakt_refresh_token = refresh_token;
                            if !username.is_empty() {
                                self.state.settings.trakt_username = username.clone();
                            }
                            self.state.trakt_device_code = None;
                            self.state.notify("App connected", "Trakt.tv");
                            self.state.trakt_status_msg = Some("Connected to Trakt.tv!".to_string());
                            self.state.api_connection_status.insert(
                                "trakt".to_string(),
                                valor_ui::shell::ApiConnectionStatus::Active,
                            );
                            self.state.persist_settings();
                            // Pull the user's Trakt ratings in the background —
                            // they're the fallback when TMDB has no vote.
                            if self.state.settings.trakt_sync_ratings {
                                let tx = self.trakt_tx.clone();
                                std::thread::Builder::new()
                                    .name("valor-trakt-ratings".into())
                                    .spawn(move || {
                                        let ratings = fetch_trakt_ratings(&access_token, &username);
                                        if !ratings.is_empty() {
                                            let _ = tx.send(
                                                valor_ui::history::trakt::TraktSyncEvent::RatingsUpdated(ratings),
                                            );
                                        }
                                    })
                                    .ok();
                            }
                        }
                        Err(msg) => {
                            self.state.trakt_status_msg = Some(msg);
                        }
                    }
                }
            }
            ShellAction::DisconnectTrakt => self.disconnect_trakt(false),
            ShellAction::PlayMedia(path) => {
                if self.state.music_search.iter().any(|(_,p)| std::path::Path::new(p)==path) {
                    self.state.close_popup();
                    self.state.search_focused=false;
                    self.state.search_dropdown_dismissed=true;
                    if self.music.play_search(&path, &self.items, &self.state) {
                        return;
                    }
                }
                // The picker requests a checkpoint only when it actually opens.
                if self.maybe_open_source_picker(&path, 0., false) {
                    return;
                }
                let p_str = path.to_string_lossy().to_string();
                if p_str.starts_with("http://") || p_str.starts_with("https://") {
                    let matched = self
                        .state
                        .all_remote_items
                        .iter()
                        .find(|r| {
                            r.matches_stream(&p_str)
                        })
                        .cloned();
                    let title = matched.as_ref().map(|r| r.playback_title()).unwrap_or_default();
                    let resume_secs = self.resume_secs_for(&path);
                    self.begin_opening(if title.is_empty() { "Connecting to server…".to_string() } else { title });
                    self.open_remote_media(p_str, resume_secs, matched);
                } else {
                    self.start_playback(path);
                }
            }
            ShellAction::PlayFolder(mut paths) => {
                self.music.separate(&mut paths, false);
                if !paths.is_empty() {
                    self.open_explicit_queue(paths);
                }
            }
            ShellAction::EnqueueMedia(mut paths) => {
                self.music.separate(&mut paths,true);
                if !paths.is_empty() {
                    let snap = self.player.snapshot().read().clone();
                    if snap.state == PlaybackState::Idle {
                        self.open_explicit_queue(paths);
                    } else {
                        let _ = self.player.send(PlayerCommand::Enqueue {
                            token: snap.token,
                            paths,
                        });
                    }
                }
            }
            ShellAction::PlayMediaFromMiniBar {
                path,
                start_secs,
                audio_only,
            } => {
                if self.maybe_open_source_picker(&path, start_secs, audio_only) {
                    return;
                }
                if self.resume_archive(&path,start_secs){return;}
                if self.resume_torrent(&path,start_secs){return;}
                let p_str = path.to_string_lossy();
                if matches!(
                    valor_cast::classify_source(&p_str),
                    valor_cast::PlaySourceKind::Magnet | valor_cast::PlaySourceKind::TorrentFile
                ) {
                    // A raw magnet can describe an entire season. Only a file-specific
                    // route can identify which episode to resume.
                    self.open_torrent_source(&p_str);
                    return;
                }
                self.hero_preview.stop();
                self.hero_autoplay = Default::default();
                let start_secs = if self.is_local_clip(&path) {
                    0.0
                } else if start_secs > 0.0 {
                    start_secs
                } else {
                    self.resume_secs_for(&path)
                };
                self.player_ui.audio_only = audio_only;
                self.opening_media = None;
        self.pending_leave_confirm = None;
                self.playback_started_at = chrono::Utc::now();
                let _ = self.player.send(PlayerCommand::Open {
                    paths: if audio_only { vec![path] } else { self.expand_single(vec![path]) },
                    start_index: 0,
                    start_position_secs: start_secs.max(0.0),
                    origin: valor_player::OpenOrigin::default(),
                server_started: false,
                });
                if audio_only {
                    let token = self.player.snapshot().read().token.saturating_add(1);
                    let _ = self.player.send(PlayerCommand::SetAudioOnly {
                        token,
                        enabled: true,
                    });
                }
            }
            ShellAction::Permission(id) => self.permission_action(id,&ctx),
            ShellAction::Download(server,fp) => self.start_download(server,fp),
            ShellAction::AddFolderPicker => self.choose_folder(),
            ShellAction::AddDroppedFolders(paths) => {
                for path in paths { self.register_media_folder(path); }
            }
            ShellAction::ClearTorrentCache => {
                if let Err(err) = self.torrent.clear_cache() {
                    tracing::warn!("{err}");
                }
                self.torrent_ui.collection = None;
                self.torrent_ui.picker_open = false;
                self.state.torrent_cache_bytes = 0;
            }
            ShellAction::MountProfile(source) => self.mount_source(source, &ctx),
            ShellAction::LoadSkinPicker => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Valor Skin Bundle", &["json", "zip", "valorskin"])
                    .pick_file()
                {
                    match valor_ui::skin::ValorSkin::from_file(&path) {
                        Ok(skin) => {
                            self.state.skin_load_error = None;
                            self.state.settings.custom_skin_path = path.to_string_lossy().to_string();
                            self.state.settings.skin_id = format!("custom:{}", skin.id);
                            self.state.settings.accent_color.clear();
                            self.state.persist_settings();
                        }
                        Err(err) => {
                            self.state.skin_load_error = Some(err);
                        }
                    }
                }
            }
            ShellAction::ExportSkinPicker => {
                let default_name = format!(
                    "{}.valorskin",
                    self.state
                        .settings
                        .skin_id
                        .strip_prefix("custom:")
                        .unwrap_or(&self.state.settings.skin_id)
                );
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(&default_name)
                    .add_filter("Valor Skin Bundle", &["valorskin", "zip"])
                    .save_file()
                {
                    match valor_ui::skin_bundle::export_skin_bundle(
                        &self.state.settings.skin_id,
                        &self.state.settings.custom_skin_path,
                        &path,
                    ) {
                        Ok(()) => {
                            self.state.skin_load_error = None;
                            self.state.notify(
                                "Theme exported",
                                &path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string()),
                            );
                        }
                        Err(err) => {
                            tracing::error!(skin = %self.state.settings.skin_id, %err, "Skin export failed");
                            self.state.skin_load_error = Some(err);
                        }
                    }
                }
            }
            ShellAction::ResetSkin => {
                self.state.skin_load_error = None;
                self.state.settings.skin_id = "amber-dark".to_string();
                self.state.settings.accent_color.clear();
                self.state.settings.theme_background.clear();
                self.state.settings.custom_skin_path.clear();
                self.state.persist_settings();
            }
            ShellAction::ExcludeSubfolderInRoot(root) => {
                if self.folders.iter().any(|f| valor_core::path_utils::directory_in_root(&root, f)) {
                    self.state.exclude_modal_current = Some(root.clone());
                    self.state.exclude_modal_root = Some(root);
                } else {
                    self.state.status_toast = Some(("Parent folder unavailable".into(), std::time::Instant::now()));
                }
            }
            ShellAction::ImportFiles(paths, folder) => self.import_files(paths, folder),
            ShellAction::ClearHistory { reset_positions } => self.clear_history(reset_positions),
            ShellAction::OpenHistorySource(url) => {
                if !clipboard::browser_target(&url) || open_url_in_browser(&url).is_err() {
                    self.state.notify("Could not open link", "Check the source URL and your default browser.");
                }
            }
            ShellAction::DeleteHistorySession(id) => self.delete_session(id),
            ShellAction::UndoDeleteHistorySession(id) => self.undo_delete_session(id),
            ShellAction::SyncTraktHistory => {
                let token = self.state.settings.trakt_access_token.trim().to_string();
                let username = self.state.settings.trakt_username.trim().to_string();
                let tx = self.trakt_tx.clone();
                if token.is_empty() {
                    let _ = tx.send(valor_ui::history::trakt::TraktSyncEvent::MarkFailed {
                        fingerprint: String::new(),
                    });
                } else {
                    let _ = std::thread::Builder::new()
                        .name("valor-trakt-sync".into())
                        .spawn(move || {
                            match fetch_trakt_watched_keys_checked(&token, &username) {
                                Ok(keys) => {
                                    let _ = tx.send(valor_ui::history::trakt::TraktSyncEvent::WatchedCacheUpdated(keys));
                                }
                                Err(reason) => {
                                    tracing::warn!("Trakt watched history sync failed: {reason}");
                                    let _ = tx.send(valor_ui::history::trakt::TraktSyncEvent::MarkFailed {
                                        fingerprint: String::new(),
                                    });
                                }
                            }
                        });
                }
            }
            ShellAction::ExportHistory(kind) => {
                self.export_history_to_file(kind);
            }
            ShellAction::SaveBookmark(req) => {
                let bm = valor_core::models::Bookmark {
                    id: format!("bm-{}-{}", req.fingerprint, req.start_secs as i64),
                    fingerprint: req.fingerprint.clone(),
                    title: req.title.clone(),
                    start_secs: req.start_secs,
                    end_secs: None,
                    category: "History".to_string(),
                    created_at: chrono::Utc::now(),
                };
                let message = if self.db.save_bookmark(&bm).is_ok() {
                    self.state.history_ui.bookmarks.insert(req.fingerprint);
                    "Bookmark saved"
                } else {
                    self.state.history_ui.bookmarks.remove(&req.fingerprint);
                    "Could not save bookmark"
                };
                self.state.status_toast = Some((message.into(), std::time::Instant::now()));
            }
            ShellAction::DeleteBookmark(fp) => {
                let message = if self.db.delete_history_bookmarks(&fp).is_ok() {
                    self.state.history_ui.bookmarks.remove(&fp);
                    "Bookmark removed"
                } else {
                    self.state.history_ui.bookmarks.insert(fp);
                    "Could not remove bookmark"
                };
                self.state.status_toast = Some((message.into(), std::time::Instant::now()));
            }
            ShellAction::MarkMovieWatched { fingerprint, duration, watched } => {
                let duration = self.positions.get(&fingerprint)
                    .map_or(duration, |old| old.duration_secs.max(duration)).max(0.);
                let position = PlaybackPosition {
                    fingerprint: fingerprint.clone(),
                    position_secs: if watched { duration } else { 0. },
                    duration_secs: duration,
                    completed: watched,
                    updated_at: chrono::Utc::now(),
                };
                if self.db.save_playback_position(&position).is_ok() {
                    self.positions.insert(fingerprint, position);
                    self.state.bump_data_revision();
                } else {
                    self.state.notify("Could not update watch status", "Please try again.");
                }
            }
            ShellAction::MarkSeriesWatched { series_key, mark_watched } => {
                if let Some(series) = self.state.library_cache.series.iter().find(|s| s.series_key == series_key) {
                    let title = series.title.clone();
                    let now = chrono::Utc::now();
                    let updates: Vec<_> = series.episodes.iter().map(|ep| {
                        let duration = self.positions.get(&ep.fingerprint)
                            .map_or(ep.duration, |old| old.duration_secs.max(ep.duration)).max(0.);
                        PlaybackPosition {
                            fingerprint: ep.fingerprint.clone(),
                            position_secs: if mark_watched { duration } else { 0. },
                            duration_secs: duration, completed: mark_watched, updated_at: now,
                        }
                    }).collect();
                    if self.db.save_playback_positions(&updates).is_ok() {
                        for pos in updates { self.positions.insert(pos.fingerprint.clone(), pos); }
                        self.state.bump_data_revision();
                        self.state.notify(if mark_watched { "Marked watched" } else { "Marked unwatched" }, title);
                    } else {
                        self.state.notify("Could not update series", title);
                    }
                }
            }
            ShellAction::MarkTraktWatched(payload) => self.submit_trakt_watch(payload),
            ShellAction::SelectFolder(path) => self.state.selected_folder = Some(path),
            ShellAction::SaveLibraryFilter => {
                let saved = if self.state.saved_filter.as_ref() == Some(&self.state.filter_choice) {
                    None
                } else {
                    Some(self.state.filter_choice.clone())
                };
                let message = if serde_json::to_string(&saved).ok()
                    .is_some_and(|raw| self.db.set_kv("library-filter", &raw).is_ok()) {
                    self.state.saved_filter = saved;
                    if self.state.saved_filter.is_some() { "Default filters saved" } else { "Default filters removed" }
                } else { "Could not save filters" };
                self.state.status_toast = Some((message.into(), std::time::Instant::now()));
            }
            ShellAction::SelectNav(nav) => {
                if nav == NavItem::Music {
                    self.state.selected_series = None;
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("valor_this_pc_main_view"), false));
                }
                self.state.selected_nav = nav;
                self.state.selected_folder = None;
            }
            ShellAction::RemoveFolder(path) => {
                self.pending_remove = Some(path);
            }
            ShellAction::ExcludeSubfolder(path) => self.exclude_subfolder(path),
            ShellAction::IncludeSubfolder(path) => {
                if let Some(root) = self
                    .folders
                    .iter()
                    .filter(|root| path_is_within(&path, root))
                    .max_by_key(|root| root.components().count())
                {
                    if let Ok(Some(record)) = self.db.get_folder_by_path(root) {
                        match self.db.include_excluded_subfolder(&record.id, &path) {
                            Ok(()) => {
                                self.refresh_library_data();
                                self.refresh_exclusions();
                                self.start_scan(path);
                            }
                            Err(error) => tracing::error!("Could not include subfolder: {error}"),
                        }
                    }
                }
            }
            ShellAction::RenameFile(path) => self.file_op = Some(file_ops::Dialog::rename(path)),
            ShellAction::DeleteFile(path) => self.file_op = Some(file_ops::Dialog::Delete(vec![path])),
            ShellAction::MoveFile(path) => self.move_files(vec![path], None),
            ShellAction::MoveFiles(paths, folder) => self.move_files(paths, folder),
            ShellAction::DeleteFiles(paths) => self.file_op = Some(file_ops::Dialog::Delete(paths)),
            ShellAction::ScanFolder(path) => self.start_scan(path),
            ShellAction::ScanAllFolders => {
                for path in self.folders.clone() {
                    self.start_scan(path);
                }
            }
            ShellAction::ToggleSubfolders(path) => self.state.toggle_node_expansion(&path),
            ShellAction::Search(query) => self.state.search_query = query,
            ShellAction::MinimizeWindow => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true))
            }
            ShellAction::ToggleMaximizeWindow => {
                let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            ShellAction::RescanFolder(path) => self.start_scan(path),
            ShellAction::OpenFilePicker => self.open_single_file(),
            ShellAction::OpenMultipleFilesPicker => self.open_multiple_files(),
            ShellAction::OpenFolderPicker if self.state.settings.vlc_open.use_library => self.choose_folder(),
            ShellAction::OpenFolderPicker => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.begin_folder_open(dir, ctx.clone());
                }
            }
            ShellAction::OpenDiscDialog => {
                self.file_dialog = Some((FileDialogKind::Disc, self.state.settings.disc_dialog_path()));
            }
            ShellAction::OpenNetworkStreamDialog => {
                self.network.cancel_resume();
                self.stream_bar = Some(Default::default());
            }
            ShellAction::OpenCaptureDeviceDialog => {
                self.file_dialog = Some((FileDialogKind::CaptureDevice, String::from("desktop://")));
            }
            ShellAction::OpenLocationFromClipboard => self.open_from_clipboard(),
            ShellAction::SavePlaylistToFile => self.save_playlist_to_file(),
            ShellAction::ConvertSaveDialog => {
                self.file_dialog = Some((FileDialogKind::ConvertSave, String::new()));
            }
            ShellAction::StreamDialog => {
                self.file_dialog = Some((FileDialogKind::Stream, String::new()));
            }
            ShellAction::ToggleQuitAtEndOfPlaylist => {
                self.state.quit_at_end_of_playlist = !self.state.quit_at_end_of_playlist;
            }
            #[cfg(not(windows))]
            ShellAction::OpenWithApp(_) => {}
            #[cfg(windows)]
            ShellAction::OpenWithApp(path) => {
                std::thread::spawn(move || unsafe {
                    use std::os::windows::ffi::OsStrExt;
                    use windows::core::PCWSTR;
                    use windows::Win32::Foundation::HWND;
                    use windows::Win32::System::Com::{
                        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
                    };
                    use windows::Win32::UI::Shell::{
                        SHOpenWithDialog, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO,
                    };

                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let wide: Vec<u16> = path
                        .as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    let info = OPENASINFO {
                        pcszFile: PCWSTR(wide.as_ptr()),
                        pcszClass: PCWSTR::null(),
                        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
                    };
                    let _ = SHOpenWithDialog(HWND::default(), &info);
                    CoUninitialize();
                });
            }
            ShellAction::OpenWatchedFolder(path) => {
                #[cfg(target_os="macos")]
                let command = "/usr/bin/open";
                #[cfg(windows)]
                let command = "explorer.exe";
                #[cfg(not(any(windows,target_os="macos")))]
                let command = "xdg-open";
                if !path.is_dir() || std::process::Command::new(command).arg(path).spawn().is_err() {
                    self.state.notify("Folder unavailable", "Check the drive and system permissions.");
                }
            }
            ShellAction::OpenInExplorer(path) => {
                #[cfg(target_os = "macos")]
                {
                    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(&path).spawn();
                }
                #[cfg(not(any(windows, target_os = "macos")))]
                if let Some(parent) = path.parent() {
                    let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                }
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{}", path.to_string_lossy()))
                        .spawn();
                }
            }
            ShellAction::OpenAddToPlaylistModal(path) => {
                self.state.add_to_playlist_target = Some(path);
            }
            ShellAction::CreatePlaylist(name) => {
                let paths = self.state.add_to_playlist_target.clone().into_iter().collect();
                self.create_playlist(name, paths);
            }
            ShellAction::CreatePlaylistWithItems { name, item_paths } => {
                self.create_playlist(name, item_paths);
            }
            ShellAction::DeletePlaylist(id) => match self.db.delete_collection(&id) {
                Ok(()) => {
                    if self.state.selected_playlist_id.as_deref() == Some(id.as_str()) {
                        self.state.selected_playlist_id = None;
                    }
                    self.reload_playlists();
                }
                Err(error) => self.persistence_error("Could not delete playlist", error),
            },
            ShellAction::RenamePlaylist { playlist_id, name } => {
                if let Some(mut playlist) = self.playlist(&playlist_id) {
                    if !name.trim().is_empty() {
                        playlist.name = name.trim().to_owned();
                        self.save_playlist(&playlist);
                    }
                }
            }
            ShellAction::AddToPlaylist { playlist_id, item_path } => {
                if let Some(mut playlist) = self.playlist(&playlist_id) {
                    match self.playlist_item_id(&item_path) {
                        Ok(id) if !playlist.item_ids.contains(&id) => {
                            playlist.item_ids.push(id);
                            self.save_playlist(&playlist);
                        }
                        Ok(_) => {}
                        Err(error) => self.persistence_error("Could not add file to playlist", error),
                    }
                }
            }
            ShellAction::RemoveFromPlaylist { playlist_id, item_id } => {
                if let Some(mut playlist) = self.playlist(&playlist_id) {
                    playlist.item_ids.retain(|id| id != &item_id);
                    playlist.current_index = playlist.current_index.min(playlist.item_ids.len().saturating_sub(1));
                    self.save_playlist(&playlist);
                }
            }
            ShellAction::PlayPlaylist(playlist_id) => {
                if let Some(mut coll) = self.playlist(&playlist_id) {
                    let mut paths: Vec<PathBuf> = coll
                        .item_ids
                        .iter()
                        .filter_map(|key| {
                            self.items
                                .iter()
                                .find(|i| {
                                    i.id == *key
                                        || i.fingerprint == *key
                                        || i.file_path.eq_ignore_ascii_case(key)
                                })
                                .map(|i| PathBuf::from(&i.file_path))
                                .or_else(|| {
                                    // A later scan may have assigned a content fingerprint
                                    // and a new ID to a file first opened directly.
                                    if key.starts_with("item-") {
                                        let path = self.db.get_kv(&format!("playlist-path/{key}"))
                                            .map_err(|e| tracing::warn!(%e, "Could not resolve playlist path"))
                                            .ok()??;
                                        if valor_core::network_history::is_network(&path) {
                                            return Some(PathBuf::from(path));
                                        }
                                        return self.items.iter().find(|i| i.file_path == path)
                                            .map(|i| PathBuf::from(&i.file_path))
                                            .or_else(|| {
                                                let p = PathBuf::from(&path);
                                                p.is_file().then_some(p)
                                            });
                                    }
                                    if valor_core::network_history::is_network(key) {
                                        return Some(PathBuf::from(key));
                                    }
                                    let p = PathBuf::from(key);
                                    p.is_file().then_some(p)
                                })
                        })
                        .collect();
                    self.music.separate(&mut paths,false);
                    if !paths.is_empty() {
                        coll.last_played_at = Some(chrono::Utc::now());
                        self.save_playlist(&coll);
                        self.open_explicit_queue(paths);
                    }
                }
            }
            ShellAction::ConnectNewServer => {
                self.state.connect_result = None;
                let kind = self.state.server_form_kind.clone();
                let mut base_url = self.state.server_form_url.trim().trim_end_matches('/').to_string();
                if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
                    base_url = format!("http://{base_url}");
                }
                let name = if self.state.server_form_name.trim().is_empty() {
                    base_url.clone()
                } else {
                    self.state.server_form_name.trim().to_string()
                };
                let user = self.state.server_form_user.trim().to_string();
                let pass = self.state.server_form_pass.clone();
                let token = self.state.server_form_token.trim().to_string();
                self.state.server_status = Some(format!("Connecting to {base_url}..."));
                let tx = self.server_tx.clone();
                let existing = self.state.settings.media_servers.iter().find(|s|
                    s.kind == kind && (self.state.server_edit_id.as_ref() == Some(&s.id)
                        || (self.state.server_edit_id.is_none() && s.base_url.trim_end_matches('/') == base_url))
                ).cloned();
                self.state.server_form_pass.clear();
                self.state.server_form_token.clear();
                let id = format!(
                    "srv_{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0)
                );
                std::thread::spawn(move || {
                    let mut srv = valor_core::settings::MediaServerConfig {
                        id,
                        device_id: String::new(),
                        kind,
                        name,
                        base_url,
                        token,
                        user_id: String::new(),
                        username: user,
                        password: pass.clone(),
                        auto_sync: true,
                        last_seen_at: 0,
                    };
                    if let Some(previous) = existing {
                        srv.id = previous.id;
                        if previous.base_url.trim_end_matches('/') == srv.base_url {
                            srv.device_id = previous.device_id;
                        }
                        srv.auto_sync = previous.auto_sync;
                    }
                    let server_id = srv.id.clone();
                    let result = connect_and_browse_server(srv, &pass, false).map(Box::new);
                    let _ = tx.send(ServerWorkerMsg::Manual { server_id, connect: true, result });
                });
            }
            ShellAction::BrowseServer(srv_id) => {
                if let Some(srv) = self
                    .state
                    .settings
                    .media_servers
                    .iter()
                    .find(|s| s.id == srv_id)
                    .cloned()
                {
                    self.state.sync_results.insert(srv_id.clone(), None);
                    self.state.server_status = Some(format!("Loading {}...", srv.name));
                    let tx = self.server_tx.clone();
                    std::thread::spawn(move || {
                        let pass = srv.password.clone();
                        let server_id = srv.id.clone();
                        let result = connect_and_browse_server(srv, &pass, false).map(Box::new);
                        let _ = tx.send(ServerWorkerMsg::Manual { server_id, connect: false, result });
                    });
                }
            }
            ShellAction::SelectServerLibrary { server_id, lib_id } => {
                if let Some(srv) = self
                    .state
                    .settings
                    .media_servers
                    .iter()
                    .find(|s| s.id == server_id)
                    .cloned()
                {
                    self.state.server_status = Some("Loading library...".to_string());
                    let tx = self.server_tx.clone();
                    std::thread::spawn(move || {
                        match fetch_server_library_items(&srv, &lib_id) {
                            Ok(items) => {
                                let _ = tx.send(ServerWorkerMsg::LibraryItems {
                                    server_id,
                                    lib_id,
                                    items,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(ServerWorkerMsg::Error { server_id, error: e });
                            }
                        }
                    });
                }
            }
            ShellAction::DeleteServer(srv_id) => {
                self.state.sync_results.remove(&srv_id);
                self.state.set_server_connected(&srv_id, false);
                self.state.all_remote_items.retain(|r| r.server_id != srv_id);
                self.lan.cache(&self.state.all_remote_items);
                self.state
                    .settings
                    .media_servers
                    .retain(|s| s.id != srv_id);
                self.state.persist_settings();
                if self.state.active_server_id.as_deref() == Some(srv_id.as_str()) {
                    self.state.active_server_id = None;
                    self.state.server_libraries.clear();
                    self.state.server_items.clear();
                }
            }
            ShellAction::PlayServerStream { title, url } => {
                // Two steps, in order:
                // 1) File info first — find the cached remote item and
                //    log its nerdy details (TMDB, filename, codecs,
                //    series/episode) so the play is never blind.
                // 2) Stream second — resolve/open the URL (for Valor
                //    peers the server redirects /stream/… to the HLS
                //    master.m3u8 when transcoding is on).
                if let Some(it) = self.state.all_remote_items.iter().find(|r| {
                    r.stream_url == url
                        || (!title.is_empty() && r.title == title && r.stream_url.contains(&url))
                }).or_else(|| self.state.all_remote_items.iter().find(|r| r.stream_url == url)
                ).or_else(|| self.state.all_remote_items.iter().find(|r| !title.is_empty() && r.title == title)) {
                    tracing::info!(
                        "play-info fp={} title={:?} file={:?} folder={:?} tmdb={:?} kind={:?} \
                         series={:?} S{:?}E{:?} ep_title={:?} year={:?} dur={:.0}s size={} \
                         {}x{:?} {} / {} hdr={:?} bitrate={:?} container={:?} langs(a/s)={}/{}",
                        it.fingerprint, it.title, it.file_name, it.folder, it.tmdb_id,
                        it.media_kind.as_deref().unwrap_or(&it.kind),
                        it.series_name, it.season_number, it.episode_number, it.episode_title,
                        it.year, it.duration_secs, it.size_bytes,
                        it.width.unwrap_or(0), it.height, it.video_codec.as_deref().unwrap_or("?"),
                        it.audio_codec.as_deref().unwrap_or("?"), it.is_hdr, it.bitrate_kbps,
                        it.container, it.audio_languages.len(), it.subtitle_languages.len()
                    );
                    let _ = &it;
                }
                self.player_ui.audio_only = false;
                self.begin_opening(if title.is_empty() { "Connecting to server…".to_string() } else { title });
                self.playback_started_at = chrono::Utc::now();
                // Resume position from this client's saved progress for
                // the matched fingerprint (remote items key by fp).
                let matched_item = self
                    .state
                    .all_remote_items
                    .iter()
                    .find(|r| r.matches_stream(&url))
                    .cloned();
                let resume_secs = self.resume_secs_for(std::path::Path::new(&url));
                self.open_remote_media(url, resume_secs, matched_item);
            }
            ShellAction::QuitApplication => {
                self.request_quit(&ctx);
            }
            ShellAction::CastMedia(path) => {
                self.state.cast_target_path = Some(path);
                self.state.cast_target_start_secs = 0.0;
                self.state.cast_modal_open = true;
                if self.state.settings.discover_cast() { self.cast.rescan(); }
            }
            ShellAction::ShufflePlay(mut paths) => {
                self.music.separate(&mut paths,false);
                if !paths.is_empty() {
                    let _ = self.player.send(PlayerCommand::Open {
                        paths,
                        start_index: 0,
                        start_position_secs: 0.0,
                        origin: valor_player::OpenOrigin::default(),
                server_started: false,
                    });
                }
            }
            ShellAction::ToggleFavourite(key) => {
                if !self.state.favourites.remove(&key) {
                    self.state.favourites.insert(key);
                }
            }
            ShellAction::ToggleSeriesReminder(key) => {
                if !self.state.series_reminders.remove(&key) {
                    self.state.series_reminders.insert(key);
                }
            }
            ShellAction::RefreshSeriesTmdb(key) => {
                // Force one fresh fetch for the open series: drop the backoff
                // timestamp and pending flag so the scan below picks it up.
                self.state.tmdb_attempted_at.remove(&key);
                self.state.tmdb_pending.remove(&key);
                self.state.bump_data_revision();
            }
            ShellAction::CopyPlexToken(index, rule_id) => {
                let message = if let Some(token) = self.valor_share.plex_token(index, &rule_id) {
                    ctx.copy_text(token);
                    "Plex token copied. Keep it private. Valid for up to 7 days."
                } else {
                    "Start sharing and choose an active password rule."
                };
                self.state.status_toast = Some((message.into(), std::time::Instant::now()));
            }
            ShellAction::SaveValorShareSettings | ShellAction::SaveTranscodeSettings => {
                if !self.state.in_settings() {
                    self.state.persist_settings();
                }
                self.refresh_share_catalog();
            }
            ShellAction::SyncAllServers => {
                self.state.sync_batch = self.state.settings.media_servers.iter().map(|s|(s.id.clone(),None)).collect();
                if self.state.sync_batch.is_empty() {
                    self.state.network_syncing_all = false;
                    self.state.server_status = Some("No saved servers. Connect a server first.".into());
                }
                self.lan.force_all(&self.state.settings.media_servers);
                    }
            ShellAction::DiscoverValorPeers => self.scan_lan(&ctx, false),
            ShellAction::BrowseShareFolder => {
                if let Some(draft) = self.state.share_modal.as_mut() {
                    let mut picker = rfd::FileDialog::new().set_title("Choose a folder to share");
                    if !draft.target_path.is_empty() {
                        picker = picker.set_directory(&draft.target_path);
                    }
                    if let Some(folder) = picker.pick_folder() {
                        if let Some(path) = folder.to_str() {
                            draft.target_path = path.to_owned();
                            draft.choosing = false;
                            draft.error_msg = None;
                        } else {
                            draft.error_msg = Some("Choose a folder with a valid Unicode path.".into());
                        }
                    }
                    ctx.request_repaint();
                }
            }
            ShellAction::AddValorShareRule {
                scope_kind,
                target_path,
                label,
                access_mode,
                username,
                password,
                duration_mins,
                one_play_only,
            } => {
                if scope_kind == "folder" {
                    let path = PathBuf::from(&target_path);
                    if !path.is_dir() || self.db.is_path_excluded(&path).unwrap_or(true) {
                        self.state.status_toast = Some(("Folder unavailable or excluded. No rule created.".into(), std::time::Instant::now()));
                        return;
                    }
                    if !self.folders.iter().any(|root| path_is_within(&path, root)) {
                        if let Err(error) = self.db.add_shared_folder_tree(&path) {
                            self.state.status_toast = Some((format!("Could not add folder: {error}"), std::time::Instant::now()));
                            return;
                        }
                        self.folders.push(path.clone());
                        self.state.add_folder(path);
                    } else if !self.items.iter().any(|item| !item.is_missing &&
                        path_is_within(std::path::Path::new(&item.file_path), &path)) {
                        self.start_scan(path);
                    }
                }
                let now_unix = chrono::Utc::now().timestamp();
                let is_private = access_mode == "private";
                if is_private {
                    self.state.settings.valor_share.private_sharing = true;
                }
                let effective_access = if is_private {
                    "open".to_string()
                } else {
                    access_mode
                };
                let hashed_pw = if effective_access == "password" && !password.trim().is_empty() {
                    valor_core::settings::ValorShareRule::hash_password(&password)
                } else {
                    String::new()
                };
                let rule = valor_core::settings::ValorShareRule {
                    id: crate::valor_share::generate_random_hex(12),
                    scope_kind,
                    target_path,
                    label: if label.trim().is_empty() {
                        "Shared Media".to_string()
                    } else {
                        label
                    },
                    access_mode: effective_access,
                    username,
                    password: hashed_pw,
                    active_from_unix: None,
                    expires_at_unix: if duration_mins > 0 {
                        Some(now_unix + (duration_mins as i64) * 60)
                    } else {
                        None
                    },
                    one_play_only,
                    plays_completed: 0,
                    enabled: true,
                };
                self.state.settings.valor_share.rules.push(rule);
                self.state.settings.valor_share.enabled = true;
                self.state.persist_settings();
                self.state.data_revision = self.state.data_revision.wrapping_add(1);
                self.state.status_toast = Some(("Share rule created".to_string(), std::time::Instant::now()));
            }
            ShellAction::ToggleValorShareRule(rule_id) => {
                if let Some(rule) = self
                    .state
                    .settings
                    .valor_share
                    .rules
                    .iter_mut()
                    .find(|r| r.id == rule_id)
                {
                    rule.enabled = !rule.enabled;
                    let paused = !rule.enabled;
                    let now_unix = chrono::Utc::now().timestamp();
                    let any_active = self
                        .state
                        .settings
                        .valor_share
                        .rules
                        .iter()
                        .any(|r| r.is_active_at(now_unix));
                    if !any_active && self.state.active_sync_room.is_none() {
                        self.state.settings.valor_share.enabled = false;
                        self.valor_share.stop();
                    }
                    self.state.persist_settings();
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                    self.state.status_toast = Some((
                        if paused { "Share rule paused" } else { "Share rule resumed" }.to_string(),
                        std::time::Instant::now(),
                    ));
                }
            }
            ShellAction::DeleteValorShareRule(rule_id) => {
                let before = self.state.settings.valor_share.rules.len();
                self.state
                    .settings
                    .valor_share
                    .rules
                    .retain(|r| r.id != rule_id);
                if self.state.settings.valor_share.rules.len() != before {
                    let now_unix = chrono::Utc::now().timestamp();
                    let any_active = self
                        .state
                        .settings
                        .valor_share
                        .rules
                        .iter()
                        .any(|r| r.is_active_at(now_unix));
                    if !any_active && self.state.active_sync_room.is_none() {
                        self.state.settings.valor_share.enabled = false;
                        self.valor_share.stop();
                    }
                    self.state.persist_settings();
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                    self.state.status_toast = Some(("Share rule removed".to_string(), std::time::Instant::now()));
                }
            }
            ShellAction::QuickSharePath { scope_kind, target_path } => {
                self.state.open_share_modal(&scope_kind, &target_path);
            }
            ShellAction::CreateSyncPlayRoom => {
                if !self.state.settings.valor_share.enabled {
                    self.state.settings.valor_share.enabled = true;
                    self.state.persist_settings();
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                    self.refresh_share_catalog();
                    self.state.share_server_url = self.valor_share.listen_url.clone();
                    self.state.share_server_urls = filter_lan_only_urls(&self.valor_share.listen_urls);
                }
                let snap = self.player.snapshot().read().clone();
                let title = snap
                    .path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let stream_path = snap
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                let room_code = crate::valor_share::generate_random_hex(3).to_ascii_uppercase();
                let host_name = self.state.settings.valor_share.server_name.clone();
                let host_base_url = self
                    .state
                    .share_server_url
                    .clone()
                    .unwrap_or_else(|| format!("http://127.0.0.1:{}", self.state.settings.valor_share.port));
                let room = crate::valor_share::SyncPlayRoom {
                    room_code,
                    host_name: host_name.clone(),
                    title,
                    media_fp: self.player_ui.bookmark_fingerprint.clone().unwrap_or_default(),
                    stream_path,
                    position_secs: snap.position_secs.max(0.0),
                    is_playing: snap.state == PlaybackState::Playing,
                    updated_at_ms: chrono::Utc::now().timestamp_millis(),
                    participants: vec![host_name],
                };
                self.valor_share.upsert_sync_room(room.clone());
                self.state.network_sync_room_error = None;
                self.state.active_sync_room = Some(valor_ui::shell_state::SyncPlayRoomState {
                    host_base_url,
                    room_code: room.room_code,
                    title: room.title,
                    stream_url: room.stream_path,
                    is_host: true,
                    position_secs: room.position_secs,
                    is_playing: room.is_playing,
                    participants: room.participants,
                });
            }
            ShellAction::StartSyncPlay { title, media_fp, stream_path } => {
                if !self.state.settings.valor_share.enabled {
                    self.state.settings.valor_share.enabled = true;
                    self.state.persist_settings();
                    self.state.data_revision = self.state.data_revision.wrapping_add(1);
                    self.refresh_share_catalog();
                    self.state.share_server_url = self.valor_share.listen_url.clone();
                    self.state.share_server_urls = filter_lan_only_urls(&self.valor_share.listen_urls);
                }
                let room_code = crate::valor_share::generate_random_hex(3).to_ascii_uppercase();
                let host_name = self.state.settings.valor_share.server_name.clone();
                let host_base_url = self
                    .state
                    .share_server_url
                    .clone()
                    .unwrap_or_else(|| format!("http://127.0.0.1:{}", self.state.settings.valor_share.port));
                let room = crate::valor_share::SyncPlayRoom {
                    room_code,
                    host_name: host_name.clone(),
                    title,
                    media_fp,
                    stream_path,
                    position_secs: 0.0,
                    is_playing: false,
                    updated_at_ms: chrono::Utc::now().timestamp_millis(),
                    participants: vec![host_name],
                };
                self.valor_share.upsert_sync_room(room.clone());
                self.state.network_sync_room_error = None;
                self.state.active_sync_room = Some(valor_ui::shell_state::SyncPlayRoomState {
                    host_base_url,
                    room_code: room.room_code,
                    title: room.title,
                    stream_url: room.stream_path,
                    is_host: true,
                    position_secs: 0.0,
                    is_playing: false,
                    participants: room.participants,
                });
            }
            ShellAction::JoinSyncPlay { host_base_url, room_code } => {
                let peer_name = self.state.settings.valor_share.server_name.clone();
                let tx = self.sync_tx.clone();
                self.state.network_sync_room_error = None;
                std::thread::spawn(move || {
                    match crate::valor_share::sync_play_join(&host_base_url, &room_code, &peer_name) {
                        Ok(room) => {
                            let _ = tx.send(SyncWorkerMsg::Joined { host_base_url, room });
                        }
                        Err(err) => {
                            let _ = tx.send(SyncWorkerMsg::Error(err));
                        }
                    }
                });
            }
            ShellAction::InvitePeerToSyncPlay { peer_base_url } => {
                if let Some(ref room) = self.state.active_sync_room {
                    let invite = crate::valor_share::SyncPlayInviteDto {
                        from_name: self.state.settings.valor_share.server_name.clone(),
                        host_base_url: room.host_base_url.clone(),
                        room_code: room.room_code.clone(),
                        title: room.title.clone(),
                        stream_path: room.stream_url.clone(),
                        position_secs: room.position_secs,
                    };
                    let tx = self.sync_tx.clone();
                    std::thread::spawn(move || {
                        match crate::valor_share::sync_play_invite(&peer_base_url, &invite) {
                            Ok(()) => {
                                let _ = tx.send(SyncWorkerMsg::InviteSent("Sync Play invite sent".to_string()));
                            }
                            Err(err) => {
                                let _ = tx.send(SyncWorkerMsg::Error(err));
                            }
                        }
                    });
                }
            }
            ShellAction::AcceptSyncInvite => {
                if let Some(inv) = self.state.pending_sync_invite.take() {
                    let peer_name = self.state.settings.valor_share.server_name.clone();
                    let tx = self.sync_tx.clone();
                    std::thread::spawn(move || {
                        match crate::valor_share::sync_play_join(&inv.host_base_url, &inv.room_code, &peer_name) {
                            Ok(room) => {
                                let _ = tx.send(SyncWorkerMsg::Joined {
                                    host_base_url: inv.host_base_url,
                                    room,
                                });
                            }
                            Err(err) => {
                                let _ = tx.send(SyncWorkerMsg::Error(err));
                            }
                        }
                    });
                }
            }
            ShellAction::DeclineSyncInvite => {
                self.state.pending_sync_invite = None;
            }
            ShellAction::LeaveSyncPlay => {
                self.state.active_sync_room = None;
                self.state.network_sync_room_error = None;
            }
            ShellAction::OpenDefaultAppsSettings => {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("cmd")
                        .args(["/C", "start", "ms-settings:defaultapps"])
                        .spawn();
                }
            }
            _ => {}
        }
    }

    fn vlc_media_action(&mut self, action: ShellAction, snapshot: &valor_player::PlayerSnapshot, ctx: &egui::Context) {
        match action {
            ShellAction::OpenFilePicker => self.open_single_file(),
            ShellAction::OpenMultipleFilesPicker => self.open_multiple_files(),
            ShellAction::PlayMedia(path) => self.start_playback(path),
            ShellAction::OpenFolderPicker => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.begin_folder_open(dir, ctx.clone());
                }
            }
            ShellAction::OpenLocationFromClipboard => self.open_from_clipboard(),
            ShellAction::SavePlaylistToFile => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("Playlist.m3u8")
                    .save_file()
                {
                    let mut text = String::from("#EXTM3U\n");
                    for entry in &snapshot.queue {
                        text.push_str(&entry.path.to_string_lossy());
                        text.push('\n');
                    }
                    if let Err(e) = std::fs::write(path, text) {
                        self.player_ui.playback_notice = Some((
                            e.to_string(),
                            std::time::Instant::now() + std::time::Duration::from_secs(4),
                        ));
                    }
                }
            }
            ShellAction::ToggleQuitAtEndOfPlaylist => {
                self.state.quit_at_end_of_playlist = !self.state.quit_at_end_of_playlist
            }
            ShellAction::OpenDiscDialog => {
                self.file_dialog = Some((FileDialogKind::Disc, self.state.settings.disc_dialog_path()))
            }
            ShellAction::OpenCaptureDeviceDialog => {
                self.file_dialog = Some((FileDialogKind::CaptureDevice, String::new()))
            }
            ShellAction::ConvertSaveDialog => {
                self.file_dialog = Some((FileDialogKind::ConvertSave, String::new()))
            }
            ShellAction::StreamDialog => {
                self.file_dialog = Some((FileDialogKind::Stream, String::new()))
            }
            _ => {}
        }
    }

    fn render_in_app_mini_video(&mut self, ctx: &egui::Context, mini_t: f32, trim: f32, fill: f32) {
        let snapshot = self.player.snapshot().read().clone();
        if snapshot.state == PlaybackState::Idle {
            self.player_ui.mini_player = false;
            return;
        }
        let win = ctx.viewport_rect();
        use valor_ui::skins::vlc::{mini,tokens};
        let vlc = self.state.settings.skin_id.eq_ignore_ascii_case("vlc");
        let width_id = egui::Id::unique("valor_in_app_mini_video_width");
        let width_id = if vlc { width_id.with("vlc") } else { width_id };
        let min_w = 192.0_f32;
        let max_w = (win.width() - 32.0).clamp(min_w, 820.0);
        let mut w = ctx
            .data(|d| d.get_temp::<f32>(width_id))
            .unwrap_or(if vlc { 391.0 } else { 336.0 })
            .clamp(min_w, max_w);
        let pip = vlc && self.is_pip;
        let qid=if pip {egui::Id::unique("vlc_pip_queue")} else {egui::Id::unique("vlc_mini_queue_open")};
        let queue_open=vlc&&ctx.data(|d|d.get_temp::<bool>(qid)).unwrap_or(false);
        let mini_size=|w:f32|{
            if !vlc{return egui::vec2(w,w*9./16.);}
            let h=((w-16.)*9./16.).round()+128.;
            let room=(win.height()-h-32.).min(351.);
            egui::vec2(w,h+if queue_open&&room>=156.{room}else{0.})
        };
        let mut size=mini_size(w);
        if pip {
            let min_pip_h = if queue_open { 495. } else { 290. };
            size = egui::vec2(win.width().max(320.), win.height().max(min_pip_h));
            self.pip_position = ctx.input(|i| i.viewport().outer_rect.map(|r| r.min)).or(self.pip_position);
        }
        let offset_id = egui::Id::unique("valor_in_app_mini_video_offset");
        let mut offset = ctx
            .data(|d| d.get_temp::<egui::Vec2>(offset_id))
            .unwrap_or(egui::Vec2::ZERO);
        let default_pos = egui::pos2(
            (win.right() - size.x - 20.0).max(win.left() + 12.0),
            (win.bottom() - size.y - 20.0).max(win.top() + 12.0),
        );
        let pos = egui::pos2(
            (default_pos.x + offset.x).clamp(win.left() + 12.0, (win.right() - size.x - 12.0).max(win.left() + 12.0)),
            (default_pos.y + offset.y).clamp(win.top() + 12.0, (win.bottom() - size.y - 12.0).max(win.top() + 12.0)),
        );
        let mut expand = false;
        let mut close_player = false;
        let mut toggle_play = false;
        let mut next_item = false;
        let mut prev_item = false;
        let mut seek_to: Option<f64> = None;
        let mut jump_queue: Option<usize> = None;
        let mut resized = false;
        let is_playing = matches!(snapshot.state, PlaybackState::Playing);
        let title = self
            .player_ui
            .remote_title
            .clone()
            .or_else(|| snapshot.title.clone())
            .unwrap_or_else(|| "Now Playing".into());
        let cinema = self.state.settings.skin_id.eq_ignore_ascii_case("netflix");
        let bridge = self.player.render_bridge();
        let callback_error = std::sync::Arc::clone(&self.player_render_error);

        let moving = cinema && mini_t < 1.;
        let fit = if cinema {
            SurfaceFit::Cinema {
                trim: trim + (1. - trim) * mini_t,
                fill: fill * (1. - mini_t),
                video: (snapshot.video_width, snapshot.video_height),
                transition_source: moving.then_some(win.size()),
            }
        } else {
            SurfaceFit::Original
        };
        let area_id = egui::Id::unique("valor_in_app_mini_video");
        if moving {
            let target = egui::Rect::from_min_size(pos, size);
            let rect = egui::Rect::from_min_max(win.min.lerp(target.min, mini_t), win.max.lerp(target.max, mini_t));
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, area_id));
            painter.rect_filled(rect, 0., egui::Color32::BLACK);
            painter.add(video_surface(rect, callback_error, Some(snapshot.token), 0., fit, None,
                move |fbo, w, h, cached| bridge.render_frame(fbo, w, h, cached)));
            ctx.request_repaint();
            return;
        }

        egui::Area::new(area_id.with(pip))
            .fade_in(false)
            .default_size(size)
            .constrain(!pip)
            .order(egui::Order::Foreground)
            .fixed_pos(if pip {win.min} else {pos})
            .show(ctx, |ui| {
                let (rect, drag_resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                let hovered = ui.rect_contains_pointer(rect);

                // Top-left & bottom-right resize handles (drag to shrink or enlarge freely).
                if pip {
                    if drag_resp.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                } else {
                let tl_resize = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(18.0));
                let br_resize = egui::Rect::from_min_size(
                    egui::pos2(rect.max.x - 18.0, rect.max.y - 18.0),
                    egui::Vec2::splat(18.0),
                );
                let tl_resp = ui
                    .interact(tl_resize, ui.scope_id().with("mini_resize_tl"), egui::Sense::drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
                    .on_hover_text("Drag to resize");
                let br_resp = ui
                    .interact(br_resize, ui.scope_id().with("mini_resize_br"), egui::Sense::drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
                    .on_hover_text("Drag to resize");
                if tl_resp.dragged() {
                    let delta = tl_resp.drag_delta();
                    w = (w - delta.x).clamp(min_w, max_w);
                    size=mini_size(w);
                    ctx.data_mut(|d| d.insert_temp(width_id, w));
                    resized = true;
                } else if br_resp.dragged() {
                    let delta = br_resp.drag_delta();
                    w = (w + delta.x).clamp(min_w, max_w);
                    size=mini_size(w);
                    ctx.data_mut(|d| d.insert_temp(width_id, w));
                    resized = true;
                } else if hovered {
                    // Subtle Cmd/Ctrl + scroll or pinch to resize too.
                    let scroll = ctx.input(|i| {
                        if i.modifiers.command || i.modifiers.ctrl {
                            i.smooth_scroll_delta.y
                        } else {
                            0.0
                        }
                    });
                    if scroll.abs() > 0.1 {
                        w = (w + scroll * 1.6).clamp(min_w, max_w);
                        ctx.data_mut(|d| d.insert_temp(width_id, w));
                        resized = true;
                    }
                }

                if drag_resp.dragged() && !resized {
                    offset += drag_resp.drag_delta();
                    ctx.data_mut(|d| d.insert_temp(offset_id, offset));
                }

                // The first Area layout hides its widgets. Keep the movie visible on that pass.
                }
                let p = if ui.is_sizing_pass() {
                    ctx.layer_painter(ui.layer_id())
                } else {
                    ui.painter().clone()
                };
                let card=rect;
                let palette=vlc.then(||tokens::VlcPalette::resolve(ctx,&self.state.settings.vlc_appearance,self.state.settings.vlc_player_accent.map(|[r,g,b]|egui::Color32::from_rgb(r,g,b)).unwrap_or(tokens::raw::DARK_ACCENT_MAIN)));
                let rect=if let Some(pal)=&palette{p.rect_filled(card,14,pal.tokens.bg_a3);mini::video(card)}else{card};
                let rad = if vlc{egui::CornerRadius::same(6)}else if cinema { egui::CornerRadius::ZERO } else { egui::CornerRadius::same(12) };
                p.rect_filled(rect.translate(egui::vec2(0.0, 6.0)), rad, egui::Color32::from_black_alpha(120));
                p.rect_filled(rect, rad, egui::Color32::BLACK);
                let video_shape = video_surface(
                    if cinema { rect } else { rect.shrink(1.0) },
                    callback_error,
                    Some(snapshot.token),
                    if vlc{6.}else if cinema { 0. } else { 11. },
                    fit, None,
                    move |fbo, vw, vh, cached| bridge.render_frame(fbo, vw, vh, cached),
                );
                p.add(video_shape);

                if cinema {
                    let actions = valor_ui::skins::cinema::mini::controls(
                        ui, rect, &title, is_playing, snapshot.position_secs, snapshot.duration_secs,
                        hovered || resized || drag_resp.dragged(),
                    );
                    toggle_play = actions.toggle;
                    close_player = actions.close;
                    expand = actions.expand || (drag_resp.clicked() && !close_player && !toggle_play && !resized);
                    return;
                }

                if let Some(pal)=palette{
                    let a=mini::controls(ui,card,&pal.tokens,&snapshot,&title,is_playing,ui.rect_contains_pointer(rect));
                    toggle_play=a.toggle;next_item=a.next;prev_item=a.prev;seek_to=a.seek;jump_queue=a.jump;close_player=a.close;
                    expand=a.open||(!pip&&drag_resp.clicked()&&ui.rect_contains_pointer(rect)&&!resized);
                    if a.lists {
                        let next_open = !queue_open;
                        ctx.data_mut(|d| d.insert_temp(qid, next_open));
                        if pip {
                            let cur_w = win.width().max(320.);
                            let video_h = ((cur_w - 16.) * 9. / 16.).round() + 128.;
                            let q_h = ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("vlc_pip_queue_h"))).unwrap_or(351.).max(156.);
                            if !next_open {
                                let saved = (win.height() - video_h).max(156.);
                                ctx.data_mut(|d| d.insert_temp(egui::Id::unique("vlc_pip_queue_h"), saved));
                            }
                            let target_h = if next_open { video_h + q_h } else { video_h };
                            let min_h = if next_open { video_h + 156. } else { 290. };
                            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(320., min_h)));
                            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(cur_w, target_h)));
                        }
                    }
                    let token=snapshot.token;
                    if let Some((from,to))=a.reorder {
                        if let Err(error)=self.player.send(PlayerCommand::MoveQueueItem{token,from,to}) {
                            tracing::warn!(token,from,to,%error,"queue reorder failed");
                        }
                    }
                    if a.clear{let _=self.player.send(PlayerCommand::ClearQueue{token});}
                    if let Some(opt) = a.add_option {
                        match opt {
                            mini::AddOption::File => {
                                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                    let _ = self.player.send(PlayerCommand::Enqueue { token, paths });
                                }
                            }
                            mini::AddOption::Library => {
                                self.state.selected_nav = NavItem::Library;
                                self.state.selected_folder = None;
                                self.state.leave_settings();
                                if pip {
                                    self.exit_pip(ctx);
                                }
                                ctx.request_repaint();
                            }
                            mini::AddOption::Remote => {
                                self.state.leave_settings();
                                if pip {
                                    self.exit_pip(ctx);
                                }
                                self.player_ui.mini_player = false;
                                self.file_dialog = Some((FileDialogKind::EnqueueStream, String::new()));
                                ctx.request_repaint();
                            }
                            mini::AddOption::SavePlaylist => {
                                let paths: Vec<String> = snapshot
                                    .queue
                                    .iter()
                                    .map(|e| e.path.display().to_string())
                                    .collect();
                                if !paths.is_empty() {
                                    self.create_playlist(
                                        format!("Queue ({})", paths.len()),
                                        paths,
                                    );
                                    self.player_ui.vlc_library.revision = None;
                                }
                            }
                        }
                    }
                    if a.sort{
                        let mut order:Vec<_>=(0..snapshot.queue.len()).collect();
                        let mut sorted=order.clone();
                        sorted.sort_by_cached_key(|&i|snapshot.queue[i].title.to_lowercase());
                        for (to,id) in sorted.into_iter().enumerate(){
                            if let Some(from)=order.iter().position(|&x|x==id).filter(|&x|x!=to){
                                order.remove(from);order.insert(to,id);
                                let _=self.player.send(PlayerCommand::MoveQueueItem{token,from,to});
                            }
                        }
                    }
                } else {
                // Vector icons painted over a separate foreground painter so they are
                // always crisp and legible over the OpenGL video surface on every OS.
                let fg = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("valor_in_app_mini_video_fg"),
                ));

                if hovered || resized {
                    fg.text(
                        egui::pos2(rect.left() + 20.0, rect.top() + 20.0),
                        egui::Align2::LEFT_CENTER,
                        valor_ui::ui_helpers::truncate_text_exact(
                            &fg,
                            &title,
                            egui::FontId::proportional(12.5),
                            (size.x - 108.0).max(40.0),
                        ),
                        egui::FontId::proportional(12.5),
                        egui::Color32::WHITE,
                    );

                    // Subtle diagonal resize grip in bottom-right corner.
                    let grip_stroke = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(165));
                    for off in [5.0_f32, 9.5_f32] {
                        fg.line_segment(
                            [
                                egui::pos2(rect.right() - off - 4.0, rect.bottom() - 4.0),
                                egui::pos2(rect.right() - 4.0, rect.bottom() - off - 4.0),
                            ],
                            grip_stroke,
                        );
                    }
                }

                // Crisp vector corner controls (never depend on missing Unicode glyphs).
                let circle_btn = |ui: &mut egui::Ui, id_s: &str, r: egui::Rect, tip: &str, draw: &dyn Fn(&egui::Painter, egui::Pos2)| -> bool {
                    let resp = ui
                        .interact(r, ui.scope_id().with(id_s), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(tip);
                    fg.circle_filled(
                        r.center(),
                        13.0,
                        egui::Color32::from_rgba_unmultiplied(28, 28, 32, if resp.hovered() { 235 } else { 195 }),
                    );
                    fg.circle_stroke(
                        r.center(),
                        13.0,
                        egui::Stroke::new(0.9, egui::Color32::from_white_alpha(if resp.hovered() { 110 } else { 48 })),
                    );
                    draw(&fg, r.center());
                    resp.clicked()
                };
                if hovered || resized {
                    let close_r = egui::Rect::from_center_size(
                        egui::pos2(rect.right() - 20.0, rect.top() + 20.0),
                        egui::Vec2::splat(26.0),
                    );
                    let exp_r = egui::Rect::from_center_size(
                        egui::pos2(rect.right() - 52.0, rect.top() + 20.0),
                        egui::Vec2::splat(26.0),
                    );
                    let play_r = egui::Rect::from_center_size(
                        egui::pos2(rect.left() + 22.0, rect.bottom() - 22.0),
                        egui::Vec2::splat(28.0),
                    );
                    let s_white = egui::Stroke::new(1.7, egui::Color32::WHITE);
                    if circle_btn(ui, "mini_close", close_r, "Close player", &|fp, c| {
                        fp.line_segment([c + egui::vec2(-4.2, -4.2), c + egui::vec2(4.2, 4.2)], s_white);
                        fp.line_segment([c + egui::vec2(-4.2, 4.2), c + egui::vec2(4.2, -4.2)], s_white);
                    }) {
                        close_player = true;
                    }
                    if circle_btn(ui, "mini_expand", exp_r, "Return to full player", &|fp, c| {
                        fp.line_segment([c + egui::vec2(-4.2, 4.2), c + egui::vec2(4.2, -4.2)], s_white);
                        fp.line_segment([c + egui::vec2(-4.2, 4.2), c + egui::vec2(-4.2, 0.4)], s_white);
                        fp.line_segment([c + egui::vec2(-4.2, 4.2), c + egui::vec2(-0.4, 4.2)], s_white);
                        fp.line_segment([c + egui::vec2(4.2, -4.2), c + egui::vec2(4.2, -0.4)], s_white);
                        fp.line_segment([c + egui::vec2(4.2, -4.2), c + egui::vec2(0.4, -4.2)], s_white);
                    }) {
                        expand = true;
                    }
                    if circle_btn(
                        ui,
                        "mini_play_pause",
                        play_r,
                        if is_playing { "Pause" } else { "Play" },
                        &|fp, c| {
                            if is_playing {
                                fp.rect_filled(
                                    egui::Rect::from_center_size(c + egui::vec2(-3.0, 0.0), egui::vec2(3.0, 10.0)),
                                    1.0,
                                    egui::Color32::WHITE,
                                );
                                fp.rect_filled(
                                    egui::Rect::from_center_size(c + egui::vec2(3.0, 0.0), egui::vec2(3.0, 10.0)),
                                    1.0,
                                    egui::Color32::WHITE,
                                );
                            } else {
                                fp.add(egui::Shape::convex_polygon(
                                    vec![
                                        c + egui::vec2(-3.2, -5.2),
                                        c + egui::vec2(-3.2, 5.2),
                                        c + egui::vec2(5.2, 0.0),
                                    ],
                                    egui::Color32::WHITE,
                                    egui::Stroke::NONE,
                                ));
                            }
                        },
                    ) {
                        toggle_play = true;
                    }
                }

                // Thin red progress bar along bottom edge
                if snapshot.duration_secs > 0.0 {
                    let frac = (snapshot.position_secs / snapshot.duration_secs).clamp(0.0, 1.0) as f32;
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 2.0, rect.bottom() - 4.0),
                        egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0),
                    );
                    fg.rect_filled(bar, 2.0, egui::Color32::from_white_alpha(45));
                    let fill = egui::Rect::from_min_max(
                        bar.min,
                        egui::pos2(bar.left() + bar.width() * frac, bar.max.y),
                    );
                    fg.rect_filled(fill, 2.0, egui::Color32::from_rgb(229, 9, 20));
                }

                fg.rect_stroke(
                    rect,
                    rad,
                    egui::Stroke::new(1.0, egui::Color32::from_white_alpha(if hovered || resized { 95 } else { 42 })),
                    egui::StrokeKind::Inside,
                );

                if drag_resp.clicked() && !expand && !close_player && !toggle_play && !resized {
                    expand = true;
                }
                }
                if close_player {
                    // handled below
                }
                let _ = (next_item, prev_item, seek_to, jump_queue);
            });

        if pip && (close_player || expand) {
            if close_player && snapshot.state != PlaybackState::Finished {
                if let Err(error)=self.player.send(PlayerCommand::Pause{token:snapshot.token}) {
                    tracing::warn!(token=snapshot.token,%error,"PiP pause failed");
                }
            }
            self.exit_pip(ctx);
            ctx.request_repaint();
        } else if close_player {
            self.player_ui.mini_player = false;
            self.leave_video(ctx, &snapshot);
        } else if expand {
            self.player_ui.mini_player = false;
            self.state.leave_settings();
            ctx.request_repaint();
        } else if toggle_play && snapshot.state == PlaybackState::Finished {
            if let Err(error)=self.player.send(PlayerCommand::JumpToQueue{token:snapshot.token,index:snapshot.queue_index}) {
                tracing::warn!(token=snapshot.token,%error,"replay failed");
            }
        } else if toggle_play {
            let _ = self.player.send(PlayerCommand::Toggle { token: snapshot.token });
        } else if next_item {
            let _ = self.player.send(PlayerCommand::Next { token: snapshot.token });
        } else if prev_item {
            let _ = self.player.send(PlayerCommand::Prev { token: snapshot.token });
        } else if let Some(pos_s) = seek_to {
            let _ = self.player.send(PlayerCommand::Seek { token: snapshot.token, seconds: pos_s, exact: true });
        } else if let Some(idx) = jump_queue {
            let _ = self.player.send(PlayerCommand::JumpToQueue { token: snapshot.token, index: idx });
        }

        if matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Loading | PlaybackState::Buffering) {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

fn uuid_like_id(seed: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in seed.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("item-{hash:016x}")
}

fn load_env_key(keys: &[&str]) -> String {
    for &key in keys {
        if let Ok(v) = std::env::var(key) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    let env_files = [
        ".env",
        ".env.local",
        ".env.valor-stack",
        "../valor-embed/.env",
        "../valor-embed/.env.local",
        "../valor-embed/.env.valor-stack",
    ];
    let mut candidates: Vec<PathBuf> = env_files.iter().map(PathBuf::from).collect();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.extend([".env.local", ".env"].map(|file| dir.join(file)));
            if let Some(project) = dir.ancestors().skip(1).take(3).find(|p| p.join("crates/valor-app/Cargo.toml").is_file()) {
                candidates.extend([".env.local", ".env"].map(|file| project.join(file)));
            }
        }
    }
    for file in candidates {
        if let Ok(env_text) = std::fs::read_to_string(file) {
            for line in env_text.lines() {
                let trimmed = line.trim();
                for &key in keys {
                    if let Some(rest) = trimmed.strip_prefix(&format!("{key}=")) {
                        let val = rest.trim().trim_matches('"').trim_matches('\'').to_string();
                        if !val.is_empty() {
                            return val;
                        }
                    }
                }
            }
        }
    }
    String::new()
}

fn load_tmdb_token(settings_key: &str) -> String {
    if !settings_key.trim().is_empty() {
        let key = settings_key.trim();
        return key.strip_prefix("Bearer ").or_else(|| key.strip_prefix("bearer "))
            .unwrap_or(key).trim().to_string();
    }
    load_env_key(&["TMDB_READ_ACCESS_TOKEN", "TMDB_BEARER_TOKEN", "TMDB_API_KEY", "VITE_TMDB_BEARER_TOKEN", "VITE_TMDB_API_KEY"])
}

fn silent_curl() -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("curl");
        cmd.creation_flags(0x08000000);
        cmd
    }
    #[cfg(not(windows))]
    std::process::Command::new("curl")
}

/// Result of a curl GET: distinguishes "service rejected the key"
/// (HTTP 4xx with a parseable error body) from "couldn't reach it"
/// (process failure / timeout), so the Integrations checker can show
/// red for a bad key and amber for a network problem.
enum CurlJson {
    Ok(serde_json::Value),
    HttpError(serde_json::Value),
    Unreachable,
}

fn curl_get_json(args: &[&str], url: &str) -> CurlJson {
    let mut cmd = silent_curl();
    cmd.args(args).arg(url);
    match cmd.output() {
        Ok(out) if out.status.success() => match serde_json::from_slice(&out.stdout) {
            Ok(v) => CurlJson::Ok(v),
            Err(_) => CurlJson::Unreachable,
        },
        Ok(out) => match serde_json::from_slice::<serde_json::Value>(&out.stdout) {
            Ok(v) => CurlJson::HttpError(v),
            Err(_) => CurlJson::Unreachable,
        },
        Err(_) => CurlJson::Unreachable,
    }
}

thread_local! { static FRESH_TMDB: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

fn tmdb_get_json(token: &str, url: &str) -> Option<serde_json::Value> {
    let cache_file = valor_ui::media_pages::cached_thumbnail_dir().map(|dir| {
        let hash = ring::digest::digest(&ring::digest::SHA256, url.as_bytes());
        dir.join("tmdb").join(format!("{}.json", hex::encode(hash)))
    });
    let cached = cache_file.as_ref().and_then(|p| {
        let age = p.metadata().ok()?.modified().ok()?.elapsed().ok()?;
        let json = serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).ok()?).ok()?;
        Some((age, json))
    });
    if let Some((age, ref json)) = cached {
        if !FRESH_TMDB.get() && age < std::time::Duration::from_secs(7 * 86400)
            && !json["results"].as_array().is_some_and(Vec::is_empty) {
            return Some(json.clone());
        }
    }
    if token.trim().is_empty() {
        // Fallback to web folder backend TMDB proxy if running
        if let Some(endpoint) = url.strip_prefix("https://api.themoviedb.org/3") {
            let proxy_url = format!(
                "https://player.streamiteasy.xyz/api/tmdb-proxy?endpoint={}",
                url_encode_query(endpoint)
            );
            return http_get_json(&proxy_url, "");
        }
        return None;
    }
    let final_url = if !token.contains('.') {
        let sep = if url.contains('?') { '&' } else { '?' };
        format!("{url}{sep}api_key={token}")
    } else {
        url.to_string()
    };
    let mut args: Vec<&str> = vec!["-sS", "--retry", "2", "--retry-all-errors", "--retry-delay", "1", "--connect-timeout", "6", "--max-time", "15", "-H", "Accept: application/json"];
    let auth;
    if token.contains('.') {
        auth = format!("Authorization: Bearer {token}");
        args.push("-H");
        args.push(&auth);
    }
    match curl_get_json(&args, &final_url) {
        CurlJson::Ok(v) if v.get("success").and_then(|s| s.as_bool()) != Some(false) => {
            if let Some(path) = cache_file {
                if let Some(dir) = path.parent() {
                    let cache = || -> std::io::Result<()> {
                        std::fs::create_dir_all(dir)?;
                        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
                        serde_json::to_writer(&mut tmp, &v)?;
                        tmp.persist(&path)?;
                        Ok(())
                    };
                    if let Err(error) = cache() {
                        tracing::warn!(%error, "Could not cache title metadata");
                    }
                }
            }
            Some(v)
        }
        result => {
            let endpoint = url.split('?').next().unwrap_or("").trim_start_matches("https://api.themoviedb.org/3");
            let reason = match result {
                CurlJson::Ok(v) | CurlJson::HttpError(v) => format!("TMDB status {}",v["status_code"]),
                CurlJson::Unreachable => "network error, timeout or invalid response".into(),
            };
            tracing::warn!("TMDB {endpoint}: {reason}");
            cached.map(|(_,json)|json)
        }
    }
}

/// Tiny GET that discards the body (used to warm a server HLS session
/// for next-episode preload). 3s cap; errors are fine (best effort).
fn http_get_head(url: &str) -> Option<()> {
    use std::io::{Read as _, Write as _};
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let (host_port, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let addr: std::net::SocketAddr = host_port.parse().ok()?;
    let mut stream = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)).ok()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let _ = stream.set_nodelay(true);
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\nRange: bytes=0-262143\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    // Discard headers + up to 256 KiB of body (bounded, best-effort):
    // warms DNS/TCP + server first-bytes so mpv's open is instant.
    let mut buf = [0u8; 8192];
    let mut discarded = 0usize;
    let mut header_done = false;
    loop {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if !header_done {
                    if let Some(pos) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
                        header_done = true;
                        discarded += n - (pos + 4);
                    }
                } else {
                    discarded += n;
                }
                if discarded >= 256 * 1024 {
                    break;
                }
            }
        }
    }
    Some(())
}

fn http_get_json(url: &str, bearer: &str) -> Option<serde_json::Value> {
    let mut args: Vec<&str> = vec!["-sS", "--max-time", "5", "-H", "Accept: application/json"];
    let auth;
    if !bearer.trim().is_empty() {
        auth = format!("Authorization: Bearer {}", bearer.trim());
        args.push("-H");
        args.push(&auth);
    }
    match curl_get_json(&args, url) {
        CurlJson::Ok(v) => Some(v),
        _ => None,
    }
}

fn http_post_json(url: &str, body: &serde_json::Value) {
    let payload = match serde_json::to_string(body) {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut cmd = silent_curl();
    let _ = cmd
        .args([
            "-sS",
            "--max-time",
            "5",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "-d",
            &payload,
            url,
        ])
        .output();
}

fn url_encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() * 2);
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Pick the best TMDB search hit for `title`: exact canonical-name match
/// first, popularity as the tie-breaker, first result as the fallback.
/// The raw first result is often the wrong show ("The Office" US vs UK,
/// "Dark" vs "Dark Matter", remakes), which mismatched posters/episodes.
fn best_tmdb_search_hit<'a>(
    results: &'a [serde_json::Value],
    title: &str,
) -> Option<&'a serde_json::Value> {
    let want = valor_ui::shell_state::ShellState::tmdb_cache_key(title);
    results
        .iter()
        .max_by(|a, b| {
            let score = |r: &serde_json::Value| {
                let name = r.get("name").or_else(|| r.get("title")).and_then(|v| v.as_str()).unwrap_or("");
                let exact = !want.is_empty()
                    && valor_ui::shell_state::ShellState::tmdb_cache_key(name) == want;
                let pop = r.get("popularity").and_then(|v| v.as_f64()).unwrap_or(0.0);
                (exact as u8, pop)
            };
            let (ea, pa) = score(a);
            let (eb, pb) = score(b);
            ea.cmp(&eb).then(pa.total_cmp(&pb))
        })
        .or_else(|| results.first())
}

fn search_tmdb_id(token: &str, kind: &str, title: &str, year: Option<u32>) -> Option<u64> {
    let cleaned = valor_ui::shell_state::ShellState::tmdb_cache_key(title);
    let mut queries = vec![(title, year)];
    if year.is_some() { queries.push((title, None)); }
    if cleaned != title && !cleaned.is_empty() { queries.push((&cleaned, None)); }
    for (query, year) in queries {
        let mut url = format!("https://api.themoviedb.org/3/search/{kind}?query={}", url_encode_query(query));
        if let Some(year) = year { url.push_str(&format!("&primary_release_year={year}")); }
        let Some(search) = tmdb_get_json(token, &url) else { continue };
        let Some(results) = search["results"].as_array() else { continue };
        if let Some(hit) = best_tmdb_search_hit(results, query) {
            return hit["id"].as_u64();
        }
    }
    None
}

fn fetch_tmdb_series_info(
    token: &str,
    title: &str,
    known: Option<u64>,
    lookup: impl FnOnce() -> Option<u64>,
    local_seasons: &[u32],
    get: impl Fn(&str, &str) -> Option<serde_json::Value>,
    publish: impl Fn(&valor_ui::shell_state::TmdbSeriesInfo),
) -> Option<valor_ui::shell_state::TmdbSeriesInfo> {
    let details = |id| get(token, &format!("https://api.themoviedb.org/3/tv/{id}?append_to_response=credits,release_dates,content_ratings"));
    let detail_json = known.and_then(details).or_else(|| lookup().and_then(details))?;
    let tmdb_id = detail_json["id"].as_u64()?;
    let mut info = valor_ui::shell_state::TmdbSeriesInfo {
        tmdb_id,
        name: detail_json
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(title)
            .to_string(),
        media_type: "tv".to_string(),
        release_year: detail_json
            .get("first_air_date")
            .and_then(|v| v.as_str())
            .and_then(|d| d.get(..4))
            .unwrap_or_default()
            .to_string(),
        vote_average: detail_json
            .get("vote_average")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32,
        overview: detail_json
            .get("overview")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        genres: detail_json
            .get("genres")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(String::from))
                    .take(4)
                    .collect()
            })
            .unwrap_or_default(),
        total_seasons: detail_json
            .get("number_of_seasons")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        total_episodes: detail_json
            .get("number_of_episodes")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        ..Default::default()
    };

    parse_tmdb_details(&mut info, &detail_json, "tv");
    info.season_episode_counts.extend(episode_mapping::season_counts(&detail_json));

    publish(&info);
    load_tmdb_art(&mut info, &detail_json, "tv");
    publish(&info);
    let mut seasons_to_fetch = local_seasons.to_vec();
    seasons_to_fetch.sort_unstable();
    seasons_to_fetch.dedup();
    let mut extras: Vec<_> = info.season_episode_counts.keys().copied()
        .filter(|s| *s > 0 && !seasons_to_fetch.contains(s)).collect();
    extras.sort_unstable();
    seasons_to_fetch.extend(extras.into_iter().take(12usize.saturating_sub(seasons_to_fetch.len())));

    for (index, s_num) in seasons_to_fetch.into_iter().enumerate() {
        if index == 1 { publish(&info); }
        let season_url = format!("https://api.themoviedb.org/3/tv/{tmdb_id}/season/{s_num}");
        if let Some(s_json) = get(token, &season_url) {
            if let Some(eps) = s_json.get("episodes").and_then(|v| v.as_array()) {
                for ep in eps {
                    for name in ep["crew"].as_array().into_iter().flatten()
                        .filter(|person| person["job"] == "Director")
                        .filter_map(|person| person["name"].as_str()) {
                        if !info.directors.iter().any(|existing| existing == name) {
                            info.directors.push(name.to_owned());
                        }
                    }
                    if let (Some(ep_num), Some(ep_name)) = (
                        ep.get("episode_number").and_then(|v| v.as_u64()),
                        ep.get("name").and_then(|v| v.as_str()),
                    ) {
                        info.episode_titles
                            .insert((s_num, ep_num as u32), ep_name.to_string());
                    }
                    // Episode descriptions come from `episode_details.overview`;
                    // this was never populated, so every panel showed no text.
                    if let Some(ep_num) = ep.get("episode_number").and_then(|v| v.as_u64()) {
                        let detail = valor_ui::shell_state::TmdbEpisodeDetail {
                            still_path: ep["still_path"].as_str().map(str::to_owned),
                            title: ep
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            air_date: ep
                                .get("air_date")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            runtime_mins: ep.get("runtime").and_then(|v| v.as_u64()).map(|r| r as u32),
                            vote_average: ep
                                .get("vote_average")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.0) as f32,
                            overview: ep
                                .get("overview")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                        };
                        info.episode_details
                            .insert((s_num, ep_num as u32), detail);
                    }
                }
            }
        }
    }

    if !info.episode_details.is_empty() { publish(&info); }
    if let Some(images) = get(token, &format!("https://api.themoviedb.org/3/tv/{tmdb_id}/images?include_image_language=en,null")) {
        info.logo_path = tmdb_logo(tmdb_id, &images);
    }
    Some(info)
}

fn parse_web_db_bookmarks(fingerprint: &str, json: &serde_json::Value) -> Vec<valor_core::models::Bookmark> {
    let mut out = Vec::new();
    let Some(arr) = json.get("bookmarks").and_then(|v| v.as_array()) else {
        return out;
    };
    for (idx, b) in arr.iter().enumerate() {
        let start_secs = b
            .get("startTime")
            .or_else(|| b.get("time"))
            .or_else(|| b.get("start_secs"))
            .and_then(|v| v.as_f64())
            .unwrap_or(-1.0);
        if start_secs < 0.0 {
            continue;
        }
        let end_secs = b
            .get("endTime")
            .or_else(|| b.get("end_secs"))
            .and_then(|v| v.as_f64())
            .filter(|e| *e > start_secs);
        let raw_cat = b
            .get("category")
            .and_then(|v| v.as_str())
            .unwrap_or("custom");
        let is_intro = b.get("isIntro").and_then(|v| v.as_bool()).unwrap_or(false)
            || raw_cat.eq_ignore_ascii_case("intro");
        let is_outro = b.get("isOutro").and_then(|v| v.as_bool()).unwrap_or(false)
            || raw_cat.eq_ignore_ascii_case("outro")
            || raw_cat.eq_ignore_ascii_case("credits");
        let category = if is_intro {
            "intro".to_string()
        } else if is_outro {
            "credits".to_string()
        } else if raw_cat.eq_ignore_ascii_case("recap") {
            "recap".to_string()
        } else if raw_cat.eq_ignore_ascii_case("scene") {
            "scene".to_string()
        } else {
            "custom".to_string()
        };
        let title = b
            .get("title")
            .or_else(|| b.get("label"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(if is_intro { "Intro" } else if is_outro { "Outro" } else { "Bookmark" })
            .to_string();
        let mut id = b
            .get("id")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("web-{fingerprint}-{idx}-{}", (start_secs * 1000.0) as u64));
        if (is_intro || is_outro || category == "recap") && !id.starts_with("web-")
            && !id.starts_with("tidb-") && !id.starts_with("introdb-") {
            id = format!("web-{fingerprint}-{id}");
        }
        out.push(valor_core::models::Bookmark {
            id,
            fingerprint: fingerprint.to_string(),
            title,
            start_secs,
            end_secs,
            category,
            created_at: chrono::Utc::now(),
        });
    }
    out
}

struct BookmarkMedia<'a> {
    title: &'a str,
    season: Option<u32>,
    episode: Option<u32>,
    duration_secs: f64,
}

fn fetch_web_db_and_tidb_bookmarks(
    fingerprint: &str,
    mut lookup: segments::Lookup,
    search: bool,
    rematched: bool,
    BookmarkMedia { title, season, episode, duration_secs }: BookmarkMedia<'_>,
    tmdb_token: &str,
) -> BookmarkSyncResult {
    let (mut tmdb_id, mut tmdb_rating) = (lookup.tmdb, lookup.rating);

    if search && tmdb_id.is_none() && lookup.imdb.is_none() && lookup.tvdb.is_none() && !tmdb_token.is_empty() && !title.trim().is_empty() {
        let is_tv = season.is_some() || episode.is_some();
        let endpoint = if is_tv { "tv" } else { "movie" };
        let search_url = format!(
            "https://api.themoviedb.org/3/search/{endpoint}?query={}",
            url_encode_query(title)
        );
        if let Some(s_json) = tmdb_get_json(tmdb_token, &search_url) {
            if let Some(first) = s_json.get("results").and_then(|v| v.as_array()).and_then(|a| a.first()) {
                tmdb_id = first.get("id").and_then(|v| v.as_u64());
                tmdb_rating = first
                    .get("vote_average")
                    .and_then(|v| v.as_f64())
                    .map(|r| r as f32)
                    .filter(|r| *r > 0.0);
            }
        }
    }

    let mut web_url = format!(
        "https://player.streamiteasy.xyz/api/timestamps?videoId={}&autoSync={}",
        url_encode_query(fingerprint), lookup.theintrodb
    );
    if let Some(id) = tmdb_id {
        web_url.push_str(&format!("&tmdbId={id}"));
    }
    if let (Some(s), Some(e)) = (season, episode) {
        web_url.push_str(&format!("&season={s}&episode={e}"));
    }
    if duration_secs > 1.0 {
        web_url.push_str(&format!("&duration={:.0}", duration_secs));
    }

    let mut bookmarks = Vec::new();
    let mut tidb_synced = false;

    let web = (!fingerprint.contains("://") && !fingerprint.contains(['/', '\\']))
        .then(|| http_get_json(&web_url, "")).flatten();
    if let Some(web_json) = web {
        tidb_synced = web_json
            .get("inIntroDb")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let web_id = web_json.get("tmdbId").or_else(|| web_json.get("tmdb_id"))
            .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
        // The web cache is keyed by fingerprint and can outlive a corrected match.
        let trusted = if rematched { web_id.is_some() && web_id == tmdb_id }
            else { tmdb_id.is_none() || web_id.is_none() || web_id == tmdb_id };
        tidb_synced &= trusted;
        bookmarks.extend(parse_web_db_bookmarks(fingerprint, &web_json).into_iter()
            .filter(|b| trusted || matches!(b.category.as_str(), "custom" | "scene")));
    }

    lookup.tmdb = tmdb_id;
    if lookup.introdb && lookup.imdb.is_none() && !tmdb_token.is_empty() {
        if let Some(id) = tmdb_id {
            let kind = if season.is_some() { "tv" } else { "movie" };
            let url = format!("https://api.themoviedb.org/3/{kind}/{id}/external_ids");
            lookup.imdb = tmdb_get_json(tmdb_token, &url)
                .and_then(|v| v["imdb_id"].as_str().map(str::to_owned));
        }
    }
    let before = bookmarks.len();
    let (tvdb_id,no_outro) = lookup.fetch(fingerprint,season,episode,duration_secs,&mut bookmarks);
    tidb_synced |= bookmarks.len() > before;

    BookmarkSyncResult {
        tmdb_id,
        fingerprint: fingerprint.to_string(),
        bookmarks,
        tmdb_rating,
        tidb_synced,
        tvdb_id,
        no_outro,
    }
}

fn push_bookmarks_to_web_db(bookmarks: &[valor_core::models::Bookmark]) {
    if bookmarks.is_empty() {
        return;
    }
    let video_id = bookmarks[0].fingerprint.clone();
    let arr: Vec<serde_json::Value> = bookmarks
        .iter()
        .map(|bm| {
            let is_intro = bm.category.eq_ignore_ascii_case("intro");
            let is_outro = bm.category.eq_ignore_ascii_case("credits")
                || bm.category.eq_ignore_ascii_case("outro");
            serde_json::json!({
                "id": bm.id,
                "videoId": bm.fingerprint,
                "title": bm.title,
                "label": bm.title,
                "startTime": bm.start_secs,
                "time": bm.start_secs,
                "endTime": bm.end_secs,
                "category": if is_intro { "Intro" } else if is_outro { "Outro" } else { &bm.category },
                "isIntro": is_intro,
                "isOutro": is_outro,
                "createdBy": "manual"
            })
        })
        .collect();
    let body = serde_json::json!({
        "userId": "admin",
        "videoId": video_id,
        "bookmarks": arr,
    });
    http_post_json("https://player.streamiteasy.xyz/api/timestamps", &body);
}

const WEB_TRAKT_CLIENT_ID: &str = "V4WfZovVxhKMc-KNyfTHgL_KtI84gJLnBHMss-qwu88";

fn trakt_client_id() -> String {
    let from_env = load_env_key(&["VITE_TRAKT_CLIENT_ID"]);
    if from_env.is_empty() {
        WEB_TRAKT_CLIENT_ID.to_string()
    } else {
        from_env
    }
}

fn maybe_queue_remote_head(
    url: &str,
    cache: &mut HashMap<String, Option<String>>,
    tx: &Sender<(String, Option<String>)>,
) {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return;
    }
    if trimmed.contains("/api/valor/stream/") || cache.contains_key(trimmed) {
        return;
    }
    if !valor_player::display_name_from_url(trimmed).eq_ignore_ascii_case("Remote Media") {
        return;
    }
    if let Some(title) = valor_player::disk_cache::cached_remote_filename(trimmed) {
        cache.insert(trimmed.to_string(), Some(title.clone()));
        let _ = tx.send((trimmed.to_string(), Some(title)));
        return;
    }
    cache.insert(trimmed.to_string(), None);
    let url_owned = trimmed.to_string();
    let tx = tx.clone();
    std::thread::Builder::new()
        .name("valor-remote-head".into())
        .spawn(move || {
            let title = resolve_remote_header_title(&url_owned);
            let _ = tx.send((url_owned, title));
        })
        .ok();
}

fn resolve_remote_header_title(url: &str) -> Option<String> {
    let mut cmd = silent_curl();
    cmd.args(["-sI", "-L", "--max-time", "3", "-A", VALOR_USER_AGENT, url]);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let headers = String::from_utf8_lossy(&out.stdout);
    for line in headers.lines().rev() {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-disposition") {
                if let Some(filename) = valor_player::parse_content_disposition(value) {
                    let clean = valor_player::clean_remote_media_title(&filename);
                    if !valor_player::is_generic_or_opaque_remote_title(&clean) {
                        return Some(clean);
                    }
                }
            }
        }
    }
    None
}

fn curl_http_json(
    method: &str,
    url: &str,
    body: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (u16, Option<serde_json::Value>, bool) {
    let mut cmd = silent_curl();
    cmd.args(["-sS", "--max-time", "8", "-X", method, "-w", "\n%{http_code}"]);
    for (k, v) in extra_headers {
        cmd.args(["-H", &format!("{k}: {v}")]);
    }
    if let Some(payload) = body {
        cmd.args(["-H", "Content-Type: application/json", "-d", payload]);
    }
    cmd.arg(url);
    let Ok(output) = cmd.output() else {
        tracing::warn!("curl spawn failed for {method} {url}");
        return (0, None, false);
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        tracing::warn!(
            "curl failed for {method} {url} status={:?} stderr={}",
            output.status.code(),
            stderr.trim()
        );
        return (0, None, false);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (raw_body, code_str) = match text.rsplit_once('\n') {
        Some((b, c)) => (b.trim(), c.trim()),
        None => ("", text.trim()),
    };
    let status = code_str.parse::<u16>().unwrap_or(0);
    let json = if raw_body.is_empty() {
        None
    } else {
        match serde_json::from_str::<serde_json::Value>(raw_body) {
            Ok(v) => Some(v),
            Err(_) => {
                let preview: String = raw_body.chars().take(240).collect();
                tracing::warn!("Non-JSON response for {method} {url} status={status} body={preview}");
                None
            }
        }
    };
    (status, json, status > 0)
}

fn http_post_json_resp(url: &str, body: &serde_json::Value, extra_headers: &[(&str, &str)]) -> Option<serde_json::Value> {
    let payload = serde_json::to_string(body).ok()?;
    if let Some((base, path)) = url.split_once("/api/valor/").filter(|(base, _)| base.starts_with("http://")) {
        return crate::valor_share::peer_json_request(base, "POST", &format!("/api/valor/{path}"), Some(payload.as_bytes()), extra_headers).ok();
    }
    let (status, json, _) = curl_http_json("POST", url, Some(&payload), extra_headers);
    if (200..300).contains(&status) {
        json
    } else {
        None
    }
}

fn request_trakt_device_code() -> Option<(String, String, String)> {
    let res = http_post_json_resp(
        "https://player.streamiteasy.xyz/api/trakt/device/code",
        &serde_json::json!({}),
        &[],
    )
    .or_else(|| {
        let cid = trakt_client_id();
        http_post_json_resp(
            "https://api.trakt.tv/oauth/device/code",
            &serde_json::json!({ "client_id": cid }),
            &[("trakt-api-version", "2"), ("trakt-api-key", &cid), ("User-Agent", VALOR_USER_AGENT)],
        )
    })?;
    let user_code = res.get("user_code")?.as_str()?.to_string();
    let device_code = res.get("device_code")?.as_str()?.to_string();
    let verify_url = res
        .get("verification_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://trakt.tv/activate")
        .to_string();
    Some((user_code, device_code, verify_url))
}

fn poll_trakt_device_token(device_code: &str) -> Result<(String, String, String), String> {
    let cid = trakt_client_id();
    let secret = load_env_key(&["TRAKT_CLIENT_SECRET", "VITE_TRAKT_CLIENT_SECRET"]);
    let proxy_payload = serde_json::json!({ "code": device_code }).to_string();
    let (proxy_status, proxy_json, proxy_ok) = curl_http_json(
        "POST",
        "https://player.streamiteasy.xyz/api/trakt/device/token",
        Some(&proxy_payload),
        &[],
    );
    let (status, json, reached) = if proxy_ok && proxy_status > 0 && proxy_status < 500 {
        (proxy_status, proxy_json, true)
    } else {
        let mut direct_body = serde_json::json!({
            "code": device_code,
            "client_id": cid,
        });
        if !secret.trim().is_empty() {
            direct_body["client_secret"] = serde_json::Value::String(secret);
        }
        let direct_payload = direct_body.to_string();
        curl_http_json(
            "POST",
            "https://api.trakt.tv/oauth/device/token",
            Some(&direct_payload),
            &[
                ("trakt-api-version", "2"),
                ("trakt-api-key", &cid),
                ("User-Agent", VALOR_USER_AGENT),
            ],
        )
    };

    if !reached || status == 0 {
        return Err("Unable to reach Trakt backend.".to_string());
    }
    if status == 400 {
        return Err("Authorization still pending — finish entering the code on trakt.tv/activate and try again.".to_string());
    }
    if status == 404 {
        return Err("Device code not found — click Connect Trakt to request a new code.".to_string());
    }
    if status == 409 {
        return Err("Code was already used — click Connect Trakt for a new code.".to_string());
    }
    if status == 410 {
        return Err("Device code expired — click Connect Trakt to request a new code.".to_string());
    }
    if status == 418 {
        return Err("Authorization was denied on Trakt.".to_string());
    }
    if status == 429 {
        return Err("Polling too fast — wait a few seconds and try again.".to_string());
    }
    if !(200..300).contains(&status) {
        let detail = json
            .as_ref()
            .and_then(|v| {
                v.get("error_description")
                    .or_else(|| v.get("error"))
                    .and_then(|m| m.as_str())
            })
            .unwrap_or("Unexpected response from Trakt");
        return Err(format!("{detail} (HTTP {status})."));
    }

    let res = json.ok_or_else(|| "Empty token response from Trakt.".to_string())?;
    let Some(access_token) = res.get("access_token").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
        return Err("Authorization still pending — finish entering the code on trakt.tv/activate and try again.".to_string());
    };
    let refresh_token = res
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut username = String::new();
    if let Some(user_json) = http_post_json_resp(
        "https://player.streamiteasy.xyz/api/trakt/user",
        &serde_json::json!({ "access_token": access_token }),
        &[],
    ) {
        username = user_json
            .get("user")
            .and_then(|u| u.get("username"))
            .or_else(|| user_json.get("username"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
    } else {
        let auth = format!("Bearer {access_token}");
        let (ustatus, ujson, _) = curl_http_json(
            "GET",
            "https://api.trakt.tv/users/me",
            None,
            &[
                ("Accept", "application/json"),
                ("Authorization", &auth),
                ("trakt-api-version", "2"),
                ("trakt-api-key", &cid),
                ("User-Agent", VALOR_USER_AGENT),
            ],
        );
        if (200..300).contains(&ustatus) {
            if let Some(ujson) = ujson {
                username = ujson
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
        }
    }
    Ok((access_token.to_string(), refresh_token, username))
}

/// Fetch the connected user's own Trakt ratings, for use as a *fallback*
/// rating source when TMDB has no `vote_average` for a title.
/// `GET /users/{username}/ratings/{movies|shows|episodes}` — the `me` slug
/// works too, but we have the username stored from device auth.
fn duration_hms(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

// A watched show contains individual episodes. Its title alone never
// means that every episode of that series has been watched.
fn ingest_watched(value: &serde_json::Value, out: &mut std::collections::HashSet<String>) {
    for entry in value.as_array().into_iter().flatten() {
        let show = entry.get("show");
        let Some(media) = show.or_else(||entry.get("movie")) else {continue};
        let mut ids = Vec::new();
        if let Some(id) = media["ids"]["tmdb"].as_u64() {
            ids.push(format!("tmdb:{id}"));
        }
        if let Some(id) = media["ids"]["imdb"].as_str() {
            ids.push(format!("imdb:{id}"));
        }
        if let Some(title) = media["title"].as_str() {
            ids.push(title.to_lowercase());
        }
        if show.is_none() {
            out.extend(ids);
            continue;
        }
        for season in entry["seasons"].as_array().into_iter().flatten() {
            let Some(s) = season["number"].as_u64() else {continue};
            for episode in season["episodes"].as_array().into_iter().flatten() {
                if let Some(e) = episode["number"].as_u64() {
                    for id in &ids {out.insert(format!("episode:{id}:{s}:{e}"));}
                }
            }
        }
    }
}

#[test]
fn trakt_watched_keys_are_specific_to_each_episode() {
    let mut keys = std::collections::HashSet::new();
    ingest_watched(&serde_json::json!([{"show":{"title":"Test","ids":{"tmdb":32}},
        "seasons":[{"number":1,"episodes":[{"number":7}]}]}]), &mut keys);
    assert!(keys.contains("episode:tmdb:32:1:7"));
    assert!(keys.contains("episode:test:1:7"));
    assert!(!keys.contains("test") && !keys.contains("episode:test:1:8"));
}

fn for_each_trakt_list(
    access_token: &str,
    username: &str,
    section: &str,
    mut ingest: impl FnMut(&serde_json::Value, &str),
) {
    let token = access_token.trim();
    if token.is_empty() {
        return;
    }
    let slug = if username.trim().is_empty() { "me" } else { username.trim() };
    let cid = trakt_client_id();
    let auth = format!("Bearer {token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("trakt-api-version", "2"),
        ("trakt-api-key", cid.as_str()),
        ("User-Agent", VALOR_USER_AGENT),
    ];
    for kind in ["movie", "show"] {
        let url = format!("https://api.trakt.tv/users/{slug}/{section}/{kind}s?limit=1000");
        if let Ok(v) = http_get_json_headers(&url, &headers) {
            ingest(&v, kind);
        }
    }
}

fn fetch_trakt_watched_keys_checked(
    access_token: &str,
    username: &str,
) -> Result<std::collections::HashSet<String>, String> {
    let token = access_token.trim();
    if token.is_empty() {
        return Err("not connected".into());
    }
    let slug = if username.trim().is_empty() { "me" } else { username.trim() };
    let cid = trakt_client_id();
    let auth = format!("Bearer {token}");
    let headers = [
        ("Authorization", auth.as_str()),
        ("trakt-api-version", "2"),
        ("trakt-api-key", cid.as_str()),
        ("User-Agent", VALOR_USER_AGENT),
    ];
    let mut out = std::collections::HashSet::new();
    for kind in ["movie", "show"] {
        let url = format!("https://api.trakt.tv/users/{slug}/watched/{kind}s?limit=1000");
        let (status, response, reached) = curl_http_json("GET", &url, None, &headers);
        tracing::info!("Trakt GET {url} status={status} reached={reached}");
        if !reached {
            return Err(format!("offline or unreachable requesting {url}"));
        }
        if status == 401 {
            return Err("login expired (HTTP 401)".into());
        }
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status} for {url}: {response:?}"));
        }
        if let Some(v) = response {
            ingest_watched(&v, &mut out);
        }
    }
    Ok(out)
}

fn fetch_trakt_ratings(access_token: &str, username: &str) -> std::collections::HashMap<String, f32> {
    let mut out = std::collections::HashMap::new();
    for_each_trakt_list(access_token, username, "ratings", |v, kind| {
        let Some(arr) = v.as_array() else { return };
        for entry in arr {
            let rating = entry.get("rating").and_then(|r| r.as_f64()).unwrap_or(0.0) as f32;
            if rating <= 0.0 {
                continue;
            }
            let item = entry.get(kind).unwrap_or(entry);
            let tmdb = item
                .get("ids")
                .and_then(|ids| ids.get("tmdb"))
                .and_then(|t| t.as_u64());
            if let Some(tmdb) = tmdb {
                out.insert(format!("{kind}:{tmdb}"), rating);
            }
            if kind == "episode" {
                if let (Some(tmdb), Some(s), Some(e)) = (
                    tmdb,
                    entry.get("season").and_then(|x| x.as_u64()),
                    entry.get("episode").and_then(|x| x.as_u64()),
                ) {
                    out.insert(format!("episode:{tmdb}:{s}:{e}"), rating);
                }
            }
            if let Some(title) = item.get("title").and_then(|t| t.as_str()) {
                out.entry(title.to_lowercase()).or_insert(rating);
            }
        }
    });
    out
}

fn reveal_config_folder(file: &std::path::Path, open: impl FnOnce(&str) -> std::io::Result<()>) -> std::io::Result<()> {
    let folder = file.parent().filter(|p| p.is_absolute() && p.is_dir())
        .and_then(|p| p.to_str()).ok_or(std::io::ErrorKind::InvalidInput)?;
    open(folder)
}

#[test]
fn vlc_config_folder_target() {
    let dir = tempfile::tempdir().unwrap();
    reveal_config_folder(&dir.path().join("config.toml"), |target| {
        assert_eq!(std::path::Path::new(target), dir.path());
        Ok(())
    }).unwrap();
    assert!(reveal_config_folder(std::path::Path::new("config.toml"), |_| panic!()).is_err());
    assert!(reveal_config_folder(&dir.path().join("config.toml"), |_| Err(std::io::ErrorKind::PermissionDenied.into())).is_err());
}

fn open_url_in_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer").arg(url).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open").arg(url).spawn()?;
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
    }
    Ok(())
}

fn tmdb_logo(id: u64, images: &serde_json::Value) -> Option<PathBuf> {
    let logo = images["logos"].as_array()?.iter()
        .filter(|logo| logo["file_path"].as_str().is_some_and(|p| p.ends_with(".png")))
        .min_by_key(|logo| logo["iso_639_1"] != "en")?;
    tmdb_artwork(id, "logo", "w500", logo["file_path"].as_str())
}

fn tmdb_artwork(id: u64, kind: &str, size: &str, image: Option<&str>) -> Option<PathBuf> {
    let image = image?.strip_prefix('/')?;
    if !image.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) { return None; }
    let dir = valor_ui::media_pages::cached_thumbnail_dir()?.join("tmdb");
    std::fs::create_dir_all(&dir).ok()?;
    let dest = dir.join(format!("{kind}-{id}-{size}-{image}"));
    if dest.is_file() { return Some(dest); }
    let tmp = tempfile::NamedTempFile::new_in(&dir).ok()?.into_temp_path();
    let ok = silent_curl().args(["-fsSL", "--max-time", "20", "-o"]).arg(tmp.as_os_str())
        .arg(format!("https://image.tmdb.org/t/p/{size}/{image}")).status().is_ok_and(|s| s.success());
    if ok && image::ImageReader::open(&tmp).ok()?.with_guessed_format().ok()?.into_dimensions().is_ok() {
        if let Err(error) = tmp.persist(&dest) {
            tracing::warn!(%error, "Could not cache title artwork");
        }
    }
    dest.is_file().then_some(dest)
}

fn load_tmdb_art(info: &mut valor_ui::shell_state::TmdbSeriesInfo, json: &serde_json::Value, kind: &str) {
    info.poster_path = tmdb_artwork(info.tmdb_id, kind, "w500", json["poster_path"].as_str());
    info.backdrop_path = tmdb_artwork(info.tmdb_id, kind, "w780", json["backdrop_path"].as_str());
    tracing::info!(id = info.tmdb_id, ready = info.backdrop_path.is_some(), "TMDB artwork finished");
}

fn parse_tmdb_details(info: &mut valor_ui::shell_state::TmdbSeriesInfo, json: &serde_json::Value, kind: &str) {
    tracing::info!(id = info.tmdb_id, "TMDB result");
    let tv = kind == "tv";
    if let Some(name) = json[if tv { "name" } else { "title" }].as_str() {
        info.name = name.to_owned();
    }
    info.release_year = json[if tv { "first_air_date" } else { "release_date" }]
        .as_str().and_then(|date| date.get(..4)).unwrap_or_default().to_owned();
    info.regions = json["production_countries"].as_array().into_iter().flatten()
        .filter_map(|c| c["iso_3166_1"].as_str().map(str::to_owned)).collect();
    let ratings = if tv { &json["content_ratings"]["results"] } else { &json["release_dates"]["results"] };
    info.certification = ratings.as_array().into_iter().flatten()
        .find(|r| r["iso_3166_1"] == "US").and_then(|r| if tv { r["rating"].as_str() }
            else { r["release_dates"].as_array()?.iter().filter_map(|d| d["certification"].as_str()).find(|v| !v.is_empty()) })
        .unwrap_or_default().to_owned();
    info.status = json["status"].as_str().unwrap_or_default().to_owned();
    info.next_episode_to_air = json["next_episode_to_air"].as_object().and_then(|ep| {
        Some(valor_ui::shell_state::TmdbNextEpisode {
            season: ep.get("season_number")?.as_u64()? as u32,
            episode: ep.get("episode_number")?.as_u64()? as u32,
            title: ep.get("name")?.as_str()?.to_owned(),
            air_date: ep.get("air_date")?.as_str()?.to_owned(),
        })
    });
    info.overview = json["overview"].as_str().unwrap_or_default().to_owned();
    info.cast = json["credits"]["cast"].as_array().into_iter().flatten().take(16).filter_map(|p|
        Some(valor_ui::shell_state::TmdbCastMember {
            name: p["name"].as_str()?.to_owned(), role: p["character"].as_str().unwrap_or_default().to_owned(),
            profile_url: p["profile_path"].as_str().map(str::to_owned),
            ..Default::default()
        })).collect();
    info.directors = json["credits"]["crew"].as_array().into_iter().flatten()
        .filter(|p| p["job"] == "Director").filter_map(|p| p["name"].as_str().map(String::from)).collect();
}

impl ValorShellApp {
    // Cap concurrent library-wide TMDB passes. Startup, token-change,
    // picker-accept and the periodic backfill each spawn a full pass;
    // without a cap a slow network turned into N overlapping single-
    // threaded curl chains hammering TMDB (429s) and starving artwork
    // downloads — the "nothing updates for 15 minutes" freeze. Passes
    // beyond the cap are dropped: the backfill re-runs within a minute
    // and every result is disk-cached, so nothing is lost.
    const TMDB_MAX_CONCURRENT_PASSES: usize = 2;

    fn prioritize_open_movie(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let archive_movie = self.network.archive.as_ref().and_then(|a| a.selected_movie());
        let Some(fp) = archive_movie.map(|m| m.fingerprint.clone())
            .or_else(|| self.state.netflix_detail.as_ref().filter(|d| d.series.is_none()).map(|d| d.fp.clone()))
            .or_else(|| ctx.data(|d| d.get_temp::<String>(egui::Id::unique("library_movie")))) else { return };
        if self.last_detail_request.as_ref().is_some_and(|(last, at)| last == &fp && at.elapsed().as_secs() < 60) { return; }
        if self.detail_worker.load(Ordering::Acquire) { return; }
        let Some(item) = archive_movie.or_else(|| self.items.iter().chain(self.state.library_cache.active_items.iter()).find(|i| i.fingerprint == fp)).cloned() else { return };
        if self.state.tmdb_library_details.get(&fp).is_some_and(|i|
            !i.name.is_empty() && self.has_cached_match(&fp) && chrono::Utc::now().timestamp() - i.fetched_at < 3600 && (i.cast.is_empty() || i.cast.iter().any(|p| p.profile_url.is_some()))) {
            self.last_detail_request = Some((fp,std::time::Instant::now()));
            return;
        }
        self.last_detail_request = Some((fp.clone(),std::time::Instant::now()));
        if self.tmdb_token.is_empty() {
            return;
        }
        let tele = self.state.media_telemetry.get(&fp).cloned().map(|t|(fp,t)).into_iter().collect();
        let token = self.tmdb_token.clone();
        let tx = self.telemetry_tx.clone();
        let recs = self.recs_tx.clone();
        let worker = self.detail_worker.clone();
        worker.store(true,Ordering::Release);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            FRESH_TMDB.set(true);
            resolve_library_tmdb_and_recommendations(&[item],&tele,&token,&tx,&recs);
            worker.store(false,Ordering::Release);
            ctx.request_repaint();
        });
    }

    fn has_cached_match(&self, fp: &str) -> bool {
        self.state.tmdb_library_details.get(fp).is_some_and(|details|
            !details.name.is_empty() && self.state.media_telemetry.get(fp)
                .and_then(|t| t.tmdb_id) == Some(details.tmdb_id))
    }

    fn refresh_matches(&self, items: Vec<valor_core::models::MediaItem>) {
        use std::sync::atomic::Ordering;
        if self.tmdb_in_flight.load(Ordering::SeqCst) >= Self::TMDB_MAX_CONCURRENT_PASSES {
            return;
        }
        self.tmdb_in_flight.fetch_add(1, Ordering::SeqCst);
        // Drop fingerprints already resolved with artwork this session.
        let items: Vec<valor_core::models::MediaItem> = items
            .into_iter()
            .filter(|it| {
                valor_core::path_utils::audio_mime(it.file_path.as_ref()).is_none()
                    && !self.has_cached_match(&it.fingerprint)
            })
            .collect();
        if items.is_empty() {
            self.tmdb_in_flight.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let tele = self.state.media_telemetry.clone();
        let token = self.tmdb_token.clone();
        let tx = self.telemetry_tx.clone();
        let recs = self.recs_tx.clone();
        let counter = std::sync::Arc::clone(&self.tmdb_in_flight);
        std::thread::spawn(move || {
            resolve_library_tmdb_and_recommendations(&items, &tele, &token, &tx, &recs);
            counter.fetch_sub(1, Ordering::SeqCst);
            // Decrement-then-recheck closes the race where a pass queued
            // behind the cap was dropped while slots were freeing — the
            // backfill picks the remainder up on its next tick.
        });
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TmdbSearchKind {
    #[default]
    All,
    Movie,
    Tv,
}

#[derive(Clone, Debug)]
struct TmdbHit {
    id: u64,
    media_type: String,
    title: String,
    year: String,
    rating: f32,
    overview: String,
}

type TmdbHits = Vec<TmdbHit>;

#[derive(Default)]
struct TmdbPicker {
    single_link: bool,
    primary_fingerprint: Option<String>,
    mapping: Option<episode_mapping::Mapping>,
    query: String,
    search_kind: TmdbSearchKind,
    series: Option<String>,
    files: Vec<String>,
    results: TmdbHits,
    pending: Option<Receiver<Option<TmdbHits>>>,
    selected: Option<usize>,
    focused: bool,
    auto_searched: bool,
    status: String,
}

impl TmdbPicker {
    fn series_metadata<'a>(&'a self, state: &'a ShellState) -> impl Iterator<Item = &'a valor_ui::shell_state::TmdbSeriesInfo> {
        self.series.as_deref().and_then(|key| state.tmdb_info_for(key))
            .into_iter()
            .chain(self.primary_fingerprint.iter().chain(&self.files)
                .filter_map(|fp| state.tmdb_library_details.get(fp)))
            .filter(|info| info.tmdb_id > 0 && info.media_type != "movie")
    }

    fn mapping_for(&self, hit: TmdbHit, state: &ShellState, token: &str, ctx: &egui::Context) -> episode_mapping::Mapping {
        let cached = self.series_metadata(state)
            .chain(state.tmdb_series_cache.values())
            .filter(move |info| info.tmdb_id == hit.id && info.media_type != "movie");
        episode_mapping::Mapping::new(hit, cached, token, ctx)
    }

    fn trigger_search(&mut self, ctx: &egui::Context, token: &str) {
        if self.query.trim().is_empty() {
            return;
        }
        if token.is_empty() {
            self.status = "Configure TMDB in Settings first.".into();
            return;
        }
        self.selected = None;
        self.results.clear();
        self.status.clear();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let token = token.to_owned();
        let q = self.query.trim().to_owned();
        let kind = self.search_kind;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(tmdb_candidates(&token, kind, &q));
            ctx.request_repaint();
        });
    }

    fn show(&mut self, ui: &mut egui::Ui, token: &str, state: &ShellState, close: &mut bool) -> Option<TmdbHit> {
        use egui::{vec2, Align, Button, Color32, CornerRadius, Frame, Key, Layout, Margin, RichText, Stroke, TextEdit};
        if let Some(mapping) = &mut self.mapping {
            let mut back = false;
            if mapping.show(ui, close, &mut back) { return Some(mapping.hit.clone()); }
            if back {
                self.mapping = None;
                self.status.clear();
            }
            if !self.status.is_empty() { ui.colored_label(stream_ui::SECONDARY, &self.status); }
            return None;
        }
        let accent = Color32::from_rgb(229, 9, 20);
        let surface = Color32::from_rgb(12, 12, 12);
        let border = Color32::from_rgb(48, 48, 48);
        let width = (ui.ctx().content_rect().width() - 72.).clamp(300., 620.);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(8., 10.);

        if let Some(rx) = &self.pending {
            if let Ok(result) = rx.try_recv() {
                self.status = match &result {
                    None => "Search failed. Check your TMDB API key and connection.",
                    Some(v) if v.is_empty() => "No matches found. Try another title, year, or numeric TMDB ID.",
                    _ => "",
                }
                .into();
                self.results = result.unwrap_or_default();
                self.pending = None;
            }
        }

        // Auto-search once when opened with a prefilled title.
        if !self.auto_searched && !self.query.trim().is_empty() && !token.is_empty() {
            self.auto_searched = true;
            self.trigger_search(ui.ctx(), token);
        }

        // Header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                ui.label(RichText::new("TMDB METADATA").size(10.5).strong().color(accent));
                ui.label(RichText::new("Change TMDB match").size(20.).strong().color(Color32::WHITE));
                let scope = if self.files.len() == 1 {
                    "Applies to 1 item".to_owned()
                } else {
                    format!("Applies to {} items", self.files.len())
                };
                ui.label(RichText::new(scope).size(12.5).color(Color32::from_gray(165)));
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                let (rect, resp) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::click());
                let c = rect.center();
                ui.painter().circle_filled(
                    c,
                    15.,
                    Color32::from_white_alpha(if resp.hovered() { 42 } else { 18 }),
                );
                for y in [-5., 5.] {
                    ui.painter().line_segment(
                        [c + vec2(-5., -y), c + vec2(5., y)],
                        Stroke::new(1.7, Color32::from_gray(225)),
                    );
                }
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Close (Esc)")
                    .clicked()
                {
                    *close = true;
                }
            });
        });

        // Search scope pills: All / Movies / TV Shows (never locked to old type!)
        let mut kind_changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            for (kind, label) in [
                (TmdbSearchKind::All, "All"),
                (TmdbSearchKind::Movie, "Movies"),
                (TmdbSearchKind::Tv, "TV Shows"),
            ] {
                let active = self.search_kind == kind;
                let btn = Button::new(
                    RichText::new(label)
                        .size(12.5)
                        .strong()
                        .color(if active { Color32::WHITE } else { Color32::from_gray(190) }),
                )
                .fill(if active {
                    Color32::from_rgb(229, 9, 20)
                } else {
                    Color32::from_rgb(38, 38, 38)
                })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(4))
                .min_size(vec2(84., 32.));
                if ui
                    .add(btn)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !active
                {
                    self.search_kind = kind;
                    kind_changed = true;
                }
            }
        });
        if kind_changed && !self.query.trim().is_empty() {
            self.trigger_search(ui.ctx(), token);
        }

        // Search input + Search button
        let mut submit_search = false;
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 96.).max(120.);
            let resp = Frame::new()
                .fill(surface)
                .stroke(Stroke::new(1., border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width((input_w - 24.).max(80.));
                    ui.add(
                        TextEdit::singleline(&mut self.query)
                            .desired_width(f32::INFINITY)
                            .frame(Frame::NONE)
                            .hint_text("Search movie, show title, or TMDB ID…"),
                    )
                })
                .inner;
            if !self.focused {
                resp.request_focus();
                self.focused = true;
            }
            if resp.changed() {
                self.pending = None;
                self.results.clear();
                self.selected = None;
                self.status.clear();
            }
            let enter = (resp.has_focus() || resp.lost_focus())
                && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = self.pending.is_none() && !self.query.trim().is_empty();
            let search_btn = ui
                .add_enabled(
                    ready,
                    Button::new(RichText::new("Search").size(13.).strong().color(Color32::BLACK))
                        .fill(Color32::WHITE)
                        .corner_radius(CornerRadius::same(10))
                        .min_size(vec2(84., 36.)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            submit_search = ready && (search_btn.clicked() || enter);
        });
        if submit_search {
            self.trigger_search(ui.ctx(), token);
        }

        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.).color(accent));
                ui.label(RichText::new("Searching TMDB…").size(12.5).color(Color32::from_gray(180)));
            });
        }
        if !self.status.is_empty() {
            ui.label(RichText::new(&self.status).size(12.5).color(Color32::from_rgb(255, 165, 156)));
        }

        // Result cards
        let height = (ui.ctx().content_rect().height() - 320.).clamp(120., 360.);
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                for (idx, hit) in self.results.iter().enumerate() {
                    let is_sel = self.selected == Some(idx);
                    let is_tv = hit.media_type == "tv";
                    let fill = if is_sel {
                        Color32::from_rgb(38, 20, 22)
                    } else {
                        Color32::from_rgb(28, 28, 28)
                    };
                    let stroke = Stroke::new(
                        if is_sel { 1.4 } else { 1.0 },
                        if is_sel { accent } else { Color32::from_rgb(44, 44, 44) },
                    );
                    let inner = Frame::new()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(14, 11))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 4.).max(140.));
                            ui.horizontal(|ui| {
                                let badge_bg = if is_tv {
                                    Color32::from_rgba_unmultiplied(244, 48, 64, 42)
                                } else {
                                    Color32::from_rgba_unmultiplied(70, 145, 255, 42)
                                };
                                let badge_fg = if is_tv {
                                    Color32::from_rgb(255, 130, 142)
                                } else {
                                    Color32::from_rgb(142, 195, 255)
                                };
                                Frame::new()
                                    .fill(badge_bg)
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(if is_tv { "TV" } else { "MOVIE" })
                                                .size(10.)
                                                .strong()
                                                .color(badge_fg),
                                        );
                                    });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&hit.title)
                                            .size(14.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if is_sel {
                                        ui.label(RichText::new("✓").size(14.).strong().color(accent));
                                    }
                                    ui.label(
                                        RichText::new(format!("#{}", hit.id))
                                            .size(11.5)
                                            .color(Color32::from_gray(145)),
                                    );
                                    if hit.rating > 0.0 {
                                        ui.label(
                                            RichText::new(format!("★ {:.1}", hit.rating))
                                                .size(11.5)
                                                .color(Color32::from_rgb(255, 206, 115)),
                                        );
                                    }
                                    if !hit.year.is_empty() {
                                        ui.label(
                                            RichText::new(&hit.year)
                                                .size(12.)
                                                .color(Color32::from_gray(175)),
                                        );
                                    }
                                });
                            });
                            if !hit.overview.trim().is_empty() {
                                ui.add_space(4.);
                                let mut job = egui::text::LayoutJob::simple(
                                    hit.overview.clone(),
                                    egui::FontId::proportional(12.0),
                                    Color32::from_gray(178),
                                    ui.available_width(),
                                );
                                job.wrap.max_rows = if is_sel { 4 } else { 2 };
                                ui.label(job);
                            }
                        });
                    let click = ui
                        .interact(inner.response.rect, ui.scope_id().with(("tmdb_hit", idx)), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if click.clicked() {
                        self.selected = Some(idx);
                    }
                }
            });

        // Footer
        ui.add_space(4.);
        let picked = self.selected.and_then(|i| self.results.get(i)).cloned();
        let needs_episode = self.single_link && picked.as_ref().is_some_and(|h| h.media_type == "tv");
        ui.horizontal(|ui| {
            if let Some(ref h) = picked {
                let kind_lbl = if h.media_type == "tv" { "TV" } else { "Movie" };
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} · {} · #{}", h.title, kind_lbl, h.id))
                            .size(12.5)
                            .color(Color32::from_gray(205)),
                    )
                    .truncate(),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let confirm = ui
                    .add_enabled(
                        picked.is_some(),
                        Button::new(RichText::new(if needs_episode { "Choose episode" } else { "Apply Match" }).size(13.).strong().color(Color32::WHITE))
                            .fill(accent)
                            .corner_radius(CornerRadius::same(10))
                            .min_size(vec2(114., 36.)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if ui
                    .add(
                        Button::new(RichText::new("Cancel").size(13.).color(Color32::from_gray(215)))
                            .fill(Color32::from_white_alpha(14))
                            .stroke(Stroke::new(1., Color32::from_white_alpha(22)))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(vec2(78., 36.)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *close = true;
                }
                if confirm.clicked() {
                    if needs_episode {
                        self.mapping = Some(self.mapping_for(picked?, state, token, ui.ctx()));
                        ui.ctx().request_repaint();
                    } else {
                        return picked;
                    }
                }
                None
            })
            .inner
        })
        .inner
    }
}

fn tmdb_search(
    kind: TmdbSearchKind,
    query: &str,
    all_id_order: [&str; 2],
    mut fetch: impl FnMut(&str) -> Option<serde_json::Value>,
) -> Option<impl Iterator<Item = (TmdbHit, Option<String>)>> {
    let base = "https://api.themoviedb.org/3";
    let raw = query.trim();
    let trimmed = raw
        .strip_prefix("tmdb:")
        .or_else(|| raw.strip_prefix("TMDB:"))
        .unwrap_or(raw)
        .trim();
    let mut hits = Vec::new();
    if let Ok(id) = trimmed.parse::<u32>() {
        let kinds: &[&str] = match kind {
            TmdbSearchKind::All => &all_id_order,
            TmdbSearchKind::Movie => &["movie"],
            TmdbSearchKind::Tv => &["tv"],
        };
        for &k in kinds {
            if let Some(hit) = fetch(&format!("{base}/{k}/{id}")) {
                if hit["id"].as_u64().is_some() {
                    hits.push((k.to_owned(), hit));
                }
            }
        }
    }
    if hits.is_empty() {
        let endpoint = match kind {
            TmdbSearchKind::All => "multi",
            TmdbSearchKind::Movie => "movie",
            TmdbSearchKind::Tv => "tv",
        };
        let encoded = url_encode_query(trimmed);
        let mut json = fetch(&format!("{base}/search/{endpoint}?query={encoded}"))?;
        if let Some(items) = json.get_mut("results").and_then(|v| v.as_array_mut()) {
            for item in items.drain(..) {
                let media_type = match kind {
                    TmdbSearchKind::All => match item["media_type"].as_str() {
                        Some(m @ ("movie" | "tv")) => m,
                        _ => continue,
                    },
                    _ => endpoint,
                };
                hits.push((media_type.to_owned(), item));
            }
        }
    }

    let mut seen = std::collections::HashSet::new();
    Some(
        hits.into_iter()
            .filter_map(move |(media_type, hit)| {
                let id = hit["id"].as_u64()?;
                if !seen.insert((media_type.clone(), id)) {
                    return None;
                }
                let title = hit["name"]
                    .as_str()
                    .or_else(|| hit["title"].as_str())?
                    .to_owned();
                let date = hit["first_air_date"]
                    .as_str()
                    .or_else(|| hit["release_date"].as_str())
                    .unwrap_or_default();
                let year = date.split('-').next().unwrap_or_default().to_owned();
                let rating = hit["vote_average"].as_f64().unwrap_or_default() as f32;
                let overview = hit["overview"].as_str().unwrap_or_default().to_owned();
                let poster = hit["poster_path"].as_str().map(str::to_owned);
                Some((TmdbHit {
                    id,
                    media_type,
                    title,
                    year,
                    rating,
                    overview,
                }, poster))
            }),
    )
}

fn tmdb_candidates(token: &str, kind: TmdbSearchKind, query: &str) -> Option<TmdbHits> {
    let hits = tmdb_search(kind, query, ["movie", "tv"], |url| tmdb_get_json(token, url))?;
    Some(hits.map(|(hit, _)| hit).collect())
}

#[test]
fn tmdb_search_preserves_lookup_order_and_filters_fallback_results() {
    use serde_json::json;
    let mut requests = Vec::new();
    let hits = tmdb_search(TmdbSearchKind::All, " TMDB: 42 ", ["tv", "movie"], |url| {
        requests.push(url.to_owned());
        url.contains("/search/").then(|| json!({"results": [
            {"media_type":"person","id":42,"name":"Actor"},
            {"media_type":"tv","id":42,"name":"Show","first_air_date":"2020-11-12"},
            {"media_type":"tv","id":42,"name":"Duplicate"},
            {"media_type":"movie","title":"Missing ID"},
            {"media_type":"movie","id":42,"title":"Film","release_date":"1999-01-01",
                "poster_path":"/art","vote_average":8.5,"overview":"Synopsis"}
        ]}))
    }).unwrap().collect::<Vec<_>>();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].ends_with("/tv/42"));
    assert!(requests[1].ends_with("/movie/42"));
    assert!(requests[2].ends_with("/search/multi?query=42"));
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].0.title, "Show");
    assert_eq!(hits[0].0.year, "2020");
    assert_eq!(hits[1].0.title, "Film");
    assert_eq!(hits[1].0.year, "1999");
    assert_eq!(hits[1].0.rating, 8.5);
    assert_eq!(hits[1].0.overview, "Synopsis");
    assert_eq!(hits[1].1.as_deref(), Some("/art"));
}

type TitleSender = Sender<(String, u64, Vec<String>, f32, valor_ui::shell_state::TmdbSeriesInfo)>;

fn fetch_title_details(token: &str, kind: &str, id: u64, preview: Option<(&str, &TitleSender)>)
    -> Option<valor_ui::shell_state::TmdbSeriesInfo> {
    fetch_progressive_details(token, kind, id, |info| {
        if let Some((fp, tx)) = preview {
            let _ = tx.send((fp.to_string(), id, info.genres.clone(), info.vote_average, info.clone()));
        }
    })
}

fn fetch_progressive_details(token: &str, kind: &str, id: u64,
    publish: impl FnOnce(&valor_ui::shell_state::TmdbSeriesInfo)) -> Option<valor_ui::shell_state::TmdbSeriesInfo> {
    let json = tmdb_get_json(token, &format!("https://api.themoviedb.org/3/{kind}/{id}?append_to_response=credits,release_dates,content_ratings"))?;
    json["id"].as_u64()?;
    let mut info = valor_ui::shell_state::TmdbSeriesInfo {
        tmdb_id: id, media_type: kind.to_string(),
        genres: json["genres"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str().map(String::from)).collect(),
        vote_average: json["vote_average"].as_f64().unwrap_or_default() as f32,
        ..Default::default()
    };
    info.fetched_at = chrono::Utc::now().timestamp();
    parse_tmdb_details(&mut info, &json, kind);
    publish(&info);
    load_tmdb_art(&mut info, &json, kind);
    Some(info)
}

fn resolve_library_tmdb_and_recommendations(
    items: &[valor_core::models::MediaItem],
    tele: &std::collections::HashMap<String, valor_core::models::MediaTelemetry>,
    token: &str,
    tx: &Sender<(String, u64, Vec<String>, f32, valor_ui::shell_state::TmdbSeriesInfo)>,
    recs_tx: &Sender<Vec<valor_ui::shell_state::TmdbRecommendation>>,
) {
    let mut resolved_ids: Vec<(String, u64, String, f64)> = Vec::new();
    if token.trim().is_empty() { return; }
    let mut details_cache = std::collections::HashMap::new();
    for item in items.iter().filter(|i| !i.is_missing) {
        use valor_ui::view_models::{classify_media_item, MediaCategory};
        let network = valor_core::network_history::is_network(&item.file_path);
        let remote = network_titles::is_remote(item);
        let peer = item.peer_metadata.as_ref().filter(|_| remote);
        if network && item.title == "Network media" { continue; }
        let parsed_stream = (network && peer.is_none()).then(|| network_titles::parse(&item.title));
        let kind = if remote {
            if item.episode_number.is_some() { "tv" } else { "movie" }
        } else if FRESH_TMDB.get() { "movie" } else { match classify_media_item(item) {
            MediaCategory::Series => "tv",
            MediaCategory::Movie => "movie",
            MediaCategory::OtherMedia => {
                // Feature-length clean-title "Videos" rows are the
                // misclassified movies from the report; give them one
                // movie search instead of skipping enrichment forever.
                if item.duration >= 2400.0
                    && !item.title.trim().is_empty()
                    && item.title.chars().any(|c| c.is_alphabetic())
                {
                    "movie"
                } else {
                    continue;
                }
            }
        }};
        let title = if let Some(stream) = &parsed_stream { &stream.title }
            else if kind == "movie" { &item.title } else { item.series_id.as_deref().unwrap_or(&item.title) };
        let known = tele.get(&item.fingerprint).and_then(|t| t.tmdb_id)
            .or_else(|| peer.and_then(|p| p.tmdb_id))
            .or_else(|| parsed_stream.clone().unwrap_or_else(|| valor_library::parser::parse_media_filename(&item.file_path)).tmdb_id.map(u64::from));
        let year = if let Some(peer) = peer { peer.year } else if let Some(stream) = &parsed_stream { stream.year } else if kind == "movie" {
            valor_library::parser::parse_media_filename(&item.file_path).year
        } else { None };
        let cache_key = (remote, kind, title.to_owned(), known, year);
        let details = details_cache.entry(cache_key).or_insert_with(|| {
            let id = known.or_else(|| if remote {
                network_titles::search_id(token, kind, title, year)
            } else {
                search_tmdb_id(token, kind, title, year)
            })?;
            let preview = FRESH_TMDB.get().then_some((item.fingerprint.as_str(), tx));
            fetch_title_details(token, kind, id, preview)

        });
        if let Some(info) = details {
            let _ = tx.send((item.fingerprint.clone(), info.tmdb_id, info.genres.clone(), info.vote_average, info.clone()));
            let score = tele.get(&item.fingerprint).map_or(0.0, |t| t.time_spent_secs / (1.0 + t.skips_used as f64 * 0.25));
            resolved_ids.push((item.fingerprint.clone(), info.tmdb_id, kind.to_string(), score));
        }
    }

    if FRESH_TMDB.get() { return; }
    // Pick top-judged watched TMDB ID to fetch recommendations
    resolved_ids.sort_by(|a, b| b.3.total_cmp(&a.3));
    if let Some((_, top_id, top_kind, _)) = resolved_ids.first() {
        let rec_url = format!("https://api.themoviedb.org/3/{top_kind}/{top_id}/recommendations");
        if let Some(rec_json) = tmdb_get_json(token, &rec_url) {
            if let Some(arr) = rec_json.get("results").and_then(|v| v.as_array()) {
                let mut recs = Vec::new();
                for r in arr.iter().take(6) {
                    let Some(id) = r.get("id").and_then(|v| v.as_u64()) else { continue; };
                    let title = r
                        .get("title")
                        .or_else(|| r.get("name"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Recommended")
                        .to_string();
                    let vote = r.get("vote_average").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let year = r
                        .get("release_date")
                        .or_else(|| r.get("first_air_date"))
                        .and_then(|v| v.as_str())
                        .and_then(|d| d.get(..4))
                        .unwrap_or("")
                        .to_string();
                    recs.push(valor_ui::shell_state::TmdbRecommendation {
                        tmdb_id: id,
                        title,
                        media_type: top_kind.clone(),
                        vote_average: vote,
                        release_year: year,
                        reason: "Based on your watched media & low skips".to_string(),
                    });
                }
                let _ = recs_tx.send(recs);
            }
        }
    }
}



/// Download remote thumbnails (thumb_url) into the shared thumbnail
/// cache dir as {fingerprint}.jpg — the same place local thumbnails
/// live — so polled server media renders with artwork everywhere
/// local media does, offline included. Runs on a background thread;
/// already-cached fingerprints are skipped. Fingerprints must be a
/// plain cache stem (no path separators) — anything else is skipped.
fn spawn_remote_thumbnail_cache(items: &[valor_ui::shell_state::ServerMediaItem]) {
    let Some(dir) = valor_ui::media_pages::cached_thumbnail_dir().cloned() else {
        return;
    };
    use valor_ui::media_pages::ThumbnailJob;
    let jobs: Vec<_> = items
        .iter()
        .filter_map(|r| {
            let url = r.thumb_url.as_ref()?;
            let fp = &r.fingerprint;
            if fp.is_empty()
                || !fp
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return None;
            }

            Some((fp.clone(), (url.clone(), ThumbnailJob::new(fp))))
        })
        .collect();
    if jobs.is_empty() {
        return;
    }
    // Queue only changed thumbnails. One consumer coalesces incoming
    // batches, with at most three downloads and no disk checks on the UI.
    type Pending = std::sync::Arc<std::sync::Mutex<HashMap<String, (String, ThumbnailJob)>>>;
    static QUEUE: std::sync::OnceLock<(mpsc::SyncSender<()>, Pending)> = std::sync::OnceLock::new();
    let (tx, pending) = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        let pending = Pending::default();
        let incoming = pending.clone();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&dir);
            while rx.recv().is_ok() {
                let batch = std::mem::take(&mut *incoming.lock().unwrap());
                if batch.is_empty() { continue; }
                let jobs = std::sync::Mutex::new(batch.into_iter());
                std::thread::scope(|scope| {
                    for _ in 0..3 {
                        scope.spawn(|| loop {
                            let Some((fp, (url, _job))) = jobs.lock().unwrap().next() else { break };
                            let dest = dir.join(format!("{fp}.jpg"));
                            if dest.is_file() { continue; }
                            let tmp = dir.join(format!(".{fp}.{}.part", std::process::id()));
                            let success = if let Some((base, tail)) = url.split_once("/api/valor/thumb/")
                                .filter(|(base, _)| base.starts_with("http://")) {
                                crate::valor_share::thumbnail_bytes(base, &format!("/api/valor/thumb/{tail}"))
                                    .is_ok_and(|data| std::fs::write(&tmp, data).is_ok())
                            } else {
                                silent_curl().args(["-fsS", "--connect-timeout", "3", "--max-time", "8", "-o"])
                                    .arg(&tmp).arg(&url).status().is_ok_and(|st| st.success())
                            };
                            if success && !dest.exists() && std::fs::rename(&tmp, &dest).is_ok() {
                                valor_ui::media_pages::register_thumbnail_ready(&fp);
                            } else {
                                let _ = std::fs::remove_file(&tmp);
                            }
                        });
                    }
                });
            }
        });
        (tx, pending)
    });
    pending.lock().unwrap().extend(jobs);
    let _ = tx.try_send(());
}

fn spawn_background_thumbnailer(
    items: &[valor_core::models::MediaItem],
    excluded_paths: &[PathBuf],
    metadata: valor_ui::video_grid::MetadataCache,
) {
    let excluded = excluded_paths.to_vec();
    let items_to_process: Vec<_> = items
        .iter()
        .filter_map(|item| {
            let path = PathBuf::from(&item.file_path);
            if excluded.iter().any(|ex| valor_core::path_utils::path_is_within(&path, ex)) {
                None
            } else {
                Some((path, item.fingerprint.clone(), valor_ui::media_pages::ThumbnailJob::new(&item.fingerprint)))
            }
        })
        .collect();

    std::thread::spawn(move || {
        let Some(cache_dir) = directories::ProjectDirs::from("com", "valor", "Valor") else {
            return;
        };
        let thumb_dir = cache_dir.cache_dir().join("thumbnails");
        let _ = std::fs::create_dir_all(&thumb_dir);

        for (file_path, fingerprint, _job) in items_to_process {
            let thumb_path = thumb_dir.join(format!("{}.jpg", fingerprint));
            if !file_path.is_file() {
                continue;
            }
            if !thumb_path.exists() && crate::thumbnail_extractor::extract_thumbnail_to_file(
                &file_path, &thumb_path, 384, 384,
            ).is_ok() {
                valor_ui::media_pages::register_thumbnail_ready(&fingerprint);
            }
            let info = crate::video_metadata::read(&file_path, &thumb_path);
            metadata.write().insert(file_path.to_string_lossy().into_owned(), info);
        }
    });
}

fn format_connect_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("connection was aborted")
        || lower.contains("connection reset")
        || lower.contains("timed out")
        || lower.contains("failed to connect")
        || lower.contains("connection refused")
        || lower.contains("could not resolve")
    {
        "Could not connect to host. Make sure the device is online, Valor Share is running, and both devices are on the same LAN.".to_string()
    } else {
        raw.trim().to_string()
    }
}

/// Normalize both versions of the Valor catalog before caching or rendering.
/// Older hosts used Movie as a generic label even for numbered episodes.
fn normalize_peer_kind(item: &mut valor_ui::shell_state::ServerMediaItem) {
    if item.server_kind != "valor" { return; }
    let kind = item.media_kind.as_deref().filter(|s| !s.trim().is_empty())
        .unwrap_or(&item.kind).trim().to_ascii_lowercase();
    let wire = item.kind.trim().to_ascii_lowercase();
    let is_audio = matches!(kind.as_str(), "music" | "audio") || matches!(wire.as_str(), "music" | "audio")
        || item.file_name.as_deref().is_some_and(|f| valor_core::path_utils::audio_mime(f.as_ref()).is_some());
    let parsed = (!is_audio && kind != "video" && (item.series_name.is_none()
        || item.episode_number.is_none() || item.season_number.is_none()))
        .then(|| valor_library::parser::parse_media_filename(item.file_name.as_deref().unwrap_or(&item.title)));
    let series = matches!(kind.as_str(), "series" | "episode" | "tv" | "show")
        || wire == "episode" || item.episode_number.is_some() || item.season_number.is_some()
        || item.series_name.as_deref().is_some_and(|name| !name.trim().is_empty())
        || parsed.as_ref().is_some_and(|p| p.episode.is_some() && (p.season.is_some() || item.tmdb_id.is_none()));
    let (label, category) = if is_audio {
        ("music", "music")
    } else if series {
        if let Some(p) = parsed {
            item.episode_number = item.episode_number.or(p.episode);
            item.season_number = item.season_number.or(p.season);
            if item.series_name.as_deref().is_none_or(|s| s.trim().is_empty()) {
                item.series_name = Some(if p.episode.is_some() && !p.title.is_empty() { p.title } else { item.title.clone() });
            }
        }
        ("Episode", "Series")
    } else if kind == "movie" {
        ("Movie", "Movie")
    } else if matches!(kind.as_str(), "video" | "othermedia" | "other") {
        ("Video", "Video")
    } else { return; };
    if is_audio {
        item.series_name = None;
        item.season_number = None;
        item.episode_number = None;
        item.episode_title = None;
    }
    item.kind = label.into();
    item.media_kind = Some(category.into());
}

/// Merge a Valor Share detail payload into a cached remote item.
/// Server values win only when present/non-zero; filename-derived
/// guesses in the catalog DTO are the fallback.
fn apply_detail_to_remote_item(it: &mut valor_ui::shell_state::ServerMediaItem, d: &serde_json::Value) {
    if let Some(kind) = d["media_kind"].as_str().or_else(|| d["kind"].as_str()) {
        it.media_kind = Some(kind.to_owned());
        it.kind = d["kind"].as_str().unwrap_or(kind).to_owned();
        it.tmdb_rating = None;
        it.year = None;
    }
    // Absent fields are partial updates. Explicit nulls clear stale episode data.
    if let Some(value) = d.get("series_name") { it.series_name = value.as_str().map(str::to_owned); }
    if let Some(value) = d.get("season_number") { it.season_number = value.as_u64().and_then(|n| n.try_into().ok()); }
    if let Some(value) = d.get("episode_number") { it.episode_number = value.as_u64().and_then(|n| n.try_into().ok()); }
    if let Some(value) = d.get("episode_title") { it.episode_title = value.as_str().map(str::to_owned); }
    if d["tmdb_id"].is_null() && d.get("tmdb_id").is_some() { it.tmdb_id = None; }
    if let Some(v) = d.get("title").and_then(|x| x.as_str()) {
        if !v.is_empty() { it.title = v.to_string(); }
    }
    if let Some(v) = d.get("year").and_then(|x| x.as_u64()) {
        it.year = Some(v as u32);
    }
    if let Some(v) = d.get("duration_secs").and_then(|x| x.as_f64()) {
        if v > 0.0 { it.duration_secs = v; }
    }
    if let Some(v) = d.get("size_bytes").and_then(|x| x.as_u64()) {
        if v > 0 { it.size_bytes = v; }
    }
    if let Some(v) = d.get("width").and_then(|x| x.as_u64()) {
        it.width = Some(v as u32);
    }
    if let Some(v) = d.get("height").and_then(|x| x.as_u64()) {
        it.height = Some(v as u32);
    }
    if let Some(v) = d.get("video_codec").and_then(|x| x.as_str()) {
        it.video_codec = Some(v.to_string());
    }
    if let Some(v) = d.get("audio_codec").and_then(|x| x.as_str()) {
        it.audio_codec = Some(v.to_string());
    }
    if let Some(v) = d.get("file_name").and_then(|x| x.as_str()) {
        it.file_name = Some(v.to_string());
    }
    if let Some(v) = d.get("folder").and_then(|x| x.as_str()) {
        it.folder = Some(v.to_string());
    }
    if let Some(v) = d.get("tmdb_id").and_then(|x| x.as_u64()) {
        it.tmdb_id = Some(v).filter(|id| *id != 0);
    }
    if let Some(v) = d.get("tmdb_rating").and_then(|x| x.as_f64()) {
        it.tmdb_rating = Some(v as f32);
    }
    if let Some(v) = d.get("is_hdr").and_then(|x| x.as_bool()) {
        it.is_hdr = Some(v);
    }
    if let Some(v) = d.get("bitrate_kbps").and_then(|x| x.as_u64()) {
        it.bitrate_kbps = Some(v);
    }
    if let Some(v) = d.get("container").and_then(|x| x.as_str()) {
        it.container = Some(v.to_string());
    }
    if let Some(arr) = d.get("genres").and_then(|x| x.as_array()) {
        it.genres = arr.iter().filter_map(|g| g.as_str().map(|s| s.to_string())).collect();
    }
    if let Some(arr) = d.get("quality_ladder").and_then(|x| x.as_array()) {
        let ladder: Vec<String> = arr.iter().filter_map(|g| g.as_str().map(|s| s.to_string())).collect();
        if !ladder.is_empty() { it.quality_ladder = ladder; }
    }
    normalize_peer_kind(it);
    let langs = |key: &str| -> Vec<String> {
        d.get(key)
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("language").and_then(|l| l.as_str()).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let al = langs("audio_tracks");
    if !al.is_empty() { it.audio_languages = al; }
    let sl = langs("subtitle_tracks");
    if !sl.is_empty() { it.subtitle_languages = sl; }
    // Prefer the server's Auto HLS URL as the canonical stream_url so
    // every later open (queue, next-episode, resume) starts in Auto.
    if let Some(u) = ["hls_stream_url", "stream_url"].iter()
        .find_map(|key| d.get(*key).and_then(|v| v.as_str()).filter(|u| !u.is_empty())) {
        if u.starts_with("http://") || u.starts_with("https://") {
            it.stream_url = u.to_owned();
        } else if u.starts_with("/api/valor/stream/") {
            if let Some((origin, _)) = it.stream_url.split_once("/api/valor/") {
                it.stream_url = format!("{origin}{u}");
            }
        }
    }
}

/// Background detail fetch for a Valor peer item. Runs on the caller's
/// thread (spawned by PlayServerStream); result returns via DetailReady.
/// Uses the item's detail_path/stream_url origin + saved session token.
fn fetch_remote_detail(
    item: &valor_ui::shell_state::ServerMediaItem,
    token: &str,
) -> Option<serde_json::Value> {
    let detail_path = item.detail_path.as_deref()?;
    // stream_url is absolute (http://host:port/api/valor/stream/...);
    // derive the origin from it so /detail hits the same peer.
    let origin_end = item.stream_url.find("/api/valor/")?;
    let url = format!("{}{}", &item.stream_url[..origin_end], detail_path);
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if !token.is_empty() {
        headers.push(("X-Valor-Token", token));
    }
    http_get_json_headers(&url, &headers).ok()
}

fn http_get_json_headers(url: &str, headers: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    if let Some((base, path)) = url.split_once("/api/valor/").filter(|(base, _)| base.starts_with("http://")) {
        return crate::valor_share::peer_json_request(base, "GET", &format!("/api/valor/{path}"), None, headers);
    }
    let mut cmd = silent_curl();
    cmd.args(["-fsS", "--connect-timeout", "3", "--max-time", "6", "-H", "Accept: application/json"]);
    for (k, v) in headers {
        cmd.args(["-H", &format!("{k}: {v}")]);
    }
    cmd.arg(url);
    let out = cmd.output().map_err(|e| format!("curl failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format_connect_error(&format!("HTTP request failed: {err}")));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("Invalid JSON from server: {e}"))
}

fn filter_lan_only_urls(urls: &[String]) -> Vec<String> {
    let mut preferred = Vec::new();
    let mut fallback_172 = Vec::new();
    for u in urls {
        let host = u
            .strip_prefix("http://")
            .or_else(|| u.strip_prefix("https://"))
            .unwrap_or(u)
            .split(':')
            .next()
            .unwrap_or("");
        if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
            let o = ip.octets();
            if (o[0] == 192 && o[1] == 168) || o[0] == 10 {
                if !preferred.contains(u) {
                    preferred.push(u.clone());
                }
            } else if o[0] == 172 && (16..=31).contains(&o[1])
                && !fallback_172.contains(u)
            {
                fallback_172.push(u.clone());
            }
        }
    }
    if !preferred.is_empty() {
        preferred
    } else {
        fallback_172
    }
}

fn connect_valor_peer(
    srv: &mut valor_core::settings::MediaServerConfig,
    password: &str,
) -> Result<(Vec<valor_ui::shell_state::ServerLibraryItem>, Vec<valor_ui::shell_state::ServerMediaItem>), String> {
    let session = open_peer_session(srv, password)?;
    let catalog = fetch_catalog(srv, &session)?;
    Ok(catalog_items(srv, catalog.items))
}

const PEER_PASSWORD_REQUIRED: &str = "This peer requires a password. Enter the shared folder credentials to connect.";
const PEER_PASSWORD_INVALID: &str = "The peer rejected the username or password. Update your access or leave both fields blank for open folders.";

fn peer_auth_error(err: &str) -> String {
    if err.starts_with("HTTP 401:") || matches!(err,"Password required" | "Invalid username or password") {
        if err.contains("Password required") { PEER_PASSWORD_REQUIRED.into() } else { PEER_PASSWORD_INVALID.into() }
    } else if err.starts_with("HTTP 429:") {
        "Too many attempts. Wait a minute before trying again.".into()
    } else if err.starts_with("HTTP 409:") {
        "Sharing rules changed during sign-in. Please reconnect.".into()
    } else {
        format!("Could not sign in to the Valor peer: {err}")
    }
}

fn open_peer_session(srv: &mut valor_core::settings::MediaServerConfig, password: &str)
    -> Result<lan::Session, String> {
    use base64::Engine;
    use ring::{agreement, rand::SystemRandom};

    let base = srv.base_url.trim_end_matches('/').to_string();
    let hs = http_get_json_headers(&format!("{base}/api/valor/handshake"), &[])?;
    let legacy;
    let info = if hs.get("device_id").is_some() {
        &hs
    } else {
        legacy = http_get_json_headers(&format!("{base}/api/valor/info"), &[])?;
        &legacy
    };
    if let Some(did) = info.get("device_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        if !srv.device_id.is_empty() && srv.device_id != did {
            return Err("Server address changed, waiting for discovery".to_string());
        }
        srv.device_id = did.to_string();
    }
    if srv.name.trim().is_empty() || srv.name == srv.base_url {
        if let Some(n) = info.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            srv.name = n.to_string();
        }
    }

    let key_id = hs
        .get("key_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing key_id from Valor peer handshake".to_string())?;
    let srv_pub_b64 = hs
        .get("server_pubkey")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing server_pubkey from Valor peer handshake".to_string())?;
    let rng = SystemRandom::new();
    let cli_priv = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &rng)
        .map_err(|_| "Failed to generate client X25519 key".to_string())?;
    let cli_pub = cli_priv
        .compute_public_key()
        .map_err(|_| "Failed to compute client public key".to_string())?;
    let cli_pub_b64 = base64::engine::general_purpose::STANDARD.encode(cli_pub.as_ref());

    let shared_key = crate::valor_share::derive_x25519_chacha_key(cli_priv, srv_pub_b64)?;
    let creds = serde_json::json!({
        "username": srv.username,
        "password": password,
    });
    let creds_bytes = serde_json::to_vec(&creds).map_err(|e| e.to_string())?;
    let (nonce, ciphertext) =
        crate::valor_share::aead_seal(&shared_key, key_id.as_bytes(), &creds_bytes)?;

    let auth_body = serde_json::json!({
        "key_id": key_id,
        "client_pubkey": cli_pub_b64,
        "nonce": nonce,
        "ciphertext": ciphertext,
    });
    let auth_resp: serde_json::Value = if base.starts_with("http://") {
        let body = serde_json::to_vec(&auth_body).map_err(|e|e.to_string())?;
        crate::valor_share::peer_json_request(&base,"POST","/api/valor/auth",Some(&body),&[])
            .map_err(|err|peer_auth_error(&err))?
    } else {
        http_post_json_resp(&format!("{base}/api/valor/auth"), &auth_body, &[])
            .ok_or_else(|| "No response from the Valor peer during sign-in. Check the server address.".to_string())?
    };

    let auth_json: serde_json::Value = if auth_resp.get("encrypted").and_then(|v| v.as_bool()) == Some(true) {
        let aad = auth_resp.get("aad").and_then(|v| v.as_str()).unwrap_or("");
        let n = auth_resp.get("nonce").and_then(|v| v.as_str()).unwrap_or("");
        let ct = auth_resp.get("ciphertext").and_then(|v| v.as_str()).unwrap_or("");
        let pt = crate::valor_share::aead_open(&shared_key, aad.as_bytes(), n, ct)?;
        serde_json::from_slice(&pt).map_err(|e| format!("Invalid decrypted auth payload: {e}"))?
    } else {
        auth_resp
    };

    if let Some(err) = auth_json.get("error").and_then(|v| v.as_str()) {
        return Err(peer_auth_error(err));
    }
    let session_token = auth_json
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Valor peer did not return a session token".to_string())?
        .to_string();
    srv.token = session_token.clone();
    Ok(lan::Session {
        key: shared_key, token: session_token, revision: String::new(), created: std::time::Instant::now(),
        supports_feed: hs.get("changes_v1").and_then(|v| v.as_bool()).unwrap_or(false), feed: None,
    })
}

#[derive(serde::Deserialize)]
struct PeerCatalogReply {
    #[serde(default)]
    revision: String,
    #[serde(default)]
    delta: bool,
    #[serde(default)]
    removed: Vec<String>,
    items: Vec<crate::valor_share::ValorRemoteItemDto>,
}

fn fetch_catalog(srv: &valor_core::settings::MediaServerConfig, session: &lan::Session)
    -> Result<PeerCatalogReply, String> {
    let base = srv.base_url.trim_end_matches('/');
    let mut url = format!("{base}/api/valor/items");
    if !session.revision.is_empty() && session.revision.chars().all(|c| c.is_ascii_digit() || c == '-') {
        url.push_str(&format!("?since={}", session.revision));
    }
    let items_resp = http_get_json_headers(
        &url,
        &[
            ("X-Valor-Token", &session.token),
            ("X-Valor-Enc", "chacha20-poly1305"),
            ("X-Valor-Delta", "1"),
            ("X-Valor-Pack", "gzip"),
        ],
    )?;

    if items_resp.get("encrypted").and_then(|v| v.as_bool()) != Some(true) {
        return Err("Server session expired".into());
    }
    let n = items_resp.get("nonce").and_then(|v| v.as_str()).unwrap_or("");
    let ct = items_resp.get("ciphertext").and_then(|v| v.as_str()).unwrap_or("");
    let packed = items_resp.get("packed").and_then(|v| v.as_bool()).unwrap_or(false);
    let aad: &[u8] = if packed { b"valor-items-gzip-v1" } else { b"valor-items-v1" };
    let pt = crate::valor_share::aead_open(&session.key, aad, n, ct)?;
    let pt = if packed {
        crate::valor_share::gunzip_limited(&pt, 128 * 1024 * 1024)
            .ok_or_else(|| "Invalid compressed catalog".to_owned())?
    } else { pt };
    serde_json::from_slice(&pt).map_err(|e| format!("Invalid decrypted catalog: {e}"))
}

fn poll_valor_peer(srv: &mut valor_core::settings::MediaServerConfig, pass: &str, session: &mut Option<lan::Session>)
    -> Result<ServerWorkerMsg, String> {
    if session.as_ref().is_none_or(|s| s.created.elapsed().as_secs() >= 11 * 3600 || s.token != srv.token) {
        *session = Some(open_peer_session(srv, pass)?);
    }
    let current = session.as_mut().unwrap();
    let catalog = match fetch_catalog(srv, current) {
        Err(err) if err == "Server session expired" || err.starts_with("HTTP 401:") => {
            *current = open_peer_session(srv, pass)?;
            fetch_catalog(srv, current)?
        }
        other => other?,
    };
    current.revision = catalog.revision;
    if current.supports_feed && current.feed.is_none() && !current.revision.is_empty() {
        current.feed = crate::valor_share::changes::Feed::connect(
            &srv.base_url, &current.token, &current.revision, lan::viewer());
    }
    let (libs, items) = catalog_items(srv, catalog.items);
    if catalog.delta {
        Ok(ServerWorkerMsg::Delta { server_id: srv.id.clone(), items, removed: catalog.removed })
    } else {
        Ok(ServerWorkerMsg::Connected {
            server: srv.clone(), first_lib_id: libs.first().map(|l| l.id.clone()),
            libs, items, sync_all: true,
        })
    }
}

/// Use the same classification and confirmed matches as the local library.
/// No provider calls or host artwork paths belong in the peer catalog.
fn library_match(item: &valor_core::models::MediaItem, state: &valor_ui::shell_state::ShellState)
    -> Option<crate::valor_share::LibraryMatch>
{
    use valor_core::models::{MediaCategory, PeerMetadata};
    let fp = &item.fingerprint;
    let ov = state.tmdb_overrides.get(fp);
    let known = state.media_telemetry.get(fp).and_then(|t| t.tmdb_id).filter(|id| *id > 0);
    let details = state.tmdb_library_details.get(fp)
        .filter(|d| known.is_none_or(|id| d.tmdb_id == id));
    let series = ov.and_then(|o| o.series_title.as_ref()).or(item.series_id.as_ref());
    if ov.is_none() && details.is_none() && series.is_none() { return None; }
    let category = valor_ui::view_models::classify_media_item_with_overrides(item, &state.tmdb_overrides);
    let series_info = series.filter(|_| category == MediaCategory::Series)
        .and_then(|name| state.tmdb_series_cache.get(&valor_ui::shell_state::ShellState::tmdb_cache_key(name)))
        .filter(|d| known.or_else(|| details.map(|d| d.tmdb_id)).is_none_or(|id| id == d.tmdb_id));
    if ov.is_none() && details.is_none() && series_info.is_none() { return None; }
    let info = details.or(series_info);
    let title = ov.and_then(|o| o.series_title.as_ref().or(o.title.as_ref()))
        .filter(|t| !t.trim().is_empty()).unwrap_or(&item.title).clone();
    let season = ov.and_then(|o| o.season_number).or(item.season_number);
    let episode = ov.and_then(|o| o.episode_number).or(item.episode_number);
    let episode_title = episode.and_then(|e| {
        let key = (season.unwrap_or(1), e);
        let show = series_info.or(details)?;
        show.episode_details.get(&key).map(|ep| &ep.title)
            .filter(|t| !t.is_empty()).or_else(|| show.episode_titles.get(&key)).cloned()
    });
    let details = info.map(|d| crate::valor_share::SharedDetails {
        overview: d.overview.clone(),
        episode_overview: episode.and_then(|e| series_info.unwrap_or(d).episode_details
            .get(&(season.unwrap_or(1), e))).map(|ep| ep.overview.clone()).unwrap_or_default(),
        certification: d.certification.clone(),
        imdb: d.imdb_id.clone(),
        directors: d.directors.clone(),
        cast: d.cast.iter().map(|a| (a.name.clone(), a.role.clone())).collect(),
        genres: d.genres.clone(),
        rating: d.vote_average,
    }).unwrap_or_default();
    Some(crate::valor_share::LibraryMatch {
        details,
        metadata: PeerMetadata {
            category,
            tmdb_id: known.or_else(|| info.map(|d| d.tmdb_id).filter(|id| *id != 0)),
            year: ov.and_then(|o| o.year).or_else(|| info?.release_year.parse().ok()),
        },
        title, series: series.cloned(), season, episode, episode_title,
    })
}

fn catalog_items(srv: &valor_core::settings::MediaServerConfig, raw_items: Vec<crate::valor_share::ValorRemoteItemDto>)
    -> (Vec<valor_ui::shell_state::ServerLibraryItem>, Vec<valor_ui::shell_state::ServerMediaItem>) {
    let base = srv.base_url.trim_end_matches('/');
    let mut items = Vec::with_capacity(raw_items.len());
    let mut lib_names = std::collections::BTreeSet::new();
    for dto in raw_items {
        let lib_name = if dto.rule_label.trim().is_empty() {
            "Shared Media".to_string()
        } else {
            dto.rule_label.clone()
        };
        lib_names.insert(lib_name.clone());
        let stream_url = format!("{base}{}", dto.stream_path);
        let thumb_url = (!dto.thumb_path.is_empty()).then(|| format!("{base}{}", dto.thumb_path));
        let mut item = valor_ui::shell_state::ServerMediaItem {
            id: dto.fingerprint.clone(),
            server_id: srv.id.clone(),
            server_name: srv.name.clone(),
            server_kind: "valor".to_string(),
            lib_id: lib_name.clone(),
            lib_name,
            fingerprint: dto.fingerprint,
            title: dto.title,
            kind: dto.kind,
            source_unavailable: false,
            stream_url,
            thumb_url,
            year: dto.year,
            duration_secs: dto.duration_secs,
            size_bytes: dto.size_bytes,
            width: dto.width,
            height: dto.height,
            video_codec: dto.video_codec,
            audio_codec: dto.audio_codec,
            series_name: dto.series_name,
            season_number: dto.season_number,
            episode_number: dto.episode_number,
            resolutions: Vec::new(),
            file_name: dto.file_name,
            folder: Some(dto.folder),
            tmdb_id: dto.tmdb_id,
            imdb_id: dto.imdb_id,
            media_kind: dto.media_kind,
            is_hdr: dto.is_hdr,
            audio_languages: dto.audio_languages,
            subtitle_languages: dto.subtitle_languages,
            bitrate_kbps: dto.bitrate_kbps,
            container: dto.container,
            episode_title: dto.episode_title,
            season_episode_count: None,
            series_episode_total: None,
            genres: dto.genres,
            tmdb_rating: dto.tmdb_rating,
            quality_ladder: dto.quality_ladder,
            detail_path: dto.detail_path,
        };
        normalize_peer_kind(&mut item);
        items.push(item);
    }

    let libs: Vec<valor_ui::shell_state::ServerLibraryItem> = if lib_names.is_empty() {
        vec![valor_ui::shell_state::ServerLibraryItem {
            id: "Shared Media".to_string(),
            name: "Shared Media".to_string(),
            kind: "mixed".to_string(),
        }]
    } else {
        lib_names
            .into_iter()
            .map(|name| valor_ui::shell_state::ServerLibraryItem {
                id: name.clone(),
                name,
                kind: "mixed".to_string(),
            })
            .collect()
    };

    (libs, items)
}

const VALOR_USER_AGENT: &str = concat!("Valor/", env!("CARGO_PKG_VERSION"));
const JELLYFIN_CLIENT: &str = concat!("MediaBrowser Client=\"Valor\", Device=\"Desktop\", DeviceId=\"valor-desktop\", Version=\"", env!("CARGO_PKG_VERSION"), "\"");

fn jellyfin_response(bytes: &[u8], login: bool) -> Result<serde_json::Value, String> {
    let (body, status) = bytes.split_at(bytes.len().saturating_sub(3));
    match status {
        b"200" => serde_json::from_slice(body)
            .map_err(|_| "Expected Jellyfin JSON. Check the server URL and base path.".into()),
        b"401" if login => Err("Jellyfin rejected the username or password.".into()),
        b"401" => Err("Jellyfin session expired or token invalid. Sign in again.".into()),
        b"403" => Err("Jellyfin denied access. Check account permissions.".into()),
        b"404" => Err("Jellyfin endpoint missing. Check the server URL and base path.".into()),
        b"429" => Err("Jellyfin rate limit reached. Try again later.".into()),
        _ => Err(format!("Jellyfin request failed (HTTP {}).", String::from_utf8_lossy(status))),
    }
}

fn jellyfin_request(url: &str, auth: &str, login: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut cmd = silent_curl();
    cmd.args(["-sS", "--connect-timeout", "6", "--max-time", "20", "-w", "%{http_code}",
              "-H", "Accept: application/json", "-H", &format!("Authorization: {auth}")]);
    if login.is_some() {
        cmd.args(["-H", "Content-Type: application/json", "--data-binary", "@-"]).stdin(Stdio::piped());
    }
    let mut child = cmd.arg(url).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("Could not start curl for Jellyfin: {e}"))?;
    let written = match (&login, child.stdin.take()) {
        (Some(body), Some(mut input)) => input.write_all(body.to_string().as_bytes()),
        _ => Ok(()),
    };
    let out = child.wait_with_output().map_err(|e| format!("Jellyfin request failed: {e}"))?;
    if !out.status.success() {
        return Err(match out.status.code() {
            Some(28) => "Jellyfin request timed out.".into(),
            Some(60) => "Could not verify the Jellyfin TLS certificate.".into(),
            _ => format!("Could not reach Jellyfin (curl {}). Check the server URL.", out.status),
        });
    }
    written.map_err(|_| "Could not send Jellyfin login.".to_string())?;
    jellyfin_response(&out.stdout, login.is_some())
}

fn jellyfin_get(url: &str, token: &str) -> Result<serde_json::Value, String> {
    let auth = format!(r#"{JELLYFIN_CLIENT}, Token="{token}""#);
    jellyfin_request(url, &auth, None)
}

fn connect_and_browse_server(
    mut srv: valor_core::settings::MediaServerConfig,
    password: &str,
    sync_all: bool,
) -> Result<ServerWorkerMsg, String> {
    let base = srv.base_url.trim_end_matches('/').to_string();
    if srv.kind == "valor" {
        let (libs, items) = connect_valor_peer(&mut srv, password)?;
        let first_lib_id = libs.first().map(|l| l.id.clone());
        return Ok(ServerWorkerMsg::Connected {
            server: srv,
            libs,
            first_lib_id,
            items,
            sync_all,
        });
    }
    if srv.kind == "plex" {
        if srv.token.trim().is_empty() {
            return Err("Plex requires an X-Plex-Token.".to_string());
        }
        let sections_url = format!("{base}/library/sections?X-Plex-Token={}", srv.token);
        let res = http_get_json_headers(
            &sections_url,
            &[
                ("X-Plex-Product", "Valor"),
                ("X-Plex-Version", env!("CARGO_PKG_VERSION")),
                ("X-Plex-Client-Identifier", "valor-desktop"),
                ("X-Plex-Device", "Desktop"),
            ],
        )?;
        if res.get("MediaContainer").is_none_or(|v| !v.is_object()) {
            return Err("Invalid Plex library response. Check the server address and access token.".into());
        }
        let dirs = res
            .get("MediaContainer")
            .and_then(|mc| mc.get("Directory"))
            .and_then(|d| d.as_array())
            .cloned()
            .unwrap_or_default();
        let libs: Vec<valor_ui::shell_state::ServerLibraryItem> = dirs
            .iter()
            .filter_map(|d| {
                let id = d.get("key")?.as_str()?.to_string();
                let name = d.get("title")?.as_str()?.to_string();
                let kind = d.get("type").and_then(|t| t.as_str()).unwrap_or("movie").to_string();
                Some(valor_ui::shell_state::ServerLibraryItem { id, name, kind })
            })
            .collect();
        let first_lib_id = libs.first().map(|l| l.id.clone());
        let items = if let Some(ref lib_id) = first_lib_id {
            fetch_server_library_items(&srv, lib_id)?
        } else {
            Vec::new()
        };
        return Ok(ServerWorkerMsg::Connected {
            server: srv,
            libs,
            first_lib_id,
            items,
            sync_all,
        });
    }

    // Jellyfin / Emby
    if srv.token.trim().is_empty() {
        if srv.username.trim().is_empty() {
            return Err("Enter a Jellyfin username or API token.".to_string());
        }
        let auth_url = format!("{base}/Users/AuthenticateByName");
        let auth_res = jellyfin_request(
            &auth_url,
            JELLYFIN_CLIENT,
            Some(serde_json::json!({ "Username": srv.username, "Pw": password })),
        )?;
        srv.token = auth_res
            .get("AccessToken")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Jellyfin did not return AccessToken.".to_string())?
            .to_string();
        if let Some(uid) = auth_res.get("User").and_then(|u| u.get("Id")).and_then(|v| v.as_str()) {
            srv.user_id = uid.to_string();
        }
    }

    if srv.user_id.trim().is_empty() {
        let me_url = format!("{base}/Users/Me");
        if let Ok(me) = jellyfin_get(&me_url, &srv.token) {
            if let Some(uid) = me.get("Id").and_then(|v| v.as_str()) {
                srv.user_id = uid.to_string();
            }
        }
    }

    let views_url = if srv.user_id.is_empty() {
        format!("{base}/Library/MediaFolders")
    } else {
        format!("{base}/Users/{}/Views", srv.user_id)
    };
    let views = jellyfin_get(&views_url, &srv.token)?;
    let arr = views.get("Items").and_then(|v| v.as_array())
        .ok_or_else(|| "Jellyfin response is missing the item list.".to_string())?;
    let libs: Vec<valor_ui::shell_state::ServerLibraryItem> = arr
        .iter()
        .filter_map(|it| {
            let id = it.get("Id")?.as_str()?.to_string();
            let name = it.get("Name")?.as_str()?.to_string();
            let kind = it.get("CollectionType").and_then(|v| v.as_str()).unwrap_or("movies").to_string();
            Some(valor_ui::shell_state::ServerLibraryItem { id, name, kind })
        })
        .collect();
    let first_lib_id = libs.first().map(|l| l.id.clone());
    let items = if let Some(ref lib_id) = first_lib_id {
        fetch_server_library_items(&srv, lib_id)?
    } else {
        Vec::new()
    };
    Ok(ServerWorkerMsg::Connected {
        server: srv,
        libs,
        first_lib_id,
        items,
        sync_all,
    })
}

fn fetch_server_library_items(
    srv: &valor_core::settings::MediaServerConfig,
    lib_id: &str,
) -> Result<Vec<valor_ui::shell_state::ServerMediaItem>, String> {
    let base = srv.base_url.trim_end_matches('/');
    if srv.kind == "valor" {
        let mut cloned = srv.clone();
        let pass = cloned.password.clone();
        let (_, items) = connect_valor_peer(&mut cloned, &pass)?;
        return Ok(items);
    }
    if srv.kind == "plex" {
        let url = format!("{base}/library/sections/{lib_id}/all?X-Plex-Token={}", srv.token);
        let res = http_get_json_headers(
            &url,
            &[
                ("X-Plex-Product", "Valor"),
                ("X-Plex-Version", env!("CARGO_PKG_VERSION")),
                ("X-Plex-Client-Identifier", "valor-desktop"),
            ],
        )?;
        if res.get("MediaContainer").is_none_or(|v| !v.is_object()) {
            return Err("Invalid Plex item list. Check library access and retry.".into());
        }
        let meta = res
            .get("MediaContainer")
            .and_then(|mc| mc.get("Metadata"))
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        let mut items = Vec::new();
        for m in meta {
            let id = m.get("ratingKey").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let title = m.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled").to_string();
            let kind = m.get("type").and_then(|v| v.as_str()).unwrap_or("movie").to_string();
            let year = m.get("year").and_then(|v| v.as_u64()).map(|y| y as u32);
            let duration_secs = m.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0;
            let part_key = m
                .get("Media")
                .and_then(|med| med.as_array())
                .and_then(|arr| arr.first())
                .and_then(|med0| med0.get("Part"))
                .and_then(|p| p.as_array())
                .and_then(|arr| arr.first())
                .and_then(|p0| p0.get("key"))
                .and_then(|k| k.as_str());
            // Nerdy info first (file/metadata), stream resolved after.
            let media0 = m.get("Media").and_then(|med| med.as_array()).and_then(|a| a.first());
            let part0 = media0.and_then(|med0| med0.get("Part")).and_then(|arr| arr.as_array()).and_then(|a| a.first());
            let plex_guid_tmdb = m.get("Guid").and_then(|g| g.as_array()).and_then(|arr| arr.iter().find(|g| {
                g.get("id").and_then(|v| v.as_str()).map(|id| id.starts_with("tmdb://")).unwrap_or(false)
            })).and_then(|g| g.get("id")).and_then(|v| v.as_str())
                .and_then(|id| id.strip_prefix("tmdb://")).and_then(|n| n.parse::<u64>().ok());
            let (plex_file, plex_container, plex_w, plex_h, plex_vc, plex_ac) = {
                let f = part0.and_then(|p0| p0.get("file")).and_then(|v| v.as_str()).map(str::to_string);
                let c = part0.and_then(|p0| p0.get("container")).and_then(|v| v.as_str()).map(str::to_string)
                    .or_else(|| f.as_ref().and_then(|x| x.rsplit('.').next()).filter(|e| e.len() <= 5).map(str::to_string));
                let w = media0.and_then(|med0| med0.get("width")).and_then(|v| v.as_u64()).map(|n| n as u32);
                let h = media0.and_then(|med0| med0.get("height")).and_then(|v| v.as_u64()).map(|n| n as u32);
                let vc = media0.and_then(|med0| med0.get("videoCodec")).and_then(|v| v.as_str()).map(str::to_string);
                let ac = media0.and_then(|med0| med0.get("audioCodec")).and_then(|v| v.as_str()).map(str::to_string);
                (f, c, w, h, vc, ac)
            };
            if let Some(pk) = part_key {
                let stream_url = format!("{base}{pk}?X-Plex-Token={}", srv.token);
                items.push(valor_ui::shell_state::ServerMediaItem {
                    id: id.clone(),
                    server_id: srv.id.clone(),
                    server_name: srv.name.clone(),
                    server_kind: srv.kind.clone(),
                    lib_id: lib_id.to_string(),
                    lib_name: String::new(),
                    fingerprint: format!("plex:{}:{}", srv.id, id),
                    title,
                    kind: kind.clone(),
                    source_unavailable: false,
                    stream_url,
                    thumb_url: None,
                    year,
                    duration_secs,
                    size_bytes: 0,
                    width: plex_w,
                    height: plex_h,
                    video_codec: plex_vc,
                    audio_codec: plex_ac,
                    series_name: m.get("grandparentTitle").and_then(|v| v.as_str()).map(str::to_string),
                    season_number: m.get("parentIndex").and_then(|v| v.as_u64()).map(|n| n as u32),
                    episode_number: m.get("index").and_then(|v| v.as_u64()).map(|n| n as u32),
                    resolutions: Vec::new(),
            file_name: plex_file.clone(),
            folder: plex_file.as_ref().map(|f| f.rsplit(['/', '\\']).nth(1).unwrap_or("").to_string()),
            tmdb_id: plex_guid_tmdb,
            imdb_id: None,
            media_kind: Some(kind),
            is_hdr: None,
            audio_languages: Vec::new(),
            subtitle_languages: Vec::new(),
            bitrate_kbps: media0.and_then(|med0| med0.get("bitrate")).and_then(|v| v.as_u64()),
            container: plex_container,
            episode_title: None,
            season_episode_count: None,
            series_episode_total: None,
            genres: Vec::new(),
            tmdb_rating: None,
            quality_ladder: Vec::new(),
            detail_path: None,
                });
            }
        }
        return Ok(items);
    }

    // Jellyfin / Emby
    let items_url = if srv.user_id.is_empty() {
        format!(
            "{base}/Items?ParentId={lib_id}&IncludeItemTypes=Movie,Episode,Video&Recursive=true&Fields=MediaSources,RunTimeTicks,ProductionYear,ProviderIds&Limit=300"
        )
    } else {
        format!(
            "{base}/Users/{}/Items?ParentId={lib_id}&IncludeItemTypes=Movie,Episode,Video&Recursive=true&Fields=MediaSources,RunTimeTicks,ProductionYear,ProviderIds&Limit=300",
            srv.user_id
        )
    };
    let res = jellyfin_get(&items_url, &srv.token)?;
    let arr = res.get("Items").and_then(|v| v.as_array())
        .ok_or_else(|| "Jellyfin response is missing the item list.".to_string())?;
    let mut out = Vec::new();
    for it in arr {
        let Some(id) = it.get("Id").and_then(|v| v.as_str()).map(|s| s.to_string()) else {
            continue;
        };
        let series_name = it.get("SeriesName").and_then(|v| v.as_str());
        let raw_name = it.get("Name").and_then(|v| v.as_str()).unwrap_or("Untitled");
        let title = if let Some(sn) = series_name {
            let s = it.get("ParentIndexNumber").and_then(|v| v.as_u64()).unwrap_or(0);
            let e = it.get("IndexNumber").and_then(|v| v.as_u64()).unwrap_or(0);
            if s > 0 && e > 0 {
                format!("{sn} S{s:02}E{e:02} - {raw_name}")
            } else {
                format!("{sn} - {raw_name}")
            }
        } else {
            raw_name.to_string()
        };
        let kind = it.get("Type").and_then(|v| v.as_str()).unwrap_or("Movie").to_string();
        let year = it.get("ProductionYear").and_then(|v| v.as_u64()).map(|y| y as u32);
        let ticks = it.get("RunTimeTicks").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let duration_secs = ticks / 10_000_000.0;
        let source_id = it
            .get("MediaSources")
            .and_then(|ms| ms.as_array())
            .and_then(|arr| arr.first())
            .and_then(|ms0| ms0.get("Id"))
            .and_then(|v| v.as_str())
            .unwrap_or(&id);
        let stream_url = format!(
            "{base}/Videos/{id}/stream?static=true&MediaSourceId={source_id}&api_key={}",
            srv.token
        );
        // Nerdy info first (file/metadata), stream resolved above stays cached.
        let jf_src = it.get("MediaSources").and_then(|ms| ms.as_array()).and_then(|a| a.first());
        let jf_file = jf_src.and_then(|src| src.get("Path")).and_then(|v| v.as_str()).map(str::to_string);
        let jf_container = jf_src.and_then(|src| src.get("Container")).and_then(|v| v.as_str()).map(str::to_string);
        let jf_vstream = jf_src.and_then(|src| src.get("MediaStreams")).and_then(|v| v.as_array())
            .and_then(|arr| arr.iter().find(|st| st.get("Type").and_then(|v| v.as_str()) == Some("Video")));
        let jf_w = jf_vstream.and_then(|st| st.get("Width")).and_then(|v| v.as_u64()).map(|n| n as u32);
        let jf_h = jf_vstream.and_then(|st| st.get("Height")).and_then(|v| v.as_u64()).map(|n| n as u32);
        let jf_vc = jf_vstream.and_then(|st| st.get("Codec")).and_then(|v| v.as_str()).map(str::to_string);
        let jf_ac = jf_src.and_then(|src| src.get("MediaStreams")).and_then(|v| v.as_array())
            .and_then(|arr| arr.iter().find(|st| st.get("Type").and_then(|v| v.as_str()) == Some("Audio")))
            .and_then(|st| st.get("Codec")).and_then(|v| v.as_str()).map(str::to_string);
        let jf_tmdb = it.get("ProviderIds").and_then(|p| p.get("Tmdb")).and_then(|v| v.as_str())
            .and_then(|v| v.parse::<u64>().ok());
        let jf_imdb = it.get("ProviderIds").and_then(|p| p.get("Imdb")).and_then(|v| v.as_str()).map(str::to_string);
        let jf_bitrate = jf_src.and_then(|src| src.get("Bitrate")).and_then(|v| v.as_u64())
            .map(|b| b / 1000);
        let s_num = it.get("ParentIndexNumber").and_then(|v| v.as_u64()).map(|n| n as u32);
        let e_num = it.get("IndexNumber").and_then(|v| v.as_u64()).map(|n| n as u32);
        out.push(valor_ui::shell_state::ServerMediaItem {
            id: id.clone(),
            server_id: srv.id.clone(),
            server_name: srv.name.clone(),
            server_kind: srv.kind.clone(),
            lib_id: lib_id.to_string(),
            lib_name: String::new(),
            fingerprint: format!("jellyfin:{}:{}", srv.id, id),
            title,
            kind: kind.clone(),
            source_unavailable: false,
            stream_url,
            thumb_url: None,
            year,
            duration_secs,
            size_bytes: 0,
            width: jf_w,
            height: jf_h,
            video_codec: jf_vc,
            audio_codec: jf_ac,
            series_name: series_name.map(str::to_string),
            season_number: s_num,
            episode_number: e_num,
            resolutions: Vec::new(),
            file_name: jf_file.clone(),
            folder: jf_file.as_ref().map(|f| f.rsplit(['/', '\\']).nth(1).unwrap_or("").to_string()),
            tmdb_id: jf_tmdb,
            imdb_id: jf_imdb,
            media_kind: Some(kind),
            is_hdr: None,
            audio_languages: Vec::new(),
            subtitle_languages: Vec::new(),
            bitrate_kbps: jf_bitrate,
            container: jf_container,
            episode_title: None,
            season_episode_count: None,
            series_episode_total: None,
            genres: Vec::new(),
            tmdb_rating: None,
            quality_ladder: Vec::new(),
            detail_path: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tmdb_metadata_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn series_id_loads_credits_and_local_seasons_before_extras() {
        let seasons: Vec<_> = (1..=16)
            .map(|n| json!({"season_number": n, "episode_count": 10}))
            .collect();
        let mut local = vec![16; 20];
        local.push(15);
        let info = fetch_tmdb_series_info("fixture", "File", Some(42), || panic!("known series"), &local, |_, url| {
            if url.contains("/tv/42?") {
                return Some(json!({
                    "id":42, "name":"Example", "first_air_date":"2010-01-01",
                    "overview":"Synopsis", "number_of_seasons":16, "number_of_episodes":160,
                    "seasons": seasons, "credits":{"cast":[{"name":"Lead","character":"Hero"}]},
                    "next_episode_to_air":{"season_number":16,"episode_number":2,"name":"Next","air_date":"2030-01-01"}
                }));
            }
            if url.contains("/season/") {
                return Some(json!({"episodes":[{
                    "episode_number":1,"name":"Start","overview":"Episode story","runtime":45,
                    "crew":[{"job":"Director","name":"Director A"}]
                }]}));
            }
            assert!(url.contains("/images?"));
            None
        }, |partial| assert_eq!(partial.overview, "Synopsis")).unwrap();
        assert_eq!(info.release_year, "2010");
        assert_eq!(info.total_episodes, 160);
        assert_eq!(info.season_episode_counts.len(), 16);
        assert_eq!(info.cast[0].name, "Lead");
        assert_eq!(info.directors, ["Director A"]);
        assert_eq!(info.episode_details.len(), 12);
        assert_eq!(info.episode_details[&(16, 1)].overview, "Episode story");
        assert_eq!(info.episode_details[&(15, 1)].runtime_mins, Some(45));
        assert_eq!(info.next_episode_to_air.unwrap().episode, 2);
    }

    #[test]
    fn movie_details_and_bearer_prefix() {
        let mut info = valor_ui::shell_state::TmdbSeriesInfo::default();
        parse_tmdb_details(&mut info, &json!({
            "title":"Film", "release_date":"2020-01-02",
            "production_countries":[{"iso_3166_1":"IN"}],
            "release_dates":{"results":[{"iso_3166_1":"US","release_dates":[{"certification":"PG"}]}]},
            "credits":{"crew":[{"job":"Director","name":"A"}],"cast":[{"name":"Actor","profile_path":"/portrait.jpg"}]}
        }), "movie");
        assert_eq!(info.regions, ["IN"]);
        assert_eq!(info.certification, "PG");
        assert_eq!(info.name, "Film");
        assert_eq!(info.release_year, "2020");
        assert_eq!(info.directors, ["A"]);
        assert_eq!(info.cast[0].profile_url.as_deref(), Some("/portrait.jpg"));
        assert!(info.cast[0].photo_path.is_none());
        assert_eq!(load_tmdb_token(" Bearer a.b.c "), "a.b.c");
    }

    #[test]
    fn canonical_resume_key_matches_different_urls_and_ignores_generic_names() {
        // Two different filenames/releases for the same episode must produce the same canonical key.
        let key_a = ValorShellApp::format_canonical_key(None, "Show.Name", Some(1), Some(16));
        let key_b = ValorShellApp::format_canonical_key(None, "show name", Some(1), Some(16));
        assert_eq!(key_a.as_deref(), Some("title:show name:s1e16"));
        assert_eq!(key_a, key_b);
        // When a TMDB ID is known, it takes precedence over title text across mirrors.
        let tmdb_a = ValorShellApp::format_canonical_key(Some(999), "Show Alt Title", Some(1), Some(16));
        let tmdb_b = ValorShellApp::format_canonical_key(Some(999), "Show Name", Some(1), Some(16));
        assert_eq!(tmdb_a.as_deref(), Some("tmdb:999:s1e16"));
        assert_eq!(tmdb_a, tmdb_b);
        // Opaque hex hashes and generic stream names must never collide on resume state.
        assert!(ValorShellApp::format_canonical_key(None, "stream", None, None).is_none());
        assert!(ValorShellApp::format_canonical_key(None, "index", None, None).is_none());
        assert!(ValorShellApp::format_canonical_key(None, "3d65a1bc66d96ea694107ac2edbf047d", None, None).is_none());
        assert!(ValorShellApp::format_canonical_key(None, "123456", None, None).is_none());
    }
}

#[test]
fn manual_network_results_require_a_successful_library_response() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    for (sync_all, status, body, success) in [
        (false, "200 OK", r#"{"MediaContainer":{"Directory":[]}}"#, true),
        (true, "200 OK", r#"{"MediaContainer":{"Directory":[]}}"#, true),
        (true, "401 Unauthorized", r#"{"error":"denied"}"#, false),
        (false, "200 OK", r#"{"error":"bad server"}"#, false),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let srv = valor_core::settings::MediaServerConfig {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            kind: "plex".into(),
            token: "test".into(),
            ..Default::default()
        };
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let n = socket.read(&mut request).unwrap();
            assert!(request[..n].starts_with(b"GET /library/sections?"));
            write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let result = connect_and_browse_server(srv, "", sync_all);
        assert_eq!(result.is_ok(), success, "{status} {body}");
        worker.join().unwrap();
    }
}

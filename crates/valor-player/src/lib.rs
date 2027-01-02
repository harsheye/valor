
pub const MAX_VOLUME: f64 = 200.0;

pub mod audio_graph;
mod auto_quality;
mod remote;
mod range_plan;
mod transfer;
mod ytdlp;
pub use transfer::{RangeStats, TransferStats};
pub mod disk_cache;
pub mod downloader_test;
pub mod download;
pub mod preview;
pub mod queue;
pub mod service;
pub use preview::{HeroPreviewService, PreviewBridge};
pub use service::{
    clean_remote_media_title, clean_title_from_filename, display_name_from_url,
    is_generic_or_opaque_remote_title, parse_content_disposition, resolve_snapshot_title,
    PlayerService,
};

use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackState {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Seeking,
    Buffering,
    Ending,
    Countdown,
    Finished,
    Error,
}

#[derive(Debug, Clone, Copy)]
pub enum VideoTransition {
    Seeking(std::time::Instant),
    AwaitingFrame(std::time::Instant),
    Presented(std::time::Instant),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub token: u64,
    pub state: PlaybackState,
    pub path: Option<PathBuf>,
    pub title: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub audio_peak: f32,
    pub speed: f64,
    pub queue: Vec<PlayerQueueEntry>,
    pub queue_index: usize,
    pub shuffle: bool,
    pub repeat: queue::RepeatMode,
    pub tracks: Vec<PlayerTrack>,
    pub chapters: Vec<PlayerChapter>,
    pub zoom_to_fill: bool,
    pub is_hdr: bool,
    pub hdr_boost: bool,
    pub is_10bit: bool,
    pub is_dolby_vision: bool,
    pub pixel_format: Option<String>,
    pub hwdec_current: Option<String>,
    pub video_codec: Option<String>,
    pub video_width: i64,
    pub video_height: i64,
    pub video_fps: f64,
    #[serde(skip)]
    pub diagnostics: Option<PlaybackDiagnostics>,
    pub file_size_bytes: u64,
    pub audio_devices: Vec<PlayerAudioDevice>,
    pub audio_device: String,
    pub start_offset_secs: f64,
    pub server_started_stream: bool,
    #[serde(default)]
    pub seek_blocked: bool,
    #[serde(default)]
    pub buffered_seek: Option<(f64, f64)>,
    #[serde(default)]
    pub sequential_only: bool,
    #[serde(default)]
    pub disk_ranges: Vec<(f64, f64)>,
    #[serde(skip)]
    pub zip_byte_position: Option<u64>,
    #[serde(skip)]
    pub range_stats: Option<RangeStats>,
    #[serde(skip)]
    pub zip_connections: Option<(usize, usize)>,
    #[serde(default)]
    pub ram_ranges: Vec<(f64, f64)>,
    #[serde(skip)]
    pub queued_range: Option<(f64, f64)>,
    #[serde(skip)]
    pub cache_pause: Option<(std::time::Instant, Option<u8>)>,
    pub measured_bw_kbps: u32,
    #[serde(default)]
    pub transfer: Option<TransferStats>,
    #[serde(default)]
    pub remote_starving: bool,
    pub active_quality: String,
    pub auto_quality_height: u32,
    pub error_message: Option<String>,
    pub retry_count: u8,
    pub retry_in_progress: bool,
    pub next_retry_at_ms: u64,
    pub seek_in_progress: bool,
    #[serde(skip)]
    pub video_transition: Option<VideoTransition>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlaybackDiagnostics {
    pub dropped: Option<i64>,
    pub video_bps: Option<f64>,
    pub audio_bps: Option<f64>,
    pub cache_secs: Option<f64>,
}

impl PlayerSnapshot {
    pub fn playable_landing(&self, target: f64) -> bool {
        !self.remote_starving && !self.seek_blocked && self.seek_target(target) == target
            && self.ram_ranges.iter().any(|&(a, b)| a <= target && b >= target + 1.)
    }

    pub fn effective_seek_window(&self) -> Option<(f64, f64)> {
        if let Some(window) = self.buffered_seek {
            return Some(window);
        }
        if !self.seek_blocked {
            return None;
        }
        let pos = self.position_secs;
        let mut best: Option<(f64, f64)> = None;
        for &(start, end) in self.ram_ranges.iter().chain(self.disk_ranges.iter()) {
            if end > start && pos >= start - 1.0 && pos <= end + 1.0 {
                best = Some(match best {
                    Some((a, b)) => (a.min(start), b.max(end)),
                    None => (start, end),
                });
            }
        }
        best
    }

    pub fn seek_target(&self, seconds: f64) -> f64 {
        self.effective_seek_window()
            .map_or(seconds, |(start, end)| seconds.clamp(start, end))
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    #[test]
    fn effective_seek_window_uses_cached_ranges_when_seek_blocked() {
        let mut snap = PlayerSnapshot {
            seek_blocked: true,
            position_secs: 200.0,
            disk_ranges: vec![(190.0, 320.0), (500.0, 600.0)],
            ..Default::default()
        };
        assert_eq!(snap.effective_seek_window(), Some((190.0, 320.0)));
        assert_eq!(snap.seek_target(250.0), 250.0);
        assert_eq!(snap.seek_target(400.0), 320.0);
        assert_eq!(snap.seek_target(10.0), 190.0);
        snap.position_secs = 400.0;
        assert_eq!(snap.effective_seek_window(), None);
        snap.seek_blocked = false;
        assert_eq!(snap.effective_seek_window(), None);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlayerAudioDevice {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerChapter {
    pub title: String,
    pub start_secs: f64,
}

pub fn is_network_source(path: &std::path::Path) -> bool {
    let lower = path.to_string_lossy().trim_start().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("rtmp://")
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerTrack {
    pub id: i64,
    pub kind: String,
    pub title: Option<String>,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<String>,
    pub selected: bool,
    pub is_default: bool,
    pub external: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerQueueEntry {
    pub path: PathBuf,
    pub title: String,
    pub duration_secs: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpenOrigin {
    pub collection_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum PlayerCommand {
    Open {
        paths: Vec<PathBuf>,
        start_index: usize,
        start_position_secs: f64,
        origin: OpenOrigin,
        server_started: bool,
    },
    Play {
        token: u64,
    },
    Pause {
        token: u64,
    },
    Toggle {
        token: u64,
    },
    Stop {
        token: u64,
    },
    Next {
        token: u64,
    },
    Prev {
        token: u64,
    },
    JumpTo {
        token: u64,
        index: usize,
    },
    Seek {
        token: u64,
        seconds: f64,
        exact: bool,
    },
    SeekRel {
        token: u64,
        seconds: f64,
    },
    Skip {
        token: u64,
        seconds: f64,
        exact: bool,
    },
    SkipRel {
        token: u64,
        seconds: f64,
    },
    FrameStep {
        token: u64,
    },
    FrameBack {
        token: u64,
    },
    SetSpeed {
        token: u64,
        speed: f64,
    },
    SetVolume {
        token: u64,
        volume: f64,
    },
    SetMute {
        token: u64,
        muted: bool,
    },
    SelectTrack {
        token: u64,
        id: i64,
        kind: String,
    },
    DisableSubtitles {
        token: u64,
    },
    LoadSubtitle {
        token: u64,
        path: PathBuf,
    },
    SetBoostTier {
        token: u64,
        tier: u8,
    },
    SetAudioOnly {
        token: u64,
        enabled: bool,
    },
    JumpToQueue {
        token: u64,
        index: usize,
    },
    Enqueue {
        token: u64,
        paths: Vec<PathBuf>,
    },
    UndoEnqueue {
        token: u64,
        start: usize,
        paths: Vec<PathBuf>,
    },
    ClearQueue {
        token: u64,
    },
    RemoveQueueItem {
        token: u64,
        index: usize,
    },
    MoveQueueItem {
        token: u64,
        from: usize,
        to: usize,
    },
    SetShuffle {
        token: u64,
        enabled: bool,
    },
    SetRepeat {
        token: u64,
        mode: queue::RepeatMode,
    },
    SetZoomToFill {
        token: u64,
        enabled: bool,
    },
    SetHdrBoost {
        token: u64,
        enabled: bool,
    },
    SetPictureControls {
        token: u64,
        enabled: bool,
        lighting: i32,
        shadows: i32,
        contrast: i32,
        sharpness: i32,
        vibrance: i32,
        hue: i32,
        deband: bool,
        hdr_boost: i32,
    },
    SetAudioDelay {
        token: u64,
        secs: f64,
    },
    SetSubDelay {
        token: u64,
        secs: f64,
    },
    SetAudioBoostPreset {
        token: u64,
        preset: String,
    },
    SetSubtitleAppearance {
        token: u64,
        scale: f64,
        pos: i64,
        color: String,
        bold: bool,
        box_bg: bool,
    },
    SetViewingOptions {
        token: u64,
        aspect: String,
        zoom: f64,
        panscan: f64,
        rotate: i64,
        hflip: bool,
        vflip: bool,
        ab_a: Option<f64>,
        ab_b: Option<f64>,
    },
    SetEqualizer {
        token: u64,
        bands_db: [f32; 10],
    },
    SetAudioEffects {
        token: u64,
        effects: valor_core::settings::AudioEffectsSettings,
    },
    SetVideoEffects {
        token: u64,
        effects: valor_core::settings::VideoEffectsSettings,
    },
    SetPlayDirection {
        token: u64,
        backward: bool,
    },
    SetHdrToneMapping {
        token: u64,
        enabled: bool,
        strength: u8,
    },
    SetCrop {
        token: u64,
        crop: String,
    },
    SetAudioDownmix {
        token: u64,
        mode: String,
    },
    SetKeepAspect {
        token: u64,
        keep: bool,
    },
    SetSubMarginY {
        token: u64,
        margin_y: i64,
    },
    SetAudioDevice {
        token: u64,
        device: String,
    },
    SetTrackPreferences {
        default_audio_lang: String,
        default_sub_lang: String,
        subtitles_enabled: bool,
        audio_device: String,
    },
    Retry {
        token: u64,
    },
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    StateChanged {
        token: u64,
        state: PlaybackState,
    },
    ItemChanged {
        token: u64,
        path: PathBuf,
        title: String,
    },
    Position {
        token: u64,
        position_secs: f64,
        duration_secs: f64,
    },
    EndOfItem {
        token: u64,
        path: PathBuf,
        position_secs: f64,
        duration_secs: f64,
    },
    EndOfQueue {
        token: u64,
    },
    LoadFailed {
        token: u64,
        path: PathBuf,
        reason: String,
        recoverable: bool,
    },
    PropertyUnsupported {
        token: u64,
        name: String,
    },
    Toast(String),
    Fatal(String),
    ShutdownComplete,
}

pub type SharedSnapshot = Arc<parking_lot::RwLock<PlayerSnapshot>>;
pub mod remote_zip;

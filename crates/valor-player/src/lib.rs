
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

/// Render feedback for a buffered skip or a prepared decoder handoff.
/// Kept separate from the optimistic position reported to the timeline.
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
    /// Live decoded audio peak (0.0-1.0) from the per-frame audio meter.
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
    /// Media-time offset of this stream's own time 0. Non-zero only for
    /// transcoded sessions that began mid-file server-side (Valor Share
    /// `?t=` / HLS segment cache). Snapshot positions are always media
    /// times (offset + mpv time-pos); duration likewise.
    pub start_offset_secs: f64,
    /// True when the active path is a server-transcoded (unseekable pipe /
    /// HLS-start) stream. Seeks beyond retained decoder packets reopen
    /// the server URL at the target media time.
    pub server_started_stream: bool,
    /// Network input is opening or only permits sequential reads.
    #[serde(default)]
    pub seek_blocked: bool,
    /// Sequential inputs can seek only within packets retained by mpv.
    #[serde(default)]
    pub buffered_seek: Option<(f64, f64)>,
    /// True when the active remote HTTP stream has no byte-range support
    /// and must download sequentially from byte 0 on a cold open.
    #[serde(default)]
    pub sequential_only: bool,
    /// Display only. Disk times are estimated from byte offsets.
    #[serde(default)]
    pub disk_ranges: Vec<(f64, f64)>,
    /// Approximate ZIP playhead in entry bytes, excluding queued packets.
    #[serde(skip)]
    pub zip_byte_position: Option<u64>,
    #[serde(skip)]
    pub range_stats: Option<RangeStats>,
    /// Active upstream range requests and the concurrency ceiling.
    #[serde(skip)]
    pub zip_connections: Option<(usize, usize)>,
    #[serde(default)]
    pub ram_ranges: Vec<(f64, f64)>,
    /// Forward packets for the timeline only. They may lack a seekable keyframe.
    #[serde(skip)]
    pub queued_range: Option<(f64, f64)>,
    /// Start and measured progress of the current decoder cache pause.
    #[serde(skip)]
    pub cache_pause: Option<(std::time::Instant, Option<u8>)>,
    /// Bandwidth estimate for `auto` quality (kbps); 0 = unknown.
    pub measured_bw_kbps: u32,
    #[serde(default)]
    pub transfer: Option<TransferStats>,
    #[serde(default)]
    pub remote_starving: bool,
    /// Desired stream quality token parsed from the active Valor Share
    /// stream URL (`auto`, `1080p`, `720p`, `480p`, `360p`, `original`).
    /// Empty for local files. The Netflix player defaults remote streams
    /// to `auto` and the player core re-evaluates the ladder as measured
    /// throughput changes.
    pub active_quality: String,
    /// Concrete height the server is expected to deliver right now for
    /// Auto mode (0 = unknown / original). Manual modes mirror their token.
    pub auto_quality_height: u32,
    /// Human-friendly text for the last load/playback failure (set when
    /// `state == Error`). Raw mpv codes (e.g. "mpv error -13") are folded
    /// into detail text by `service::friendly_load_error`, never shown raw.
    pub error_message: Option<String>,
    /// Automatic recovery attempts made for the current path (0 = none).
    pub retry_count: u8,
    /// True while an automatic retry is pending/in flight. UIs show
    /// "Retrying…" instead of a dead error card during this window.
    pub retry_in_progress: bool,
    /// Next automatic retry instant (epoch millis); 0 = no retry scheduled.
    pub next_retry_at_ms: u64,
    /// Keep the playhead at the requested destination while mpv seeks.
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
    /// Only demuxed packet timestamps can confirm a playable seek destination.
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
        // Even while random seeking is blocked (e.g. sequential stream or
        // warm cache awaiting server handshake), allow seeking within any
        // cached RAM or disk span covering the current playhead.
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

/// True when a playback path is a network stream (http/https/rtsp/rtmp)
/// rather than a local file. This is the single "is this remote?" test
/// shared by the player core (cache profiles, file checks) and every
/// player UI (quality selector only makes sense for streams).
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
        /// True when the URL/path already begins at `start_position_secs`
        /// server-side (Valor Share `?t=` transcoded start): mpv must NOT
        /// seek on FileLoaded, and snapshot times carry this offset.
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
    /// Jump to a target while retaining the visible frame. Scrubbing uses Seek.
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
        /// mpv track-list id (unique across kinds within one file).
        id: i64,
        /// Track kind the user picked ("audio"/"sub"), carried explicitly
        /// instead of being re-derived from the snapshot's track list.
        /// The snapshot list is refreshed asynchronously, so a click can
        /// race a stale/empty list (new load, reload, quality restart);
        /// deriving the kind from it then silently no-ops or, on id
        /// collisions, flips the wrong track — the reported "changing
        /// subtitles changes audio (and vice versa)" bug. Empty means
        /// legacy callers that only know the id.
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
    /// Retry the current item after a load/playback failure. Resets the
    /// automatic-retry budget so a manual retry gets a fresh set of tries.
    /// `token` may be 0 to apply regardless of the active token.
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

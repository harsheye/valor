
pub mod audio_graph;
pub mod queue;
pub mod service;
pub use service::PlayerService;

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
    pub file_size_bytes: u64,
    pub audio_devices: Vec<PlayerAudioDevice>,
    pub audio_device: String,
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

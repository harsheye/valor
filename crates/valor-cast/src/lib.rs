
pub mod color;
pub mod cpu;
pub mod discovery;
pub mod manager;
pub mod probe;
pub mod protocols;
pub mod server;
pub mod torrent;
pub mod transcode;

pub use discovery::{discover_lan_devices, local_ipv4_for_lan, manual_device, CastDevice, CastProtocol};
pub use manager::CastManager;
pub use probe::{find_binary, probe_media, SourceProbe};
pub use transcode::{plan_cast_route, probe_available_encoders, AvailableEncoders, CastPlan};
pub use transcode::HlsTranscodeSession;
pub use torrent::{
    classify_source, extract_magnet_display_name, parse_proxy_route, PlaySourceKind,
    TorrentCollection, TorrentEntry, TorrentEntryKind, TorrentProgress, TorrentStreamer,
};

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CastPrepStage {
    #[default]
    Idle,
    Discovering,
    Probing,
    Transcoding,
    Connecting,
    Playing,
    Paused,
    Buffering,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CastRouteMode {
    #[default]
    DirectPlay,
    RemuxAudio,
    HlsTranscode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastTrackInfo {
    pub index: usize,
    pub kind: String,
    pub language: String,
    pub title: String,
    pub codec: String,
    pub is_image: bool,
    pub external_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CastSnapshot {
    pub scanning: bool,
    pub stage: CastPrepStage,
    pub device: Option<CastDevice>,
    pub media_path: Option<PathBuf>,
    pub media_title: String,
    pub stream_url: Option<String>,
    pub route_mode: CastRouteMode,
    pub encoder_label: String,
    pub transcode_percent: f32,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub loop_enabled: bool,
    pub audio_tracks: Vec<CastTrackInfo>,
    pub subtitle_tracks: Vec<CastTrackInfo>,
    pub selected_audio: usize,
    pub selected_subtitle: Option<usize>,
    pub burned_subtitles: bool,
    pub notice: Option<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub source_codec: String,
    #[serde(default)]
    pub source_is_hdr: bool,
    #[serde(default)]
    pub output_height: u32,
    #[serde(default)]
    pub output_codec: String,
    #[serde(default)]
    pub output_is_hdr: bool,
    #[serde(default)]
    pub output_bitrate_mbps: u32,
    #[serde(default)]
    pub tone_mapped_sdr: bool,
}
pub mod http_gzip;

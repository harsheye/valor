use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SettingsError {
    #[error("Could not determine system config directory")]
    NoConfigDir,
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML serialization/deserialization error: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("TOML write error: {0}")]
    TomlSer(#[from] toml::ser::Error),
}

fn default_skip_secs() -> u32 {
    10
}

fn default_interface_brightness() -> u8 {
    100
}

fn default_text_scale_pct() -> u8 {
    100
}

fn default_reduce_motion_mode() -> String {
    "system".to_string()
}

fn default_audio_device() -> String {
    "auto".to_string()
}

fn default_display_output() -> String {
    "hdr_to_sdr".to_string()
}

fn default_subtitle_font() -> String {
    "Inter".to_string()
}

fn default_vlc_gap() -> u8 { 16 }

fn default_vlc_appearance() -> String {
    "dark".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoEffectsSettings {
    pub deband_range: f32,
    pub film_grain: f32,
    pub crop_top: i32,
    pub crop_bottom: i32,
    pub crop_left: i32,
    pub crop_right: i32,
    pub negate_colors: bool,
    pub posterize: bool,
    pub cartoon: bool,
    pub sepia_intensity: f32,
    pub color_extract: bool,
    pub color_extract_rgb: [u8; 3],
    pub color_threshold: f32,
}

impl Default for VideoEffectsSettings {
    fn default() -> Self {
        Self {
            deband_range: 16.0,
            film_grain: 0.0,
            crop_top: 0,
            crop_bottom: 0,
            crop_left: 0,
            crop_right: 0,
            negate_colors: false,
            posterize: false,
            cartoon: false,
            sepia_intensity: 0.0,
            color_extract: false,
            color_extract_rgb: [255, 0, 0],
            color_threshold: 0.25,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackAudio {
    pub normalize: bool,
    pub target_db: f32,
    pub night: bool,
    pub replay_gain: u8,
    pub replay_preamp: f32,
    pub equalizer: bool,
    pub two_pass: bool,
    pub surround: bool,
    pub dolby_mode: u8,
    pub pitch: f32,
    pub chorus: bool,
    pub karaoke: bool,
    pub resampling: u8,
    pub passthrough: bool,
}

impl Default for PlaybackAudio {
    fn default() -> Self {
        Self {
            normalize: false, target_db: -18., night: false, replay_gain: 0,
            replay_preamp: 0., equalizer: true, two_pass: false, surround: false,
            dolby_mode: 0,
            pitch: 0., chorus: false, karaoke: false, resampling: 0, passthrough: false,
        }
    }
}

impl PlaybackAudio {
    pub fn validated(mut self) -> Self {
        let finite = |value: f32, low, high, fallback| {
            if value.is_finite() { value.clamp(low, high) } else { fallback }
        };
        self.target_db = finite(self.target_db, -40., -6., -18.);
        self.pitch = finite(self.pitch, -12., 12., 0.);
        self.replay_preamp = finite(self.replay_preamp, -15., 15., 0.);
        if self.replay_gain > 2 { self.replay_gain = 0; }
        if self.resampling > 2 { self.resampling = 0; }
        if self.dolby_mode > 2 { self.dolby_mode = 0; }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioEffectsSettings {
    pub playback: PlaybackAudio,
    pub preamp_db: f32,
    pub compressor_enabled: bool,
    pub compressor_rms: bool,
    pub compressor_attack_ms: f32,
    pub compressor_release_ms: f32,
    pub compressor_threshold_db: f32,
    pub compressor_ratio: f32,
    pub compressor_knee_db: f32,
    pub compressor_makeup_db: f32,
    pub spatializer_enabled: bool,
    pub spatializer_size: f32,
    pub spatializer_width: f32,
    pub spatializer_wet: f32,
    pub spatializer_dry: f32,
    pub spatializer_damp: f32,
    pub widener_enabled: bool,
    pub widener_delay_ms: f32,
    pub widener_feedback: f32,
    pub widener_crossfeed: f32,
    pub widener_drymix: f32,
}

impl Default for AudioEffectsSettings {
    fn default() -> Self {
        Self {
            playback: PlaybackAudio::default(),
            preamp_db: 0.0,
            compressor_enabled: false,
            compressor_rms: true,
            compressor_attack_ms: 20.0,
            compressor_release_ms: 250.0,
            compressor_threshold_db: -18.0,
            compressor_ratio: 2.0,
            compressor_knee_db: 2.8,
            compressor_makeup_db: 0.0,
            spatializer_enabled: false,
            spatializer_size: 0.5,
            spatializer_width: 0.5,
            spatializer_wet: 0.35,
            spatializer_dry: 0.85,
            spatializer_damp: 0.3,
            widener_enabled: false,
            widener_delay_ms: 20.0,
            widener_feedback: 0.3,
            widener_crossfeed: 0.3,
            widener_drymix: 0.8,
        }
    }
}

fn default_subtitle_scale_pct() -> u8 {
    100
}

fn default_subtitle_color() -> String {
    "#FFFFFF".to_string()
}

fn default_subtitle_backdrop() -> String {
    "semi".to_string()
}

fn default_removable_drive_access() -> String {
    "all".to_string()
}

fn default_theme_accent() -> String {
    "ember".to_string()
}

fn default_theme_mode() -> String {
    "system".to_string()
}

fn default_library_view_mode() -> String {
    "grid".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CastPreferences {
    #[serde(skip)]
    pub output: Option<CastOutput>,
    pub max_height: u32,
    /// Optional explicit upscale target (0 = never upscale server-side;
    /// receiver/TV scaling is preferred). Capped at 2× source in planner.
    pub upscale_height: u32,
    pub max_bitrate_mbps: u32,
    pub preferred_encoder: String,
    pub force_software_encode: bool,
    /// false (default) = "auto": HDR passthrough to HDR-capable screens,
    /// tonemap only for SDR-only targets. true = always force SDR.
    pub force_sdr: bool,
    pub always_burn_subtitles: bool,
    pub burned_subtitle_background: bool,
    pub force_stereo: bool,
    pub normalize_loudness: bool,
    pub start_subtitle: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CastOutput {
    pub discover: bool,
    pub quality: u8,
    pub play_locally: bool,
    pub audio: bool,
    pub video: bool,
    pub preset: u8,
    pub tuning: u8,
}

impl Default for CastOutput {
    fn default() -> Self {
        Self { discover: true, quality: 0, play_locally: true, audio: true, video: true, preset: 0, tuning: 0 }
    }
}

impl Default for CastPreferences {
    fn default() -> Self {
        Self {
            output: None,
            max_height: 720,
            upscale_height: 0,
            max_bitrate_mbps: 0,
            preferred_encoder: "auto".to_string(),
            force_software_encode: false,
            force_sdr: false,
            always_burn_subtitles: false,
            burned_subtitle_background: true,
            force_stereo: false,
            normalize_loudness: false,
            start_subtitle: true,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_share_port() -> u16 {
    9472
}

pub fn random_friendly_server_name() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    const ADJS: &[&str] = &[
        "Amber", "Silver", "Velvet", "Cobalt", "Crimson", "Golden", "Emerald", "Coral", "Lunar",
        "Nordic", "Solar", "Azure", "Copper", "Jade", "Obsidian", "Saffron",
    ];
    const NOUNS: &[&str] = &[
        "Falcon", "Comet", "Harbor", "Finch", "Cedar", "Orion", "Lynx", "Anchor", "Breeze",
        "Ridge", "Canyon", "Aurora", "Beacon", "Vortex", "Voyager", "Summit",
    ];
    let mut bytes = [0u8; 4];
    let _ = SystemRandom::new().fill(&mut bytes);
    let adj = ADJS[(bytes[0] as usize) % ADJS.len()];
    let noun = NOUNS[(bytes[1] as usize) % NOUNS.len()];
    let num = ((bytes[2] as u16) % 90) + 10;
    format!("{adj} {noun} {num}")
}

fn default_share_server_name() -> String {
    random_friendly_server_name()
}

fn default_instance_id() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; 8];
    let _ = SystemRandom::new().fill(&mut bytes);
    hex::encode(bytes)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValorShareRule {
    pub id: String,
    pub scope_kind: String,
    pub target_path: String,
    pub label: String,
    pub access_mode: String,
    pub username: String,
    pub password: String,
    pub active_from_unix: Option<i64>,
    pub expires_at_unix: Option<i64>,
    pub one_play_only: bool,
    pub plays_completed: u32,
    pub enabled: bool,
}

impl Default for ValorShareRule {
    fn default() -> Self {
        Self {
            id: String::new(),
            scope_kind: "all".to_string(),
            target_path: String::new(),
            label: "Entire Library".to_string(),
            access_mode: "open".to_string(),
            username: String::new(),
            password: String::new(),
            active_from_unix: None,
            expires_at_unix: None,
            one_play_only: false,
            plays_completed: 0,
            enabled: true,
        }
    }
}

impl ValorShareRule {
    pub fn is_active_at(&self, now_unix: i64) -> bool {
        if !self.enabled {
            return false;
        }
        if self.one_play_only && self.plays_completed >= 1 {
            return false;
        }
        if let Some(start) = self.active_from_unix {
            if now_unix < start {
                return false;
            }
        }
        if let Some(exp) = self.expires_at_unix {
            if now_unix >= exp {
                return false;
            }
        }
        true
    }

    pub fn hash_password(password: &str) -> String {
        use ring::{pbkdf2, rand::SecureRandom};
        if password.starts_with("$pbkdf2-sha256$") {
            return password.to_string();
        }
        let rng = ring::rand::SystemRandom::new();
        let mut salt = [0u8; 16];
        let _ = rng.fill(&mut salt);
        let iters = std::num::NonZeroU32::new(100_000).unwrap();
        let mut out = [0u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            iters,
            &salt,
            password.as_bytes(),
            &mut out,
        );
        format!(
            "$pbkdf2-sha256$100000${}${}",
            hex::encode(salt),
            hex::encode(out)
        )
    }

    pub fn verify_password(&self, candidate: &str) -> bool {
        use ring::pbkdf2;
        if self.password.is_empty() {
            return true;
        }
        if let Some(rest) = self.password.strip_prefix("$pbkdf2-sha256$") {
            let mut parts = rest.split('$');
            let iters = parts
                .next()
                .and_then(|s| s.parse::<u32>().ok())
                .and_then(std::num::NonZeroU32::new);
            let salt = parts.next().and_then(|s| hex::decode(s).ok());
            let hash = parts.next().and_then(|s| hex::decode(s).ok());
            if let (Some(iters), Some(salt), Some(hash)) = (iters, salt, hash) {
                return pbkdf2::verify(
                    pbkdf2::PBKDF2_HMAC_SHA256,
                    iters,
                    &salt,
                    candidate.as_bytes(),
                    &hash,
                )
                .is_ok();
            }
            return false;
        }
        let a = self.password.as_bytes();
        let b = candidate.as_bytes();
        let max_len = a.len().max(b.len());
        let mut diff = a.len() ^ b.len();
        for i in 0..max_len {
            let av = *a.get(i).unwrap_or(&0);
            let bv = *b.get(i).unwrap_or(&0);
            diff |= usize::from(av ^ bv);
        }
        diff == 0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValorShareSettings {
    pub enabled: bool,
    #[serde(default = "default_share_port")]
    pub port: u16,
    #[serde(default = "default_share_server_name")]
    pub server_name: String,
    #[serde(default = "default_instance_id")]
    pub instance_id: String,
    #[serde(default)]
    pub run_in_background: bool,
    #[serde(default)]
    pub start_at_sign_in: bool,
    #[serde(default = "default_true")]
    pub allow_transcoding: bool,
    #[serde(default)]
    pub max_stream_height: u32,
    #[serde(default)]
    pub max_stream_bitrate_mbps: u32,
    #[serde(default = "default_auto_str")]
    pub stream_encoder: String,
    #[serde(default = "default_hls_str")]
    pub stream_method: String,
    #[serde(default)]
    pub stream_force_sdr: bool,
    #[serde(default)]
    pub stream_force_stereo: bool,
    #[serde(default)]
    pub stream_normalize_loudness: bool,
    #[serde(default)]
    pub stream_burn_subtitles: bool,
    #[serde(default)]
    pub private_sharing: bool,
    #[serde(default = "default_true")]
    pub client_compatibility: bool,
    pub rules: Vec<ValorShareRule>,
}

fn default_auto_str() -> String {
    "auto".to_string()
}

fn default_hls_str() -> String {
    "hls".to_string()
}

impl Default for ValorShareSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_share_port(),
            server_name: default_share_server_name(),
            instance_id: default_instance_id(),
            run_in_background: false,
            start_at_sign_in: false,
            allow_transcoding: true,
            max_stream_height: 0,
            max_stream_bitrate_mbps: 0,
            stream_encoder: default_auto_str(),
            stream_method: default_hls_str(),
            stream_force_sdr: false,
            stream_force_stereo: false,
            stream_normalize_loudness: false,
            stream_burn_subtitles: false,
            private_sharing: false,
            client_compatibility: true,
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MediaServerConfig {
    pub id: String,
    #[serde(default)]
    pub device_id: String,
    pub kind: String,
    pub name: String,
    pub base_url: String,
    pub token: String,
    pub user_id: String,
    pub username: String,
    pub password: String,
    #[serde(default = "default_true")]
    pub auto_sync: bool,
    /// Unix seconds of the last successful poll/sync against this
    /// server. 0 = never synced. Drives the 7-day remote-cache purge:
    /// a server not polled for 7 days has its cached items dropped.
    #[serde(default)]
    pub last_seen_at: i64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MusicEq {
    pub bands: [i32; 10],
    pub boost: i32,
}

impl MusicEq {
    pub const HZ: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Downloader {
    #[default]
    Adaptive,
    Conservative,
    YtDlp,
}

impl Downloader {
    pub fn label(self) -> &'static str {
        match self {
            Self::Adaptive => "Buffer-based",
            Self::Conservative => "Throughput-based",
            Self::YtDlp => "yt-dlp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkCache {
    pub downloader: Downloader,
    pub lock_downloader: bool,
    pub disk_enabled: bool,
    pub disk_mb: i32,
    pub disk_forward_pct: i32,
    pub ram_mib: i32,
    pub ram_forward_pct: i32,
    pub retention_minutes: i32,
    /// Maximum disk quota in GB for streamed torrent cache (0 = unlimited).
    pub torrent_cache_gb: i32,
}

// Only new configurations use the larger desktop budget. Persisted values win.
fn default_player_ram() -> i32 {
    static BUDGET: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *BUDGET.get_or_init(|| {
        #[cfg(target_os = "macos")]
        let ample = std::process::Command::new("/usr/sbin/sysctl").args(["-n","hw.memsize"])
            .output().ok().and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|v| v.trim().parse::<u64>().ok()).is_some_and(|n| n >= 8 << 30);
        #[cfg(target_os = "linux")]
        let ample = std::fs::read_to_string("/proc/meminfo").unwrap_or_default().lines()
            .find_map(|line| line.strip_prefix("MemAvailable:")?.split_whitespace().next()?.parse::<u64>().ok())
            .is_some_and(|kb| kb >= 4 << 20);
        #[cfg(not(any(target_os = "macos",target_os = "linux")))]
        let ample = false;
        if ample { 256 } else { 40 }
    })
}

impl Default for NetworkCache {
    fn default() -> Self {
        Self {
            downloader: Downloader::YtDlp,
            lock_downloader: false,
            disk_enabled: true,
            disk_mb: 3000,
            disk_forward_pct: 80,
            ram_mib: default_player_ram(),
            ram_forward_pct: 80,
            retention_minutes: 5,
            torrent_cache_gb: 10,
        }
    }
}

impl NetworkCache {
    pub fn normalized(mut self) -> Self {
        self.disk_mb = self.disk_mb.clamp(64, 3000);
        self.ram_mib = self.ram_mib.clamp(16, 1024);
        self.disk_forward_pct = self.disk_forward_pct.clamp(10, 90);
        self.ram_forward_pct = self.ram_forward_pct.clamp(10, 90);
        self.retention_minutes = self.retention_minutes.clamp(0, 60);
        self.torrent_cache_gb = self.torrent_cache_gb.clamp(0, 100);
        self
    }

    pub fn ram_split(self) -> (i32, i32) {
        let c = self.normalized();
        let ahead = (c.ram_mib * c.ram_forward_pct + 50) / 100;
        (ahead, c.ram_mib - ahead)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureSettings {
    pub enabled: bool,
    pub lighting: i32,
    pub shadows: i32,
    pub contrast: i32,
    pub sharpness: i32,
    pub vibrance: i32,
    pub hue: i32,
    pub deband: bool,
    pub hdr_boost: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VlcInput {
    pub jumps: [u32; 3],
    pub ignore_click: bool,
    pub double_pause: bool,
    pub wheel_seek: bool,
    pub horizontal_volume: bool,
    pub reverse: bool,
    pub volume_step: u8,
    pub hide_mode: u8,
    pub hide_ms: u16,
}

impl Default for VlcInput {
    fn default() -> Self {
        Self {
            jumps: [3, 60, 300], ignore_click: false, double_pause: false,
            wheel_seek: false, horizontal_volume: false, reverse: false,
            volume_step: 5, hide_mode: 0, hide_ms: 2000,
        }
    }
}

impl VlcInput {
    pub fn validated(mut self) -> Self {
        self.jumps = self.jumps.map(|n| n.clamp(1, 3600));
        self.volume_step = self.volume_step.clamp(1, 100);
        self.hide_mode = self.hide_mode.min(2);
        self.hide_ms = self.hide_ms.min(10000);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VlcOutput {
    pub shuffle: bool,
    pub stop_after_each: bool,
    pub fullscreen: bool,
    pub inhibit_sleep: bool,
    pub audio: bool,
    pub video: bool,
    pub max_volume: u16,
    pub startup_volume: Option<u16>,
}

impl Default for VlcOutput {
    fn default() -> Self {
        Self {
            shuffle: false, stop_after_each: false, fullscreen: false,
            inhibit_sleep: true, audio: true, video: true,
            max_volume: 200, startup_volume: None,
        }
    }
}

impl VlcOutput {
    pub fn normalized(mut self) -> Self {
        self.max_volume = self.max_volume.clamp(100, 200);
        self.startup_volume = self.startup_volume.map(|v| v.min(self.max_volume));
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VlcSubtitleStyle {
    pub osd_shortcuts: bool,
    pub feedback_half_seconds: u8,
    pub osd_filename: bool,
    pub filename_seconds: u8,
    pub direction: u8,
    pub bold: bool,
    pub opacity: u8,
    pub outline: u8,
    pub outline_rgb: [u8; 3],
    pub shadow: bool,
    pub shadow_rgb: [u8; 3],
    pub distance: u8,
    pub shadow_angle: u16,
    pub background_rgb: [u8; 3],
    pub background_opacity: u8,
    pub position: u8,
    pub pixels: bool,
    pub strip_ass: bool,
    pub utf8: bool,
}

impl Default for VlcSubtitleStyle {
    fn default() -> Self {
        Self {
            bold: false, opacity: 100, outline: 1, outline_rgb: [0; 3],
            osd_shortcuts: true, feedback_half_seconds: 4,
            osd_filename: true, filename_seconds: 5,
            direction: 0,
            shadow: false, shadow_rgb: [0; 3], distance: 0,
            shadow_angle: 45,
            background_rgb: [0; 3], background_opacity: 67,
            position: 0, pixels: false, strip_ass: true, utf8: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VlcSkin {
    pub enabled: bool,
    pub file: String,
    pub accent: Option<[u8; 3]>,
    pub surface: Option<[u8; 3]>,
    pub panel: Option<[u8; 3]>,
    pub sidebar: Option<[u8; 3]>,
    pub card: Option<[u8; 3]>,
    pub field: Option<[u8; 3]>,
    pub primary: Option<[u8; 3]>,
    pub secondary: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VlcWindow {
    pub desktop_wallpaper: bool,
    pub detached_video: bool,
    pub process_nice: u8,
    pub playback_latency_critical: bool,
    pub allow_app_icon_change: bool,
    pub media_role: u8,
    pub visualizer: u8,
    pub visualization_size: u8,
    pub file_browser_in_open: bool,
    pub track_popup: u8,
    pub popup_half_seconds: u8,
    pub playlist_tree: bool,
    pub show_cover: bool,
    pub opacity: u8,
    pub primary_fullscreen: bool,
    pub fit_video: bool,
    pub remember_geometry: bool,
    pub geometry: Option<[i32; 4]>,
    pub decorations: bool,
    pub tray: bool,
    pub start_in_tray: bool,
    pub pause_minimized: bool,
    pub focus_mode: u8,
    pub controls_opacity: u8,
    pub sensitivity: u8,
}

impl Default for VlcWindow {
    fn default() -> Self {
        Self { fit_video: false, remember_geometry: true, geometry: None,
            process_nice: 0,
            playback_latency_critical: false,
            detached_video: false,
            desktop_wallpaper: false,
            allow_app_icon_change: false,
            track_popup: 0, popup_half_seconds: 8,
            visualizer: 0, visualization_size: 0,
            media_role: 0,
            file_browser_in_open: true,
            opacity: 100, primary_fullscreen: false,
            playlist_tree: false, show_cover: true,
            decorations: cfg!(target_os = "macos"),
            tray: false, start_in_tray: false, pause_minimized: false,
            focus_mode: 2, controls_opacity: 100, sensitivity: 1 }
    }
}

#[test]
fn window_geometry_preferences_roundtrip() {
    let mut prefs: VlcWindow = toml::from_str("tray = true").unwrap();
    assert!(!prefs.allow_app_icon_change);
    prefs.allow_app_icon_change = true;
    assert!(prefs.remember_geometry && prefs.tray && !prefs.fit_video);
    assert_eq!(prefs.geometry, None);
    prefs.geometry = Some([55, 80, 1024, 720]);
    prefs.fit_video = true;
    prefs.decorations = !prefs.decorations;
    assert_eq!(toml::from_str::<VlcWindow>(&toml::to_string(&prefs).unwrap()).unwrap(), prefs);
}

/// Media-open defaults. Read-ahead percentages scale time, never the RAM budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSource {
    pub avi_repair: u8,
    pub linked_mkv: bool,
    pub postprocess: bool,
    pub clock_sync: u8,
    pub clock_average: u16,
    pub jitter_ms: Option<u16>,
    pub timeshift_size: u8,
    pub threads: u8,
    pub skip_loop: u8,
    pub drop_frames: bool,
    pub buffering: u8,
    pub read_ahead: [u8; 4],
    pub load_subtitles: bool,
    pub subtitle_match: u8,
}

impl Default for PlaybackSource {
    fn default() -> Self {
        Self {
            linked_mkv: true, postprocess: false, clock_sync: 0, clock_average: 40,
            avi_repair: 0,
            jitter_ms: None,
            timeshift_size: 1,
            threads: 0, skip_loop: 0, drop_frames: true, buffering: 0,
            read_ahead: [30, 30, 50, 30], load_subtitles: true, subtitle_match: 3,
        }
    }
}

impl PlaybackSource {
    /// HTTP(S) authorities only. Never persist userinfo or URL parameters.
    pub fn valid_proxy(value: &str) -> bool {
        if value.is_empty() { return true; }
        let Some(authority) = value.strip_prefix("http://").or_else(|| value.strip_prefix("https://")) else { return false };
        if value.len() > 280 || !authority.bytes().all(|b| b.is_ascii_alphanumeric()
            || b".-:[]".contains(&b)) {
            return false;
        }
        let Some((_, port)) = authority.rsplit_once(':') else { return false };
        matches!(port.parse::<u16>(), Ok(1..))
            && url::Url::parse(value).is_ok_and(|u| u.host().is_some())
    }

    /// Accept up to eight sibling directories, separated by semicolons.
    /// Never interpret media metadata as a path or expand shell syntax.
    pub fn subtitle_folders(input: &str) -> Option<Vec<&str>> {
        if input.len() > 2048 { return None; }
        let mut folders = Vec::new();
        for name in input.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if name.len() > 255 || name.starts_with('.') || name.contains(['/', '\\', ':', ',', '~'])
                || name.chars().any(char::is_control) || folders.len() >= 8 {
                return None;
            }
            if !folders.contains(&name) { folders.push(name); }
        }
        Some(folders)
    }

    pub fn validated(mut self) -> Self {
        self.threads = self.threads.min(64);
        if self.clock_sync > 2 { self.clock_sync = 0; }
        self.clock_average = self.clock_average.min(1000);
        self.avi_repair = self.avi_repair.min(2);
        self.jitter_ms = self.jitter_ms.map(|ms| ms.min(30000));
        self.timeshift_size = self.timeshift_size.min(2);
        self.read_ahead = self.read_ahead.map(|v| v.min(100));
        if self.skip_loop > 2 { self.skip_loop = 0; }
        if self.buffering > 2 { self.buffering = 0; }
        if self.subtitle_match > 4 { self.subtitle_match = 0; }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoLayout {
    pub deinterlace: u8,
    pub deinterlace_method: u8,
    pub position: u8,
    pub zoom_mode: u8,
    pub pixel_ratio: [u16; 2],
}

impl Default for VideoLayout {
    fn default() -> Self {
        Self { deinterlace: 2, deinterlace_method: 0, position: 0, zoom_mode: 0, pixel_ratio: [1, 1] }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaOpenSettings {
    pub use_library: bool,
    pub single_window: bool,
    pub apply_from_fm: bool,
    pub current_only: bool,
    pub show_hidden: bool,
    pub enqueue: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebRemote {
    pub enabled: bool,
    pub port: u16,
}

impl Default for WebRemote {
    fn default() -> Self { Self { enabled: false, port: 8080 } }
}

impl Default for MediaOpenSettings {
    fn default() -> Self {
        Self { use_library: true, single_window: true, apply_from_fm: true, current_only: false, show_hidden: false, enqueue: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiagnosticSettings {
    pub developer_mode: bool,
    pub save_log: bool,
    pub log_file: String,
    pub log_details_idx: usize,
    pub show_minor_warnings: bool,
    pub log_format_idx: usize,
    pub write_syslog: bool,
    pub syslog_debug: bool,
    pub syslog_identity: String,
    pub syslog_facility_idx: usize,
}

impl DiagnosticSettings {
    pub fn identity(&self) -> &str {
        let tag = self.syslog_identity.trim();
        if !tag.is_empty() && tag.len() <= 32 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) {
            tag
        } else {
            "Valor"
        }
    }
}

impl VideoLayout {
    pub fn parse_ratio(text: &str) -> Option<[u16; 2]> {
        let (w, h) = text.trim().split_once(':')?;
        let pair = [w.trim().parse::<u16>().ok()?, h.trim().parse::<u16>().ok()?];
        let ratio = f64::from(pair[0]) / f64::from(pair[1]);
        (0.03125..=32.).contains(&ratio).then_some(pair)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackDefaults {
    pub system_disc_menu: bool,
    pub pause_other_audio: bool,
    pub resume_mode: u8,
    pub quality: u8,
    pub audio: Option<i16>,
    pub subtitle: Option<i16>,
}

impl PlaybackDefaults {
    pub fn resume(self, seconds: f64, ask: impl FnOnce() -> bool) -> f64 {
        if !seconds.is_finite() || seconds <= 0. { return 0.; }
        match self.resume_mode {
            0 => seconds,
            1 if ask() => seconds,
            _ => 0.,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FramingDefaults {
    pub custom_aspect: String,
    pub custom_crop: String,
    pub aspect: String,
    pub crop: String,
}

impl FramingDefaults {
    pub const STANDARD: [&'static str; 6] = ["auto", "16:9", "4:3", "21:9", "1:1", "2.39:1"];

    pub fn ratio(value: &str) -> Option<f64> {
        if value.len() > 24 { return None; }
        let (left, right) = value.split_once(':')?;
        let part = |s: &str| {
            if !s.bytes().all(|b| b.is_ascii_digit() || b == b'.') { return None; }
            s.parse::<f64>().ok().filter(|v| *v > 0. && *v <= 65535.)
        };
        let result = part(left)? / part(right)?;
        (0.03125..=32.).contains(&result).then_some(result)
    }

    pub fn choices(custom: &str) -> Option<Vec<&str>> {
        if custom.len() > 512 { return None; }
        let mut items = Self::STANDARD.to_vec();
        for ratio in custom.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            Self::ratio(ratio)?;
            if !items.contains(&ratio) { items.push(ratio); }
            if items.len() > Self::STANDARD.len() + 16 { return None; }
        }
        Some(items)
    }

    pub fn list(&self, crop: bool) -> Vec<&str> {
        Self::choices(if crop { &self.custom_crop } else { &self.custom_aspect })
            .unwrap_or_else(|| Self::STANDARD.to_vec())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureSettings {
    pub folder: String,
    pub recording_folder: String,
    pub remux_only: bool,
    pub prefix: String,
    pub format: u8,
    pub original: bool,
    pub sequential: bool,
    pub preview: bool,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            folder: String::new(), recording_folder: String::new(),
            remux_only: true,
            prefix: "Snapshot".into(), format: 0, original: true,
            sequential: true, preview: true,
        }
    }
}

impl CaptureSettings {
    pub fn valid_prefix(&self) -> bool {
        let prefix = self.prefix.trim();
        !prefix.is_empty() && prefix.len() <= 120 && !prefix.starts_with('.')
            && !prefix.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            && !prefix.chars().any(char::is_control)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub vlc_defaults: PlaybackDefaults,
    pub vlc_cast: CastOutput,
    pub vlc_framing: FramingDefaults,
    pub vlc_video_layout: VideoLayout,
    pub vlc_capture: CaptureSettings,
    pub vlc_sub_folders: String,
    pub vlc_http_proxy: String,
    pub vlc_strict_tls: bool,
    pub vlc_timeshift_folder: String,
    pub vlc_mono_font: String,
    pub vlc_disc_path: String,
    pub vlc_skin: VlcSkin,
    pub vlc_language: String,
    pub vlc_load_addons: bool,
    pub vlc_source: PlaybackSource,
    pub vlc_window: VlcWindow,
    pub vlc_open: MediaOpenSettings,
    pub vlc_collect_stats: bool,
    pub vlc_remote: WebRemote,
    pub lastfm_linked: bool,
    pub lastfm_scrobble: bool,
    pub vlc_log: DiagnosticSettings,
    pub vlc_sub_style: VlcSubtitleStyle,
    pub vlc_output: VlcOutput,
    pub vlc_input: VlcInput,
    pub player_picture: PictureSettings,
    pub playback_speed: f64,
    pub network_cache: NetworkCache,
    pub music_eq: MusicEq,
    pub version: u32,

    pub volume: f64,
    pub is_muted: bool,
    pub player_eq_preset: String,
    pub player_eq_bands: [f32; 10],
    #[serde(default)]
    pub player_audio_effects: AudioEffectsSettings,
    #[serde(default)]
    pub player_video_effects: VideoEffectsSettings,
    #[serde(default = "default_true")]
    pub vlc_waveform_seekbar: bool,
    #[serde(default = "default_true")]
    pub vlc_precise_seek: bool,
    #[serde(default)]
    pub vlc_sub_delay: f64,
    #[serde(default)]
    pub vlc_sidebar_collapsed: bool,
    #[serde(default = "default_true")]
    pub vlc_subtitle_timeline: bool,
    pub audio_boost_preset: String,
    pub audio_downmix: String,
    pub audio_delay_secs: f64,
    pub default_audio_lang: String,
    pub default_sub_lang: String,
    #[serde(default = "default_audio_device")]
    pub audio_device: String,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    pub auto_next: bool,
    pub auto_next_countdown_secs: u32,
    pub auto_skip_intro: bool,
    pub auto_skip_outro: bool,
    #[serde(default = "default_skip_secs")]
    pub skip_secs: u32,
    pub end_of_collection_action: String,
    pub confirm_quit_while_playing: bool,
    pub system_media_controls: bool,
    pub decoding_mode: String,

    pub ambiance_glow: bool,
    pub glass_blur_enabled: bool,
    pub pause_info_card: bool,
    pub keep_watch_history: bool,
    pub vlc_history_exclusions: String,
    pub save_playback_progress: bool,
    pub subtitles_overlay: bool,
    pub stats_overlay: bool,
    pub timeline_peek: bool,
    pub lock_controls: bool,
    pub tone_mapping_mode: String,
    #[serde(default = "default_display_output")]
    pub display_output: String,
    #[serde(default = "default_subtitle_font")]
    pub subtitle_font: String,
    #[serde(default = "default_subtitle_scale_pct")]
    pub subtitle_scale_pct: u8,
    #[serde(default = "default_vlc_gap")]
    pub vlc_subtitle_gap: u8,
    #[serde(default)]
    pub vlc_player_accent: Option<[u8; 3]>,
    #[serde(default = "default_vlc_appearance")]
    pub vlc_appearance: String,
    #[serde(default)]
    pub vlc_custom_controls: Option<Vec<String>>,
    #[serde(default)]
    pub vlc_shortcuts: std::collections::BTreeMap<String,String>,
    #[serde(default)]
    pub vlc_start_compact: bool,
    #[serde(default = "default_true")]
    pub vlc_show_file_in_title: bool,
    #[serde(default = "default_true")]
    pub vlc_show_controls_in_fullscreen: bool,
    #[serde(default = "default_subtitle_color")]
    pub subtitle_color: String,
    #[serde(default = "default_subtitle_backdrop")]
    pub subtitle_backdrop: String,
    #[serde(default = "default_removable_drive_access")]
    pub scoped_removable_drive_access: String,

    pub skin_id: String,
    #[serde(default = "default_theme_accent")]
    pub theme_accent: String,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,
    #[serde(default = "default_library_view_mode")]
    pub library_view_mode: String,
    #[serde(default)]
    pub custom_skin_path: String,
    #[serde(default)]
    pub accent_color: String,
    #[serde(default)]
    pub theme_background: String,
    pub icon_pack_id: String,
    pub animation_speed: f64,
    pub prefers_reduced_motion: bool,
    #[serde(default = "default_interface_brightness")]
    pub interface_brightness: u8,
    #[serde(default = "default_text_scale_pct")]
    pub text_scale_pct: u8,
    #[serde(default = "default_reduce_motion_mode")]
    pub reduce_motion_mode: String,

    pub tmdb_enabled: bool,
    pub tmdb_api_key: String,
    #[serde(default)]
    pub omdb_api_key: String,
    #[serde(default = "default_true")]
    pub omdb_enabled: bool,
    #[serde(default)]
    pub theintrodb_api_key: String,
    #[serde(default = "default_true")]
    pub theintrodb_enabled: bool,
    #[serde(default = "default_true")]
    pub introdb_enabled: bool,
    pub opensubtitles_api_key: String,
    pub opensubtitles_language: String,
    pub opensubtitles_auto_download: bool,
    pub opensubtitles_hash_match: bool,
    pub discord_rpc_enabled: bool,
    pub discord_client_id: String,
    #[serde(default = "default_true")]
    pub audio_lyrics: bool,
    #[serde(default = "default_true")]
    pub audio_credits: bool,
    #[serde(default)]
    pub trakt_access_token: String,
    #[serde(default)]
    pub trakt_refresh_token: String,
    #[serde(default)]
    pub trakt_username: String,
    #[serde(default)]
    pub trakt_scrobble: bool,
    #[serde(default)]
    pub trakt_sync_ratings: bool,

    pub dock_tiles: [bool; 16],

    pub window_width: u32,
    pub window_height: u32,
    pub window_maximized: bool,

    #[serde(default)]
    pub media_servers: Vec<MediaServerConfig>,

    #[serde(default)]
    pub valor_share: ValorShareSettings,

    #[serde(default = "default_true")]
    pub auto_update_enabled: bool,
    #[serde(default)]
    pub cast: CastPreferences,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            network_cache: NetworkCache::default(),
            version: 1,
            volume: 1.0,
            is_muted: false,
            player_eq_preset: "Disabled".into(),
            player_picture: PictureSettings::default(),
            playback_speed: 1.,
            player_eq_bands: [0.; 10],
            player_audio_effects: AudioEffectsSettings::default(),
            player_video_effects: VideoEffectsSettings::default(),
            vlc_waveform_seekbar: true,
            vlc_precise_seek: true,
            vlc_input: VlcInput::default(),
            vlc_output: VlcOutput::default(),
            vlc_source: PlaybackSource::default(),
            vlc_capture: CaptureSettings::default(),
            vlc_framing: FramingDefaults::default(),
            vlc_defaults: PlaybackDefaults::default(),
            vlc_cast: Default::default(),
            vlc_video_layout: VideoLayout::default(),
            vlc_sub_folders: String::new(),
            vlc_http_proxy: String::new(),
            vlc_strict_tls: false,
            vlc_timeshift_folder: String::new(),
            vlc_mono_font: String::new(),
            vlc_disc_path: String::new(),
            vlc_skin: Default::default(),
            vlc_language: "English".into(),
            vlc_load_addons: false,
            vlc_window: VlcWindow::default(),
            vlc_open: Default::default(),
            vlc_collect_stats: true,
            vlc_remote: WebRemote::default(),
            lastfm_linked: false,
            lastfm_scrobble: false,
            vlc_log: Default::default(),
            vlc_sub_style: VlcSubtitleStyle::default(),
            vlc_sub_delay: 0.,
            vlc_sidebar_collapsed: false,
            vlc_subtitle_timeline: true,
            audio_boost_preset: "off".into(),
            audio_downmix: "auto".into(),
            audio_delay_secs: 0.,
            default_audio_lang: "eng".to_string(),
            default_sub_lang: "eng".to_string(),
            audio_device: default_audio_device(),
            always_on_top: true,
            auto_next: true,
            auto_next_countdown_secs: 5,
            auto_skip_intro: true,
            auto_skip_outro: true,
            skip_secs: 10,
            end_of_collection_action: "home".to_string(),
            confirm_quit_while_playing: true,
            system_media_controls: true,
            decoding_mode: "auto-safe".to_string(),
            ambiance_glow: true,
            glass_blur_enabled: true,
            pause_info_card: true,
            keep_watch_history: true,
            vlc_history_exclusions: String::new(),
            save_playback_progress: true,
            subtitles_overlay: true,
            stats_overlay: false,
            timeline_peek: true,
            lock_controls: false,
            tone_mapping_mode: "auto".to_string(),
            display_output: default_display_output(),
            subtitle_font: default_subtitle_font(),
            subtitle_scale_pct: default_subtitle_scale_pct(),
            vlc_subtitle_gap: default_vlc_gap(),
            vlc_player_accent: None,
            vlc_appearance: default_vlc_appearance(),
            vlc_custom_controls: None,
            vlc_shortcuts: Default::default(),
            vlc_start_compact: false,
            vlc_show_file_in_title: true,
            vlc_show_controls_in_fullscreen: true,
            subtitle_color: default_subtitle_color(),
            subtitle_backdrop: default_subtitle_backdrop(),
            scoped_removable_drive_access: default_removable_drive_access(),
            skin_id: "amber-dark".to_string(),
            theme_accent: default_theme_accent(),
            theme_mode: default_theme_mode(),
            library_view_mode: default_library_view_mode(),
            custom_skin_path: String::new(),
            accent_color: String::new(),
            theme_background: String::new(),
            icon_pack_id: "lucide-default".to_string(),
            animation_speed: 1.0,
            prefers_reduced_motion: false,
            interface_brightness: 100,
            text_scale_pct: 100,
            reduce_motion_mode: "system".to_string(),
            tmdb_enabled: false,
            tmdb_api_key: String::new(),
            omdb_api_key: String::new(),
            omdb_enabled: true,
            theintrodb_api_key: String::new(),
            theintrodb_enabled: true,
            introdb_enabled: true,
            opensubtitles_api_key: String::new(),
            opensubtitles_language: "English (en)".to_string(),
            opensubtitles_auto_download: true,
            opensubtitles_hash_match: true,
            discord_rpc_enabled: false,
            discord_client_id: String::new(),
            music_eq: MusicEq::default(),
            audio_lyrics: true,
            audio_credits: true,
            trakt_access_token: String::new(),
            trakt_refresh_token: String::new(),
            trakt_username: String::new(),
            trakt_scrobble: true,
            trakt_sync_ratings: true,
            dock_tiles: [
                true, true, true, true, true, true, false, true, true, false, false, true, false,
                true, false, false,
            ],
            window_width: 1280,
            window_height: 720,
            window_maximized: false,
            media_servers: Vec::new(),
            valor_share: ValorShareSettings::default(),
            auto_update_enabled: true,
            cast: CastPreferences::default(),
        }
    }
}

impl Settings {
    pub fn valid_font_family(name: &str) -> bool {
        name.len() <= 128 && name.chars().all(|c| c.is_alphanumeric() || " ._-()".contains(c))
    }

    pub fn playback_font(&self) -> &str {
        if self.subtitle_font != "Mono" { return &self.subtitle_font; }
        let family = self.vlc_mono_font.trim();
        if self.skin_id == "vlc" && !family.is_empty() && Self::valid_font_family(family) {
            family
        } else {
            "monospace"
        }
    }

    pub fn valid_disc_path(value: &str) -> bool {
        let path = std::path::Path::new(value);
        value.len() <= 4096 && path.is_absolute() && !value.starts_with("//")
            && !value.starts_with(r"\\") && !value.contains("://")
            && !value.chars().any(char::is_control)
            && !path.components().any(|part| part == std::path::Component::ParentDir)
    }

    pub fn disc_dialog_path(&self) -> String {
        if self.skin_id == "vlc" && Self::valid_disc_path(&self.vlc_disc_path) {
            self.vlc_disc_path.clone()
        } else if cfg!(windows) {
            String::from("D:\\")
        } else {
            String::new()
        }
    }

    pub fn discover_cast(&self) -> bool {
        self.skin_id != "vlc" || self.vlc_cast.discover
    }

    pub fn cast_preferences(&self) -> CastPreferences {
        let mut prefs = self.cast.clone();
        if self.skin_id == "vlc" {
            prefs.output = Some(self.vlc_cast);
            let ceiling = match self.vlc_cast.quality { 1 => 1080, 2 => 720, _ => return prefs };
            prefs.max_height = if prefs.max_height == 0 { ceiling } else { prefs.max_height.min(ceiling) };
            prefs.upscale_height = prefs.upscale_height.min(prefs.max_height);
            let rate = if ceiling == 1080 { 8 } else { 4 };
            prefs.max_bitrate_mbps = if prefs.max_bitrate_mbps == 0 { rate } else { prefs.max_bitrate_mbps.min(rate) };
        }
        prefs
    }

    pub fn config_path() -> Result<PathBuf, SettingsError> {
        let proj = ProjectDirs::from("com", "valor", "Valor").ok_or(SettingsError::NoConfigDir)?;
        let config_dir = proj.config_dir();
        fs::create_dir_all(config_dir)?;
        Ok(config_dir.join("config.toml"))
    }

    pub fn load() -> Result<Self, SettingsError> {
        let path = Self::config_path()?;
        Self::load_from_path(&path)
    }

    pub fn load_from_path<P: AsRef<Path>>(path: P) -> Result<Self, SettingsError> {
        let path = path.as_ref();
        if !path.try_exists()? {
            let defaults = Self::default();
            defaults.save_to_path(path)?;
            return Ok(defaults);
        }

        let content = fs::read_to_string(path)?;
        let settings: Settings = toml::from_str(&content)?;
        Ok(settings)
    }

    pub fn save(&self) -> Result<(), SettingsError> {
        let path = Self::config_path()?;
        self.save_to_path(&path)
    }

    pub fn save_to_path<P: AsRef<Path>>(&self, path: P) -> Result<(), SettingsError> {
        use std::io::Write;
        let path = path.as_ref();
        // Never overwrite a damaged config with the defaults used for this launch.
        if path.try_exists()? {
            let _: Settings = toml::from_str(&fs::read_to_string(path)?)?;
        }
        let content = toml::to_string_pretty(self)?;
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(content.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Downloader, Settings};

    #[test]
    fn settings_replace_valid_files_and_preserve_unreadable_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut settings = Settings::load_from_path(&path).unwrap();
        settings.window_width = 1576;
        settings.save_to_path(&path).unwrap();
        assert_eq!(Settings::load_from_path(&path).unwrap().window_width, 1576);
        std::fs::write(&path, "broken = [").unwrap();
        assert!(settings.save_to_path(&path).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
    }

    #[test]
    fn always_on_top_preserves_pip_default_and_saves_opt_out() {
        let mut settings: Settings = toml::from_str("version = 1").unwrap();
        assert!(settings.always_on_top && Settings::default().always_on_top);
        settings.always_on_top = false;
        let loaded: Settings = toml::from_str(&toml::to_string(&settings).unwrap()).unwrap();
        assert!(!loaded.always_on_top);
    }

    #[test]
    fn network_cache_defaults_limits_and_roundtrip() {
        let mut s: Settings = toml::from_str("version = 1").unwrap();
        match s.network_cache.ram_mib {
            40 => assert_eq!(s.network_cache.ram_split(), (32, 8)),
            256 => assert_eq!(s.network_cache.ram_split(), (205, 51)),
            other => panic!("unexpected default RAM budget {other}"),
        }
        let saved: Settings = toml::from_str("version = 1\n[network_cache]\nram_mib = 40").unwrap();
        assert_eq!(s.network_cache.disk_forward_pct, 80);
        assert_eq!(saved.network_cache.ram_split(), (32, 8));
        assert_eq!(saved.network_cache.downloader, Downloader::YtDlp);
        assert!(!saved.network_cache.lock_downloader);
        s.network_cache.downloader = Downloader::Conservative;
        s.network_cache.lock_downloader = true;
        s.network_cache.disk_enabled = false;
        s.network_cache.ram_mib = 256;
        s.network_cache.ram_forward_pct = 25;
        s.network_cache.retention_minutes = 0;
        let loaded: Settings = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(loaded.network_cache, s.network_cache);
        assert_eq!(loaded.network_cache.ram_split(), (64, 192));
        s.network_cache.disk_mb = i32::MAX;
        assert_eq!(s.network_cache.normalized().disk_mb, 3000);
    }

    #[test]
    fn output_and_privacy_defaults_survive_old_configs_and_roundtrip() {
        let mut settings: Settings = toml::from_str("version = 1").unwrap();
        assert!(settings.keep_watch_history && settings.save_playback_progress);
        assert!(!settings.valor_share.stream_burn_subtitles);
        settings.keep_watch_history = false;
        settings.valor_share.stream_burn_subtitles = true;
        let saved = toml::to_string(&settings).unwrap();
        let restored: Settings = toml::from_str(&saved).unwrap();
        assert_eq!(restored, settings);
        assert!(!restored.cast.always_burn_subtitles);
    }

    #[test]
    fn integrations_settings_default_and_roundtrip_toml() {
        let minimal = r#"tmdb_api_key = "user_tmdb_key""#;
        let parsed: Settings = toml::from_str(minimal).expect("deserialize legacy settings");
        assert_eq!(parsed.tmdb_api_key, "user_tmdb_key");
        assert_eq!(parsed.theintrodb_api_key, "");
        assert_eq!(parsed.opensubtitles_api_key, "");
        assert_eq!(parsed.opensubtitles_language, "English (en)");
        assert!(parsed.opensubtitles_auto_download);
        assert!(parsed.opensubtitles_hash_match);
        assert!(!parsed.discord_rpc_enabled);

        assert!(parsed.theme_background.is_empty());
        let mut custom = parsed;
        custom.theme_background = "#182331".to_string();
        custom.accent_color = "#FF6380".to_string();
        custom.theintrodb_api_key = "tidb_user_key".to_string();
        custom.opensubtitles_api_key = "osub_user_key".to_string();
        custom.opensubtitles_language = "Japanese (ja)".to_string();
        custom.opensubtitles_auto_download = false;
        custom.opensubtitles_hash_match = false;
        custom.discord_rpc_enabled = true;

        let encoded = toml::to_string_pretty(&custom).expect("serialize settings");
        let roundtrip: Settings = toml::from_str(&encoded).expect("roundtrip settings");
        assert_eq!(roundtrip.theme_background, "#182331");
        assert_eq!(roundtrip.accent_color, "#FF6380");
        assert_eq!(roundtrip.theintrodb_api_key, "tidb_user_key");
        assert_eq!(roundtrip.opensubtitles_api_key, "osub_user_key");
        assert_eq!(roundtrip.opensubtitles_language, "Japanese (ja)");
        assert!(!roundtrip.opensubtitles_auto_download);
        assert!(!roundtrip.opensubtitles_hash_match);
        assert!(roundtrip.discord_rpc_enabled);
        assert_eq!(roundtrip.display_output, "hdr_to_sdr");
        assert_eq!(roundtrip.subtitle_font, "Inter");
        assert_eq!(roundtrip.subtitle_scale_pct, 100);
        assert_eq!(roundtrip.subtitle_color, "#FFFFFF");
        assert_eq!(roundtrip.subtitle_backdrop, "semi");
        assert_eq!(roundtrip.scoped_removable_drive_access, "all");
    }
}

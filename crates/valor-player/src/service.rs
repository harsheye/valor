
use crate::{
    remote::SwitchMode,
    queue::{PlaybackQueue, QueueItem},
    PlaybackState, PlayerAudioDevice, PlayerCommand, PlayerEvent, PlayerQueueEntry,
    PlayerSnapshot, SharedSnapshot,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use libmpv2::{events::Event, Format, Mpv};
use libmpv2_sys as mpv_sys;
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::{
    ffi::{c_void, CString},
    path::PathBuf,
    ptr::NonNull,
    sync::{Arc, Condvar, Mutex as StdMutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
enum PendingSeekTarget {
    Absolute { seconds: f64, exact: bool },
    /// Button, keyboard, and intro skips track the target until the seek settles.
    SkipAbsolute { seconds: f64, exact: bool },
}

/// Cross-platform cache root: %LOCALAPPDATA%\valor\Valor\cache on Windows,
/// ~/Library/Caches/com.valor.Valor on macOS, $XDG_CACHE_HOME or
/// ~/.cache/valor on Linux. (Was Windows-only; macOS recompiled all mpv
/// shaders on every launch.)
pub fn valor_cache_root() -> PathBuf {
    if let Ok(x) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(x).join("valor").join("Valor").join("cache");
    }
    if cfg!(target_os = "macos") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("com.valor.Valor");
        }
    }
    if let Ok(x) = std::env::var("XDG_CACHE_HOME") {
        return PathBuf::from(x).join("valor");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".cache").join("valor");
    }
    std::env::temp_dir().join("valor-cache")
}

#[derive(Default)]
struct SeekCoalesceSlot {
    last_remote_skip: Option<(u64, Instant)>,
    burst_start: Option<Instant>,
    dispatch_at: Option<Instant>,
    pending: Option<(u64, PendingSeekTarget)>,
    shutdown: bool,
}

impl SeekCoalesceSlot {
    fn schedule_skip(&mut self, token: u64, remote: bool, now: Instant) {
        // Dispatch an isolated skip immediately. During a burst, wait briefly
        // for the final target, with a deadline for a held key.
        let repeat = remote && self.last_remote_skip.is_some_and(|(id, last)| {
            id == token && now.duration_since(last) < Duration::from_millis(220)
        });
        self.last_remote_skip = remote.then_some((token, now));
        self.dispatch_at = if repeat {
            let start = *self.burst_start.get_or_insert(now);
            Some((now + Duration::from_millis(100)).min(start + Duration::from_millis(650)))
        } else {
            self.burst_start = None;
            None
        };
    }

    fn delay(&self) -> Option<Duration> {
        if !matches!(self.pending, Some((_, PendingSeekTarget::SkipAbsolute { .. }))) {
            return None;
        }
        self.dispatch_at?.checked_duration_since(Instant::now())
    }
}

use valor_core::settings::NetworkCache;

struct TrackChange {
    token:u64,
    started:Instant,
    label:&'static str,
    finished:Option<(Instant,bool)>,
}

pub struct PlayerService {
    track_tx: std::sync::mpsc::Sender<(PlayerCommand, Arc<Mutex<TrackChange>>)>,
    track_status: Mutex<Option<Arc<Mutex<TrackChange>>>>,
    network_cache: Arc<RwLock<NetworkCache>>,
    open_generation: Arc<AtomicU64>,
    core: Arc<Mutex<PlayerCore>>,
    events: Receiver<PlayerEvent>,
    snapshot: SharedSnapshot,
    seek_slot: Arc<(StdMutex<SeekCoalesceSlot>, Condvar)>,
    seek_guard: Arc<Mutex<Option<(u64, f64, Instant)>>>,
}

#[derive(Clone)]
pub struct RenderBridge {
    core: Arc<Mutex<PlayerCore>>,
}

mod standby;
mod playback_audio;
mod source_options;
mod shadow;
pub(crate) mod secure_proxy;
pub use secure_proxy::install_proxy_auth;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoPreferences {
    media_role: Option<u8>,
    collect_stats: bool,
    layout: valor_core::settings::VideoLayout,
    source: valor_core::settings::PlaybackSource,
    sub_folders: String,
    http_proxy: String,
    timeshift_folder: String,
    vlc: Option<valor_core::settings::VlcOutput>,
    style: valor_core::settings::VlcSubtitleStyle,
    decoder: String,
    tone: String,
    font: String,
    color: String,
    scale: u8,
    backdrop: String,
    audio: String,
    subtitles: String,
    show_subtitles: bool,
    output: String,
}

impl From<&valor_core::settings::Settings> for VideoPreferences {
    fn from(s: &valor_core::settings::Settings) -> Self {
        Self {
            vlc: (s.skin_id == "vlc").then(|| s.vlc_output.normalized()),
            media_role: (s.skin_id == "vlc").then_some(s.vlc_window.media_role),
            collect_stats: s.skin_id == "vlc" && s.vlc_collect_stats,
            layout: if s.skin_id == "vlc" { s.vlc_video_layout } else { Default::default() },
            source: if s.skin_id == "vlc" { s.vlc_source.validated() } else { Default::default() },
            sub_folders: if s.skin_id == "vlc" { s.vlc_sub_folders.clone() } else { String::new() },
            http_proxy: if s.skin_id == "vlc" { s.vlc_http_proxy.clone() } else { String::new() },
            timeshift_folder: if s.skin_id == "vlc" { s.vlc_timeshift_folder.clone() } else { String::new() },
            style: if s.skin_id == "vlc" { s.vlc_sub_style } else { Default::default() },
            decoder: s.decoding_mode.clone(),
            tone: s.tone_mapping_mode.clone(),
            font: s.playback_font().to_owned(),
            color: s.subtitle_color.clone(),
            scale: s.subtitle_scale_pct,
            backdrop: s.subtitle_backdrop.clone(),
            audio: s.default_audio_lang.clone(),
            subtitles: s.default_sub_lang.clone(),
            show_subtitles: s.subtitles_overlay,
            output: s.display_output.clone(),
        }
    }
}

/// libmpv exposes automatic media classification and a separate mixer client name.
/// It has no explicit communications category.
pub fn configure_mixer(mpv: &Mpv, role: Option<u8>, music: bool) {
    let (name, classify) = match role {
        Some(0) => ("Valor Video", !music),
        Some(1) => ("Valor Music", music),
        Some(2) => ("Valor Communication", false),
        _ => ("mpv", false),
    };
    for (property, result) in [
        ("audio-client-name", mpv.set_property("audio-client-name", name)),
        ("audio-set-media-role", mpv.set_property("audio-set-media-role", classify)),
    ] {
        if let Err(error) = result {
            tracing::warn!(property, %error, "Audio mixer profile rejected");
        }
    }
}

fn apply_deinterlace(mpv: &Mpv, mode: u8, method: u8) -> Result<(), String> {
    // Only replace our own filter. Flips, Dolby Vision and picture effects coexist.
    let _ = mpv.command("vf", &["remove", "@valor_deint"]);
    let native = match mode { 0 => "auto", 1 => "yes", _ => "no" };
    if mode <= 1 && matches!(method, 1 | 2) {
        let algorithm = if method == 1 { "yadif" } else { "bwdif" };
        let frames = if mode == 0 { "interlaced" } else { "all" };
        let filter = format!("@valor_deint:lavfi=[{algorithm}=mode=send_field:parity=auto:deint={frames}]");
        mpv.set_property("deinterlace", "no").map_err(|e| e.to_string())?;
        match mpv.command("vf", &["add", &filter]) {
            Ok(_) => return Ok(()),
            Err(error) => tracing::warn!(%error, algorithm, "Using decoder fallback for deinterlacing"),
        }
    }
    mpv.set_property("deinterlace", native).map_err(|e| e.to_string())
}

impl VideoPreferences {
    fn hwdec(&self) -> &str {
        match self.decoder.as_str() {
            "software" => "no",
            "d3d11va" | "nvdec" => &self.decoder,
            _ => "auto-safe",
        }
    }

    fn apply(&self, mpv: &Mpv) {
        source_options::decoder(mpv, self.source);
        configure_mixer(mpv, self.media_role, false);
        let layout = self.layout;
        let [w, h] = layout.pixel_ratio;
        let ratio = f64::from(w) / f64::from(h);
        let ratio = if (0.03125..=32.).contains(&ratio) { ratio } else { 1. };
        let align = match layout.position { 1 => -1_f64, 2 => 1., _ => 0. };
        if let Err(error) = apply_deinterlace(mpv, layout.deinterlace, layout.deinterlace_method) {
            tracing::warn!(%error, "Deinterlacing preference rejected");
        }
        for (property, result) in [
            ("monitorpixelaspect", mpv.set_property("monitorpixelaspect", ratio)),
            ("video-align-y", mpv.set_property("video-align-y", align)),
            ("video-unscaled", mpv.set_property("video-unscaled", if layout.zoom_mode == 2 { "yes" } else { "no" })),
        ] {
            if let Err(error) = result {
                tracing::warn!(property, %error, "Video layout setting rejected");
            }
        }
        let output = self.vlc.unwrap_or_default();
        if let Err(error) = mpv.set_property("stop-screensaver", output.inhibit_sleep) {
            tracing::warn!(%error, "Could not set display sleep preference");
        }
        let _ = mpv.set_property("hwdec", self.hwdec());
        // Keep the embedded SDR surface in Rec.709. The renderer cannot
        // advertise HDR passthrough, even on an HDR-capable display.
        let tone = match self.tone.as_str() {
            "clip" | "hable" | "mobius" => self.tone.as_str(),
            _ if self.output == "auto" && self.tone == "auto" => "auto",
            _ => "bt.2446a",
        };
        let _ = mpv.set_property("tone-mapping", tone);
        if let Err(error) = mpv.set_property("sub-font", self.font.as_str()) {
            tracing::warn!(%error, "Subtitle font rejected");
        }
        let _ = mpv.set_property("sub-scale", f64::from(self.scale.clamp(75,150)) / 100.);
        self.apply_subtitle_style(mpv);
    }

    fn apply_subtitle_style(&self, mpv: &Mpv) {
        let s = self.style;
        let rgba = |rgb: [u8; 3], pct: u8| {
            let alpha = (u16::from(pct.min(100)) * 255 + 50) / 100;
            format!("#{alpha:02X}{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
        };
        let text = self.color.strip_prefix('#').filter(|v| matches!(v.len(), 6 | 8) && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0xffffff).to_be_bytes();
        let foreground = rgba([text[1], text[2], text[3]], s.opacity);
        let outline = rgba(s.outline_rgb, 100);
        // mpv shares sub-back-color between the shadow and the background box.
        let boxed = self.backdrop != "transparent";
        let back = if boxed {
            rgba(s.background_rgb, if self.backdrop == "opaque" { 100 } else { s.background_opacity })
        } else { rgba(s.shadow_rgb, if s.shadow { 100 } else { 0 }) };
        macro_rules! apply_sub {
            ($key:literal, $value:expr) => {
                if let Err(error) = mpv.set_property($key, $value) {
                    tracing::warn!(%error, property = $key, "Could not apply subtitle setting");
                }
            };
        }
        apply_sub!("sub-color", if self.vlc.is_some() { foreground.as_str() } else { self.color.as_str() });
        apply_sub!("sub-bold", s.bold);
        apply_sub!("sub-outline-color", outline.as_str());
        apply_sub!("sub-outline-size", [0., 1.65, 3.5][usize::from(s.outline.min(2))]);
        apply_sub!("sub-border-style", if boxed { "background-box" } else { "outline-and-shadow" });
        apply_sub!("sub-back-color", back.as_str());
        apply_sub!("sub-shadow-offset", if s.shadow && !boxed { f64::from(s.distance.min(2) + 1) } else { 0. });
        apply_sub!("sub-scale-with-window", !s.pixels);
        apply_sub!("sub-scale-by-window", !s.pixels);
        apply_sub!("sub-ass-override", if s.strip_ass { "strip" } else { "no" });
        apply_sub!("sub-codepage", if s.utf8 { "utf-8" } else { "auto" });
    }
}

struct PlayerCore {
    shadow_overlay: Option<String>,
    video_preferences: Option<VideoPreferences>,
    standby: Option<standby::Standby>,
    retired: Vec<standby::Standby>,
    network_cache: Arc<RwLock<NetworkCache>>,
    // Stable address for libmpv until the render context is freed.
    repaint: Option<Box<Sender<()>>>,
    refresh_frame: bool,
    timeline_sub_pos: f64,
    preferred_sub_pos: f64,
    authored_sub_inset: f64,
    mpv: Option<Mpv>,
    render_context: Option<NonNull<mpv_sys::mpv_render_context>>,
    snapshot: SharedSnapshot,
    event_tx: Sender<PlayerEvent>,
    queue: PlaybackQueue,
    active_path: Option<PathBuf>,
    token: u64,
    pending_seek_secs: f64,
    start_offset_secs: f64,
    server_started_stream: bool,
    seek_restart_in_flight: std::time::Instant,
    seek_slot: Arc<(StdMutex<SeekCoalesceSlot>, Condvar)>,
    /// Newest seek target dropped by the 120ms restart gate; the pump
    /// tail restarts at it once the gate opens.
    pending_restart_secs: Option<f64>,
    last_snapshot: Instant,
    last_tracks: Instant,
    last_meter_miss: Option<Instant>,
    last_picture: (i32, i32, i32, i32, i32, i32, bool, i32),
    last_eq_bands: [f32; 10],
    last_audio_effects: valor_core::settings::AudioEffectsSettings,
    matrix_active: bool,
    dovi_filter_applied: bool,
    preferred_audio_lang: String,
    preferred_sub_lang: String,
    subtitles_enabled: bool,
    preferred_audio_device: String,
    last_audio_devices: Instant,
    auto_sub_resolved_path: Option<PathBuf>,
    subtitle_scan: Option<source_options::SubtitleScan>,
    directed_subtitles: Vec<tempfile::NamedTempFile>,
    /// Explicit user track picks for the current item, remembered across
    /// same-item restarts (quality switch, Auto-quality re-open, seek
    /// restart, retry): a restart re-runs mpv's auto-selection from
    /// `alang`/`slang`, which silently undid the user's audio/subtitle
    /// choice — and because the server muxes tracks from the URL params,
    /// a dropped `aid`/`sid` also changed what the stream carried.
    /// Cleared on Open of a new item (and on Stop).
    user_audio_track_id: Option<i64>,
    user_sub_track_id: Option<i64>,
    /// True once the user explicitly turned subtitles off this item;
    /// distinguishes "off by choice" from "nothing picked yet" so
    /// restarts don't resurrect subtitles via the auto-resolve below.
    user_subs_off: bool,
    seek_guard: Arc<Mutex<Option<(u64, f64, Instant)>>>,
    /// Automatic recovery state for load failures (mpv EndFile(ERROR,..)
    /// / loadfile errors): attempts made for `retry_path`, the next
    /// scheduled attempt instant, and whether playback actually started
    /// for the current attempt (a load that never reached FileLoaded).
    retry_count: u8,
    retry_path: Option<PathBuf>,
    next_retry_at: Option<Instant>,
    load_started_at: Instant,
    ever_loaded: bool,
    /// Media time / quality to restore when retrying a server-started
    /// (transcoded) stream whose restart failed mid-seek.
    retry_resume_secs: f64,
    auto: crate::auto_quality::AutoQuality,
    remote: crate::remote::Remote,
    recent_rates: crate::auto_quality::RecentRates,
    /// Netflix-style skip transition (see `SkipTransition`). `None` when
    /// the player is not skipping.
    skip: Option<SkipTransition>,
}

/// Tracks a dispatched seek without changing the user's pause state.
struct SkipTransition {
    token: u64,
    started_at: Instant,
}

unsafe impl Send for PlayerCore {}

// Headless tests exercise the same load, cache and seek paths.
const VIDEO_OUTPUT: &str = if cfg!(test) { "null" } else { "libmpv" };

// The disk ring can evict bytes while mpv still holds timestamped packets.
// Join touching windows only. Seeking across a gap would require a new download.
fn cached_seek_window(
    disk: (f64, f64),
    packets: Option<(f64, f64)>,
    position: f64,
) -> Option<(f64, f64)> {
    match packets {
        Some((start, end)) if start <= disk.1 && end >= disk.0 && disk.1 > disk.0 => {
            Some((start.min(disk.0), end.max(disk.1)))
        }
        Some(window) => Some(window),
        None if disk.1 > disk.0 && position >= disk.0 - 1. && position <= disk.1 + 1. => Some(disk),
        None => None,
    }
}

fn same_packet_window(ranges: &[(f64, f64)], current: f64, target: f64) -> bool {
    // Leave preroll and a second of playable packets beyond the landing.
    ranges.iter().any(|&(a, b)| current >= a && current <= b
        && target >= a + 0.5 && target + 1. <= b)
}

fn supports_random_seek(mpv: &Mpv) -> bool {
    // mpv also reports seekable for a sequential stream with a rolling cache.
    mpv.get_property::<bool>("seekable").unwrap_or(false)
        && !mpv.get_property::<bool>("partially-seekable").unwrap_or(true)
}

fn remote_seek_blocked(
    is_remote: bool,
    server_started: bool,
    zip_stream: bool,
    cache_ranges: bool,
    cached_resume: bool,
    mpv_random_seek: bool,
) -> bool {
    is_remote
        && !server_started
        && !zip_stream
        && !cache_ranges
        && !cached_resume
        && !mpv_random_seek
}

fn preferred_video(tracks: &[(i64, i64)], quality: u8) -> Option<i64> {
    let target = match quality { 1 => 1080, 2 => 720, _ => i64::MAX };
    tracks.iter().copied().filter(|&(id, height)| id > 0 && height > 0)
        .min_by_key(|&(_, height)| (height > target, height.abs_diff(target)))
        .map(|(id, _)| id)
}

impl PlayerService {
    pub fn with_frame_notifications(wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            while rx.recv().is_ok() { wake(); }
        });
        Self::spawn(Some(tx))
    }

    fn create_mpv() -> libmpv2::Result<Mpv> {
        Mpv::with_initializer(|init| {
            init.set_option("volume-max", crate::MAX_VOLUME as i64)?;
            init.set_option("vo", VIDEO_OUTPUT)?;
            #[cfg(test)]
            init.set_option("ao", "null")?;
            init.set_option("terminal", false)?;
            // EOF must reach EndFile so the queue can advance or close.
            init.set_option("keep-open", "no")?;
            let _ = init.set_option("hwdec", "auto-safe");
            let _ = init.set_option("hwdec-codecs", "all");
            let _ = init.set_option("vd-lavc-film-grain", "yes");
            let _ = init.set_option("vd-lavc-dr", "yes");
            // On macOS, mpv's PBO uploads and LIBASS glyph atlas packing can
            // reuse stale glyphs or show noise rectangles across subtitle cues
            // under Apple's OpenGL translator. Keep direct flat RGBA uploads.
            #[cfg(target_os = "macos")]
            {
                let _ = init.set_option("opengl-pbo", "no");
                let _ = init.set_option("force-rgba-osd-rendering", "yes");
            }
            let _ = init.set_option("fbo-format", "rgba16f");
            // Start small until load_path selects local or configured network limits.
            let _ = init.set_option("demuxer-max-bytes", "32MiB");
            let _ = init.set_option("demuxer-max-back-bytes", "8MiB");
            let _ = init.set_option("scale", "bilinear");
            let _ = init.set_option("dscale", "bilinear");
            let _ = init.set_option("deband", "no");
            let _ = init.set_option("dither-depth", "auto");
            let _ = init.set_option("dither", "fruit");
            let _ = init.set_option("tone-mapping", "bt.2446a");
            let _ = init.set_option("hdr-compute-peak", "no");
            let _ = init.set_option("hdr-contrast-recovery", 0.3_f64);
            let _ = init.set_option("hdr-peak-percentile", 99.995_f64);
            let _ = init.set_option("hdr-reference-white", 203.0_f64);
            // Colour management per actual output surface:
            // - embedded libmpv renders into an egui glow FBO (SDR, sRGB-ish,
            //   rgba16f). Pinning target-prim=bt.709 + no hint is CORRECT here
            //   and keeps macOS/Windows/Linux identical — mpv tonemaps PQ/HLG
            //   and BT.2020 gamut into this surface itself.
            // - Do NOT enable target-colorspace-hint: with libmpv that asks
            //   the *window* for its primaries, which is wrong for an FBO and
            //   caused washed/dark HDR on some setups.
            let _ = init.set_option("target-colorspace-hint", "no");
            let _ = init.set_option("target-prim", "bt.709");
            let _ = init.set_option("target-trc", "bt.709");
            // Gamut mapping beyond simple clip: perceptual keeps saturated
            // HDR colours from clipping to neon on SDR screens.
            let _ = init.set_option("gamut-mapping-mode", "perceptual");
            let _ = init.set_option("gamut-warning", "no");
            // Deband only matters on gradients; keep on (cheap in gpu-next)
            // but it is disabled automatically for Dolby Vision below.
            // Cross-platform cache dirs (was LOCALAPPDATA-only → shaders
            // recompiled every launch on macOS/Linux).
            {
                let cache_root = valor_cache_root();
                let shader_dir = cache_root.join("mpv-shaders");
                let icc_dir = cache_root.join("icc-cache");
                let _ = std::fs::create_dir_all(&shader_dir);
                let _ = std::fs::create_dir_all(&icc_dir);
                let _ = init.set_option("gpu-shader-cache-dir", shader_dir.to_string_lossy().as_ref());
                let _ = init.set_option("icc-cache-dir", icc_dir.to_string_lossy().as_ref());
            }
            let _ = init.set_option("slang", "en,eng,English,ko,kor");
            let _ = init.set_option("sub-auto", "fuzzy");
            let _ = init.set_option("subs-fallback", "yes");
            let _ = init.set_option("subs-with-matching-audio", "yes");
            let _ = init.set_option("sub-visibility", "yes");
            let _ = init.set_option("embeddedfonts", "no");
            let _ = init.set_option("sub-font-provider", "auto");
            // Strip all format-embedded ASS/SSA styling, sizes, colors, and
            // coordinates so player subtitle settings always win.
            let _ = init.set_option("sub-ass-override", "strip");
            // Anchor subtitle size and aspect to the window rather than the video
            // so Fit, Fill (panscan), Zoom, and Stretch (keepaspect=no) never
            // resize, shift, or distort subtitles.
            let _ = init.set_option("sub-ass-scale-with-window", "yes");
            let _ = init.set_option("sub-scale-with-window", "yes");
            let _ = init.set_option("sub-scale-by-window", "yes");
            let _ = init.set_option("sub-ass-use-video-data", "none");
            let _ = init.set_option("blend-subtitles", "no");
            let _ = init.set_option("stretch-dvd-subs", "no");
            let _ = init.set_option("stretch-image-subs-to-screen", "no");
            let _ = init.set_option("image-subs-video-resolution", "no");
            let _ = init.set_option("sub-ass-force-margins", "yes");
            let _ = init.set_option("sub-use-margins", "yes");
            // Drive vertical lift with sub-pos (works for SRT, ASS, and bitmap/PGS
            // subtitles) and keep sub-margin-y at 0 to avoid double-offsetting SRT.
            let _ = init.set_option("sub-margin-y", 0_i64);
            let _ = init.set_option("sub-pos", sub_pos_from_margin_y(106));
            let _ = init.set_option("stop-screensaver", "yes");
            let _ = init.set_option("video-sync", "audio");
            let _ = init.set_option("cache", "yes");
            let _ = init.set_option("cache-secs", 120.0_f64);
            init.set_option("cache-pause", "yes")?;
            init.set_option("cache-pause-initial", "yes")?;
            let _ = init.set_option("cache-pause-wait", 0.5_f64);
            // The rolling cache lives upstream. Avoid mpv's unbounded second copy.
            let _ = init.set_option("cache-on-disk", "no");
            let _ = init.set_option("demuxer-readahead-secs", 30.0_f64);
            // Cold Valor Share transcodes can take several seconds before
            // the first byte arrives (ffmpeg startup + first segment).
            // 20s aborted those opens with mpv error -13
            // (MPV_ERROR_LOADING_FAILED) — "raw 13". 60s covers cold starts
            // while still failing genuinely dead servers in good time.
            let _ = init.set_option("network-timeout", 60.0_f64);
            let _ = init.set_option("demuxer-seekable-cache", "yes");
            let _ = init.set_option("audio-buffer", 0.2_f64);
            let _ = init.set_option("af", AUDIO_METER);
            let _ = init.set_option("hr-seek", "no");
            let _ = init.set_option("hr-seek-framedrop", "yes");
            Ok(())
        })
    }

    pub fn spawn(repaint: Option<Sender<()>>) -> Self {
        let (event_tx, events) = unbounded();
        let snapshot = Arc::new(RwLock::new(PlayerSnapshot::default()));
        let mpv = Self::create_mpv();
        let mpv = match mpv {
            Ok(mpv) => {
                let _ = mpv.observe_property("time-pos", Format::Double, 1);
                let _ = mpv.observe_property("duration", Format::Double, 2);
                Some(mpv)
            }
            Err(error) => {
                let _ = event_tx.send(PlayerEvent::Fatal(format!(
                    "libmpv initialization failed: {error}"
                )));
                None
            }
        };
        let mut initial_devices = Vec::new();
        let mut initial_device = "auto".to_string();
        if let Some(ref m) = mpv {
            initial_devices = read_audio_devices(m);
            if let Ok(cur) = m.get_property::<String>("audio-device") {
                if !cur.trim().is_empty() {
                    initial_device = cur;
                }
            }
        }
        {
            let mut snap = snapshot.write();
            snap.audio_devices = initial_devices;
            snap.audio_device = initial_device;
        }
        let seek_guard = Arc::new(Mutex::new(None));
        let network_cache = Arc::new(RwLock::new(NetworkCache::default()));
        let seek_slot = Arc::new((StdMutex::new(SeekCoalesceSlot::default()), Condvar::new()));
        let core = PlayerCore {
            video_preferences: None,
            shadow_overlay: None,
            seek_slot: Arc::clone(&seek_slot),
            standby: None,
            retired: Vec::new(),
            network_cache: network_cache.clone(),
            mpv,
            render_context: None,
            repaint: repaint.map(Box::new),
            refresh_frame: true,
            timeline_sub_pos: sub_pos_from_margin_y(106),
            preferred_sub_pos: 100.,
            authored_sub_inset: 0.,
            snapshot: Arc::clone(&snapshot),
            event_tx,
            queue: PlaybackQueue::default(),
            active_path: None,
            token: 0,
            pending_seek_secs: 0.0,
            start_offset_secs: 0.0,
            server_started_stream: false,
            seek_restart_in_flight: Instant::now() - std::time::Duration::from_secs(10),
            pending_restart_secs: None,
            last_snapshot: Instant::now(),
            last_tracks: Instant::now(),
            last_meter_miss: None,
            last_picture: (0, 0, 0, 0, 0, 0, false, 0),
            last_eq_bands: [0.; 10],
            last_audio_effects: valor_core::settings::AudioEffectsSettings::default(),
            matrix_active: false,
            dovi_filter_applied: false,
            preferred_audio_lang: "eng".to_string(),
            preferred_sub_lang: "eng".to_string(),
            subtitles_enabled: true,
            preferred_audio_device: "auto".to_string(),
            last_audio_devices: Instant::now(),
            auto_sub_resolved_path: None,
            subtitle_scan: None,
            directed_subtitles: Vec::new(),
            user_audio_track_id: None,
            user_sub_track_id: None,
            user_subs_off: false,
            seek_guard: Arc::clone(&seek_guard),
            retry_count: 0,
            retry_path: None,
            next_retry_at: None,
            load_started_at: Instant::now(),
            ever_loaded: false,
            retry_resume_secs: 0.0,
            auto: Default::default(),
            remote: Default::default(),
            recent_rates: Default::default(),
            skip: None,
        };
        let core = Arc::new(Mutex::new(core));
        let worker_core = Arc::clone(&core);
        let worker_slot = Arc::clone(&seek_slot);
        let _ = std::thread::Builder::new()
            .name("valor-seek-coalescer".into())
            .spawn(move || {
                loop {
                    {
                        let (lock, cv) = &*worker_slot;
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.pending.is_none() && !guard.shutdown {
                            guard = match cv.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if guard.shutdown {
                            break;
                        }
                        if let Some(delay) = guard.delay() {
                            if cv.wait_timeout(guard, delay).is_err() { return; }
                            continue;
                        }
                    }
                    // Take the newest request only after the decoder becomes available.
                    let mut core = worker_core.lock();
                    let next = {
                        let Ok(mut slot) = worker_slot.0.lock() else { return };
                        if slot.shutdown { return; }
                        if slot.delay().is_some() { continue; }
                        slot.burst_start = None;
                        slot.pending.take()
                    };
                    if let Some((token, target)) = next {
                        let cmd = match target {
                            PendingSeekTarget::Absolute { seconds, exact } => {
                                PlayerCommand::Seek { token, seconds, exact }
                            }
                            PendingSeekTarget::SkipAbsolute { seconds, exact } => {
                                PlayerCommand::Skip { token, seconds, exact }
                            }
                        };
                        let _ = core.handle_command(cmd);
                    }
                }
            });
        // Serialize mpv track operations away from the render thread. A slow
        // demuxer must not block the UI while it changes its selected streams.
        let (track_tx, track_rx) = std::sync::mpsc::channel::<(PlayerCommand, Arc<Mutex<TrackChange>>)>();
        let decoder = Arc::downgrade(&core);
        let _ = std::thread::Builder::new().name("valor-tracks".into()).spawn(move || {
            while let Ok((cmd, state)) = track_rx.recv() {
                let Some(core) = decoder.upgrade() else {break};
                let mut core = core.lock();
                if state.lock().token != core.token {state.lock().finished=Some((Instant::now(),false));continue}
                let result = core.handle_command(cmd);
                core.last_tracks = Instant::now() - Duration::from_millis(260);
                state.lock().finished = Some((Instant::now(), result.is_ok()));
            }
        });
        Self {
            track_tx, track_status:Mutex::new(None),
            network_cache,
            open_generation: Arc::new(AtomicU64::new(0)),
            core,
            events,
            snapshot,
            seek_slot,
            seek_guard,
        }
    }

    pub fn set_video_preferences(&self, prefs: VideoPreferences) {
        let mut core = self.core.lock();
        if core.shadow_overlay.take().is_some() {
            if let Some(mpv) = &core.mpv { shadow::clear(mpv); }
        }
        core.preferred_sub_pos = [100., 50., 0.][usize::from(prefs.style.position.min(2))];
        if let Some(mpv) = core.mpv.as_ref() {
            prefs.apply(mpv);
            apply_deband(mpv, prefs.source.postprocess, core.last_picture.6, core.dovi_filter_applied);
            let pos = subtitle_position(core.preferred_sub_pos, core.timeline_sub_pos, core.authored_sub_inset);
            if let Err(error) = mpv.set_property("sub-pos", pos) {
                tracing::warn!(%error, token = core.token, "Could not position subtitles");
            }
            let output = prefs.vlc.unwrap_or_default();
            let limit = f64::from(output.max_volume);
            if mpv.get_property::<f64>("volume").is_ok_and(|v| v > limit) {
                if let Err(error) = mpv.set_property("volume", limit) {
                    tracing::warn!(%error, token = core.token, "Could not lower playback volume");
                }
            }
            if let Err(error) = mpv.set_property("volume-max", limit) {
                tracing::warn!(%error, token = core.token, "Could not set volume limit");
            }
        }
        core.preferred_audio_lang.clone_from(&prefs.audio);
        core.preferred_sub_lang.clone_from(&prefs.subtitles);
        core.subtitles_enabled = prefs.show_subtitles;
        if !prefs.collect_stats {
            core.snapshot.write().diagnostics = None;
        }
        core.video_preferences = Some(prefs);
    }

    pub fn set_network_cache(&self, config: NetworkCache) {
        let config = config.normalized();
        if *self.network_cache.read() != config {
            *self.network_cache.write() = config;
        }
    }

    pub fn track_feedback(&self,token:u64,waiting:bool)->Option<(&'static str,bool)> {
        let mut slot=self.track_status.lock();
        let status=slot.as_ref()?.lock();
        if status.token==token {
            match status.finished {
                None => return Some((status.label,true)),
                Some((at,false)) if at.elapsed()<Duration::from_secs(3)=>return Some(("Track unavailable",false)),
                Some((_,true)) if waiting || status.started.elapsed()<Duration::from_millis(350)=>return Some((status.label,true)),
                _=>{}
            }
        }
        drop(status);
        *slot=None;
        None
    }

    pub fn send(&self, command: PlayerCommand) -> Result<(), String> {
        if matches!(&command, PlayerCommand::Seek { .. } | PlayerCommand::SeekRel { .. }
            | PlayerCommand::Skip { .. } | PlayerCommand::SkipRel { .. })
            && self.snapshot.read().seek_blocked
        {
            return Ok(());
        }
        match command {
            PlayerCommand::Open {
                mut paths,
                start_index,
                start_position_secs,
                origin,
                server_started,
            } => {
                // File dialogs, IPC and queues can bypass the network link detector.
                for path in &mut paths {
                    if let Some(file) = path.to_str().and_then(crate::remote_zip::pixeldrain_file) {
                        *path = PathBuf::from(file);
                    }
                }
                let generation = self.open_generation.clone();
                let ticket = generation.fetch_add(1, AtomicOrdering::AcqRel).wrapping_add(1);
                if let Some(path) = paths.get(start_index).cloned() {
                    let title = if is_remote_stream_path(&path) {
                        clean_remote_media_title(&display_name_from_url(&path.to_string_lossy()))
                    } else {
                        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    };
                    let mut snap = self.snapshot.write();
                    snap.state = PlaybackState::Loading;
                    snap.error_message = None;
                    snap.seek_blocked = is_remote_stream_path(&path);
                    snap.buffered_seek = None;
                    snap.queued_range = None;
                    snap.cache_pause = None;
                    snap.ram_ranges.clear(); snap.disk_ranges.clear();
                    snap.transfer = None;
                    snap.zip_connections = None;
                    snap.range_stats = None;
                    snap.path = Some(path);
                    snap.title = Some(title);
                    snap.position_secs = start_position_secs.max(0.0);
                    snap.duration_secs = 0.0;
                    snap.start_offset_secs = if server_started { start_position_secs.max(0.0) } else { 0.0 };
                    snap.server_started_stream = server_started;
                    snap.tracks.clear();
                }
                *self.seek_guard.lock() = None;
                let (lock, _) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.pending = None;
                }
                let core = Arc::clone(&self.core);
                std::thread::Builder::new()
                    .name("valor-player-open".into())
                    .spawn(move || {
                        let mut core = core.lock();
                        if generation.load(AtomicOrdering::Acquire) != ticket { return; }
                        let result = core.handle_command(PlayerCommand::Open {
                            paths,
                            start_index,
                            start_position_secs,
                            origin,
                            server_started,
                        });
                        if let Err(error) = result {
                            if generation.load(AtomicOrdering::Acquire) == ticket {
                                let mut snap = core.snapshot.write();
                                snap.token = core.token;
                                snap.state = PlaybackState::Error;
                                snap.error_message = Some(error);
                            }
                        }
                    })
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            PlayerCommand::Seek { token, seconds, exact } => {
                let (target, remote) = {
                    let mut snap = self.snapshot.write();
                    if snap.token == token {
                        let dur = snap.duration_secs.max(0.0);
                        let clamped = seconds.max(0.0);
                        let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
                        let target = snap.seek_target(target);
                        snap.position_secs = target;
                        snap.cache_pause = None;
                        snap.queued_range = None;
                        let remote = snap.path.as_deref().is_some_and(is_remote_stream_path);
                        snap.seek_in_progress |= remote;
                        (target, remote)
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.schedule_skip(token, remote, Instant::now());
                    let target = if remote {
                        PendingSeekTarget::SkipAbsolute { seconds: target, exact }
                    } else {
                        PendingSeekTarget::Absolute { seconds: target, exact }
                    };
                    guard.pending = Some((token, target));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::SeekRel { token, seconds } => {
                let (target, remote) = {
                    let mut snap = self.snapshot.write();
                    if snap.token == token {
                        let dur = snap.duration_secs.max(0.0);
                        let base = self
                            .seek_guard
                            .lock()
                            .filter(|(gt, _, ts)| *gt == token && ts.elapsed().as_millis() < 1200)
                            .map(|(_, pos, _)| pos)
                            .unwrap_or(snap.position_secs);
                        let clamped = (base + seconds).max(0.0);
                        let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
                        let target = snap.seek_target(target);
                        snap.position_secs = target;
                        snap.cache_pause = None;
                        snap.queued_range = None;
                        let remote = snap.path.as_deref().is_some_and(is_remote_stream_path);
                        snap.seek_in_progress |= remote;
                        (target, remote)
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.schedule_skip(token, remote, Instant::now());
                    let target = if remote {
                        PendingSeekTarget::SkipAbsolute { seconds: target, exact: false }
                    } else {
                        PendingSeekTarget::Absolute { seconds: target, exact: false }
                    };
                    guard.pending = Some((token, target));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::Skip { token, seconds, exact } => {
                let (target, remote) = {
                    let mut snap = self.snapshot.write();
                    if snap.token == token {
                        let dur = snap.duration_secs.max(0.0);
                        let clamped = seconds.max(0.0);
                        let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
                        let target = snap.seek_target(target);
                        snap.position_secs = target;
                        snap.cache_pause = None;
                        snap.queued_range = None;
                        // Keep the requested playhead position until the seek settles.
                        snap.seek_in_progress = true;
                        (target, snap.path.as_deref().is_some_and(is_remote_stream_path))
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.schedule_skip(token, remote, Instant::now());
                    guard.pending = Some((token, PendingSeekTarget::SkipAbsolute { seconds: target, exact }));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::SkipRel { token, seconds } => {
                let (target, remote) = {
                    let mut snap = self.snapshot.write();
                    if snap.token == token {
                        let dur = snap.duration_secs.max(0.0);
                        let base = self
                            .seek_guard
                            .lock()
                            .filter(|(gt, _, ts)| *gt == token && ts.elapsed().as_millis() < 1200)
                            .map(|(_, pos, _)| pos)
                            .unwrap_or(snap.position_secs);
                        let clamped = (base + seconds).max(0.0);
                        let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
                        let target = snap.seek_target(target);
                        snap.position_secs = target;
                        snap.cache_pause = None;
                        snap.queued_range = None;
                        snap.seek_in_progress = true;
                        (target, snap.path.as_deref().is_some_and(is_remote_stream_path))
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.schedule_skip(token, remote, Instant::now());
                    guard.pending = Some((token, PendingSeekTarget::SkipAbsolute { seconds: target, exact: true }));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::Stop { .. } | PlayerCommand::Shutdown => {
                if let PlayerCommand::Stop { token } = &command {
                    if *token != self.snapshot.read().token {return Ok(());}
                }
                let ticket = self.open_generation.fetch_add(1, AtomicOrdering::AcqRel).wrapping_add(1);
                *self.seek_guard.lock() = None;
                self.snapshot.write().seek_in_progress = false;
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.pending = None;
                    if matches!(command, PlayerCommand::Shutdown) {
                        guard.shutdown = true;
                        cv.notify_all();
                    }
                }
                if matches!(command, PlayerCommand::Stop { .. }) {
                    // Don't block the UI behind a network open. Its token may
                    // have advanced by the time the decoder lock is released.
                    *self.snapshot.write() = PlayerSnapshot::default();
                    let core = self.core.clone();
                    let generation = self.open_generation.clone();
                    std::thread::Builder::new().name("valor-stop".into()).spawn(move || {
                        let mut core = core.lock();
                        if generation.load(AtomicOrdering::Acquire) == ticket {
                            let token = core.token;
                            let _ = core.handle_command(PlayerCommand::Stop {token});
                        }
                    }).map_err(|e|e.to_string())?;
                    return Ok(());
                }
                self.core.lock().handle_command(command)
            }
            cmd @ (PlayerCommand::SelectTrack {..} | PlayerCommand::DisableSubtitles {..} | PlayerCommand::LoadSubtitle {..}) => {
                let (token,label)=match &cmd {
                    PlayerCommand::SelectTrack{token,kind,..} if kind=="audio" => (*token,"Switching audio…"),
                    PlayerCommand::SelectTrack{token,..}|PlayerCommand::DisableSubtitles{token}|PlayerCommand::LoadSubtitle{token,..} => (*token,"Updating subtitles…"),
                    _=>unreachable!()
                };
                if self.snapshot.read().token!=token {return Ok(())}
                let state=Arc::new(Mutex::new(TrackChange{token,started:Instant::now(),label,finished:None}));
                self.track_tx.send((cmd,state.clone())).map_err(|_|"Track service unavailable".to_owned())?;
                *self.track_status.lock()=Some(state);
                Ok(())
            }
            other => self.core.lock().handle_command(other),
        }
    }

    pub fn set_zip_disk_ahead(&self, token: u64, seconds: f64) {
        let Some(mut core) = self.core.try_lock() else {
            return;
        };
        if core.token == token {
            core.remote.zip_disk_ahead = if seconds.is_finite() && seconds > 0.0 {
                seconds
            } else {
                0.0
            };
        }
    }

    pub fn update_zip_buffer(&self, token: u64, until_skip: Option<f64>) {
        let Some(mut core) = self.core.try_lock() else { return };
        if core.token != token || core.remote.zip_buffer.is_none() { return; }
        let config = *self.network_cache.read();
        let seconds = zip_ahead_seconds(config, until_skip, core.queue.items.len() > 1);
        if core.remote.zip_buffer != Some((config, seconds)) {
            let PlayerCore { mpv, remote, standby, .. } = &mut *core;
            if let Some(mpv) = mpv.as_ref() {
                configure_zip_buffer(mpv, config, seconds);
                if let Some(s) = standby {
                    let (_, ahead, _) = crate::remote_zip::ram_budget(config);
                    let _ = mpv.set_property("demuxer-max-bytes", i64::from(ahead-s.reserved(ahead))*1_048_576);
                }
                remote.zip_buffer = Some((config, seconds));
                remote.apply_wait(mpv, until_skip.unwrap_or_default(), 0.);
            }
        }
    }

    pub fn update_disk_outro(&self, token: u64, outro_secs: Option<f64>) {
        let Some(core) = self.core.try_lock() else { return };
        if core.token != token {
            return;
        }
        if let Some(cache) = &core.remote.disk {
            cache.set_outro_secs(outro_secs);
        }
    }

    pub fn pump(&self) {
        if let Some(mut core) = self.core.try_lock() { core.pump(); }
    }

    pub fn switch_quality(&self, path: PathBuf) -> bool {
        let mut core = self.core.lock();
        let Some(old) = core.active_path.as_ref() else {
            return false;
        };
        let url = path.to_string_lossy();
        if !url.contains("/api/valor/stream/")
            || old.to_string_lossy().split('?').next() != url.split('?').next()
        {
            return false;
        }
        core.request_switch(path, SwitchMode::Manual);
        true
    }

    pub fn recent_bandwidth(&self, url: &str) -> Option<u32> {
        self.core.try_lock()?.recent_rates.get(url, Instant::now())
    }

    /// Apply a short-lived hint only to the peer and rendition being played.
    pub fn encoder_slow(&self, base: &str, height: u32) {
        let mut core = self.core.lock();
        let Some(path) = core.active_path.as_ref() else { return };
        let url = path.to_string_lossy();
        if url.strip_prefix(base.trim_end_matches('/')).is_some_and(|s| s.starts_with("/api/valor/stream/"))
            && quality_token_of(&url).as_deref() == Some("auto")
            && stream_track_index_of(&url, "rung").map(|v| v as u32).unwrap_or(720).min(auto_ceiling(&url)) == height {
            core.auto.encoder_slow(Instant::now());
        }
    }

    /// Discard observations from the previous network. Rebase active
    /// playback too, so a retry after DHCP renewal uses the new address.
    pub fn network_changed(&self, rebase: Option<(&str, &str)>) {
        let mut core = self.core.lock();
        core.auto = Default::default();
        core.snapshot.write().measured_bw_kbps = 0;
        core.remote.switch=None;
        core.recent_rates = Default::default();
        let Some((old, new)) = rebase else { return };
        let mut queue_changed = false;
        for entry in &mut core.queue.items {
            if let Some(path) = rebase_valor_path(&entry.path, old, new) {
                entry.path = path;
                queue_changed = true;
            }
        }
        if queue_changed { core.publish_queue(); }
        let Some(path) = core.active_path.as_deref().and_then(|p| rebase_valor_path(p, old, new)) else { return };
        core.active_path = Some(path.clone());
        let (state, position) = {
            let mut snap = core.snapshot.write();
            snap.path = Some(path);
            (snap.state, snap.position_secs)
        };
        if core.next_retry_at.is_some() {
            core.next_retry_at = Some(Instant::now());
        } else if matches!(state, PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading) {
            // mpv still holds the old playlist origin, even when the local
            // queue URL is updated. Leave deliberately paused media paused.
            let resume = position.max(core.start_offset_secs).max(core.pending_seek_secs);
            core.restart_at_media_time(resume);
        }
    }

    pub fn events(&self) -> &Receiver<PlayerEvent> {
        &self.events
    }

    pub fn snapshot(&self) -> SharedSnapshot {
        Arc::clone(&self.snapshot)
    }

    pub fn audio_devices(&self) -> (Vec<PlayerAudioDevice>, String) {
        let core = self.core.lock();
        if let Some(ref mpv) = core.mpv {
            let devs = read_audio_devices(mpv);
            let cur = mpv
                .get_property::<String>("audio-device")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| core.preferred_audio_device.clone());
            let mut snap = core.snapshot.write();
            if !devs.is_empty() {
                snap.audio_devices = devs;
            }
            snap.audio_device = cur.clone();
            return (snap.audio_devices.clone(), cur);
        }
        let snap = core.snapshot.read();
        (snap.audio_devices.clone(), snap.audio_device.clone())
    }

    pub fn video_tracks(&self) -> Vec<crate::PlayerTrack> {
        self.core.lock().mpv().map(|mpv| read_tracks(mpv, true)).unwrap_or_default()
    }

    pub fn preferred_video_track(&self, quality: u8) -> Option<i64> {
        let core = self.core.lock();
        let mpv = core.mpv.as_ref()?;
        let count = mpv.get_property::<i64>("track-list/count").ok()?.clamp(0, 4096);
        let mut tracks = Vec::new();
        for i in 0..count {
            let key = |field: &str| format!("track-list/{i}/{field}");
            if mpv.get_property::<String>(&key("type")).as_deref().ok() != Some("video")
                || mpv.get_property::<bool>(&key("albumart")).unwrap_or(false)
                || mpv.get_property::<bool>(&key("image")).unwrap_or(false)
                || mpv.get_property::<bool>(&key("external")).unwrap_or(false) { continue; }
            if let (Ok(id), Ok(height)) = (mpv.get_property::<i64>(&key("id")), mpv.get_property::<i64>(&key("demux-h"))) {
                tracks.push((id, height));
            }
        }
        if tracks.len() < 2 { return None; }
        preferred_video(&tracks, quality)
    }

    pub fn select_video_track(&self, id: i64) -> Result<(), String> {
        self.core.lock().mpv()?.set_property("vid", id).map_err(|e| e.to_string())
    }

    pub fn set_deinterlace(&self, enabled: bool) -> Result<(), String> {
        let mut core = self.core.lock();
        let method = core.video_preferences.as_ref().map_or(0, |p| p.layout.deinterlace_method);
        apply_deinterlace(core.mpv()?, if enabled { 1 } else { 2 }, method)
    }

    pub fn record_stream(&self, path: Option<&std::path::Path>) -> Result<(), String> {
        let path = path.unwrap_or_else(|| std::path::Path::new("")).to_string_lossy();
        self.core.lock().mpv()?.set_property("stream-record", path.as_ref()).map_err(|e| e.to_string())
    }

    pub fn save_video_thumbnail(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut core = self.core.lock();
        core.mpv().and_then(|mpv| {
            mpv.command("screenshot-to-file", &[&path.to_string_lossy(), "video"])
                .map_err(|error| error.to_string())
        })
    }

    pub fn render_bridge(&self) -> RenderBridge {
        RenderBridge {
            core: Arc::clone(&self.core),
        }
    }

    pub fn ensure_render_context(&self) -> Result<(), String> {
        self.core.lock().ensure_render_context()
    }

    pub fn shutdown(&mut self, _timeout: std::time::Duration) {
        self.core.lock().shutdown();
    }
}

impl Drop for PlayerService {
    fn drop(&mut self) {
        let (lock, cv) = &*self.seek_slot;
        if let Ok(mut guard) = lock.lock() {
            guard.pending = None;
            guard.shutdown = true;
            cv.notify_all();
        }
        self.core.lock().shutdown();
    }
}

impl RenderBridge {
    /// A busy decoder leaves the caller's previous framebuffer untouched.
    pub fn render_frame(&self, fbo: i32, width: i32, height: i32, cached: bool) -> Result<bool, String> {
        if width <= 0 || height <= 0 { return Ok(false); }
        let Some(mut core) = self.core.try_lock() else { return Ok(false) };
        core.render_frame(fbo, width, height, cached)
    }
}

impl PlayerCore {
    fn mpv(&mut self) -> Result<&mut Mpv, String> {
        self.mpv
            .as_mut()
            .ok_or_else(|| "libmpv is unavailable".to_owned())
    }

    fn handle_command(&mut self, command: PlayerCommand) -> Result<(), String> {
        if matches!(command, PlayerCommand::Shutdown) {
            self.shutdown();
            return Ok(());
        }
        let active_token = self.snapshot.read().token;
        match &command {
            PlayerCommand::Seek { token, .. } | PlayerCommand::SeekRel { token, .. }
            | PlayerCommand::Skip { token, .. } | PlayerCommand::SkipRel { token, .. }
                if *token == active_token => self.remote.seek(),
            PlayerCommand::SelectTrack{..}|PlayerCommand::DisableSubtitles{..}|PlayerCommand::LoadSubtitle{..}=>self.remote.switch=None,
            PlayerCommand::Open{..}|PlayerCommand::Stop{..}|PlayerCommand::Shutdown=>self.remote=Default::default(),
            _=>{}
        }
        if matches!(command, PlayerCommand::Open { .. } | PlayerCommand::Stop { .. }) {
            self.retire_standby();
        }
        let queue_changed = matches!(
            command,
            PlayerCommand::Open { .. }
                | PlayerCommand::Stop { .. }
                | PlayerCommand::Next { .. }
                | PlayerCommand::Prev { .. }
                | PlayerCommand::JumpTo { .. }
                | PlayerCommand::JumpToQueue { .. }
                | PlayerCommand::Enqueue { .. }
                | PlayerCommand::ClearQueue { .. }
                | PlayerCommand::RemoveQueueItem { .. }
                | PlayerCommand::MoveQueueItem { .. }
                | PlayerCommand::SetShuffle { .. }
                | PlayerCommand::SetRepeat { .. }
        );
        match command {
            PlayerCommand::Open {
                paths,
                start_index,
                start_position_secs,
                origin: _,
                server_started,
            } => {
                let Some(path) = paths.get(start_index).cloned() else {
                    return Err("Open request contains no playable path".into());
                };
                self.token = self.token.saturating_add(1);
                // A new item cancels any in-flight skip transition.
                self.skip = None;
                // Only create GL resources on the thread with the current context.
                self.pending_restart_secs = None;
                let queue_items = paths
                    .into_iter()
                    .enumerate()
                    .map(|(index, path)| {
                        let title = if is_remote_stream_path(&path) {
                            clean_remote_media_title(&display_name_from_url(&path.to_string_lossy()))
                        } else {
                            path.file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        };
                        QueueItem {
                            id: format!("{}:{index}", self.token),
                            fingerprint: String::new(),
                            path,
                            title,
                            duration_secs: None,
                        }
                    })
                    .collect();
                let defaults = self.video_preferences.as_ref().and_then(|p| p.vlc);
                let shuffle = defaults.map_or(self.queue.shuffle, |p| p.shuffle);
                self.queue.set_shuffle(false);
                self.queue.replace(queue_items, start_index);
                self.queue.set_shuffle(shuffle);
                if !is_remote_stream_path(&path) && !path.is_file() {
                    self.active_path = Some(path.clone());
                    self.retry_count = 0;
                    self.retry_path = None;
                    self.next_retry_at = None;
                    let title = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.halt_decoder_on_error();
                    *self.snapshot.write() = PlayerSnapshot {
                        token: self.token,
                        state: PlaybackState::Error,
                        path: Some(path.clone()),
                        title: Some(title),
                        error_message: Some(
                            "That file or stream could not be found.".into(),
                        ),
                        ..PlayerSnapshot::default()
                    };
                    let _ = self.event_tx.send(PlayerEvent::LoadFailed {
                        token: self.token,
                        path,
                        reason: "File not found".into(),
                        recoverable: true,
                    });
                } else {
                    if is_remote_stream_path(&path) {self.remote.open(self.token);}
                    self.start_offset_secs = if server_started { start_position_secs.max(0.0) } else { 0.0 };
                    self.server_started_stream = server_started;
                    self.auto = Default::default();
                    // Original/direct streams ignore `t` server-side, so the
                    // client must apply the resume seek after FileLoaded;
                    // transcoded sessions start at the offset themselves.
                    // Always let FileLoaded apply the resume seek unless `load_path`
                    // confirmed `mpv.set_property("start", ...)` succeeded.
                    let is_original = quality_token_of(&path.to_string_lossy())
                        .map(|q| q.eq_ignore_ascii_case("original"))
                        .unwrap_or(false);
                    self.pending_seek_secs = if server_started && !is_original {
                        0.0
                    } else {
                        start_position_secs.max(0.0)
                    };
                    // A fresh Open (new item, episode hop, quality switch
                    // from the shell) starts track selection clean: the
                    // shell re-applies saved per-file prefs via
                    // SelectTrack, and mpv alang/slang covers the rest.
                    self.user_audio_track_id = None;
                    self.user_sub_track_id = None;
                    self.user_subs_off = false;
                    self.auto_sub_resolved_path = None;
                    let audio_lang = self.preferred_audio_lang.clone();
                    let sub_lang = self.preferred_sub_lang.clone();
                    let subs_on = self.subtitles_enabled;
                    let audio_dev = self.preferred_audio_device.clone();
                    let PlayerCore {
                        mpv,
                        active_path,
                        remote,
                        snapshot,
                        event_tx,
                        ..
                    } = self;
                    let load_result = match mpv.as_mut() {
                        Some(mpv) => load_path(
                            mpv,
                            self.video_preferences.as_ref(),
                            active_path,
                            remote,
                            *self.network_cache.read(),
                            snapshot,
                            event_tx,
                            self.token,
                            path.clone(),
                            start_position_secs,
                            &audio_lang,
                            &sub_lang,
                            subs_on,
                            &audio_dev,
                        ),
                        None => Err("libmpv is unavailable".to_owned()),
                    };
                    if let Err(_reason) = load_result {
                        // Synchronous loadfile failure: schedule through
                        // the same retry engine as async EndFile errors
                        // (remote cold transcodes get fresh attempts).
                        self.active_path = Some(path);
                        self.load_started_at = Instant::now();
                        self.ever_loaded = false;
                        self.handle_load_failure(-13, "");
                    } else {
                        self.load_started_at = Instant::now();
                        self.ever_loaded = false;
                        self.retry_count = 0;
                        self.retry_path = None;
                        self.next_retry_at = None;
                    }
                }
            }
            PlayerCommand::Play { token } if token == active_token => {
                let mpv = self.mpv()?;
                mpv.set_property("pause", false).map_err(|e| e.to_string())?;
                self.refresh_frame = true;
                if let Some(tx) = &self.repaint { let _ = tx.try_send(()); }
                self.snapshot.write().state = PlaybackState::Playing;
                let _ = self.event_tx.send(PlayerEvent::StateChanged {
                    token,
                    state: PlaybackState::Playing,
                });
            }
            PlayerCommand::Pause { token } if token == active_token => {
                let mpv = self.mpv()?;
                mpv.set_property("pause", true).map_err(|e| e.to_string())?;
                self.refresh_frame = true;
                if let Some(tx) = &self.repaint { let _ = tx.try_send(()); }
                self.snapshot.write().state = PlaybackState::Paused;
                let _ = self.event_tx.send(PlayerEvent::StateChanged {
                    token,
                    state: PlaybackState::Paused,
                });
            }
            PlayerCommand::Toggle { token } if token == active_token => {
                let mpv = self.mpv()?;
                let is_paused = mpv.get_property::<bool>("pause").unwrap_or(false);
                let new_paused = !is_paused;
                let _ = mpv.set_property("pause", new_paused);
                let new_state = if new_paused {
                    PlaybackState::Paused
                } else {
                    PlaybackState::Playing
                };
                self.refresh_frame = true;
                if let Some(tx) = &self.repaint { let _ = tx.try_send(()); }
                self.snapshot.write().state = new_state;
                let _ = self.event_tx.send(PlayerEvent::StateChanged {
                    token,
                    state: new_state,
                });
            }
            // The UI clears its snapshot before the stop worker gets the lock.
            // Only the decoder still owns the token of the playing item.
            PlayerCommand::Stop { token } if token == self.token => {
                let _ = self.mpv().and_then(|m| m.command("stop", &[]).map_err(|e|e.to_string()));
                self.pending_restart_secs = None;
                self.pending_seek_secs = 0.;
                self.remote = Default::default();
                self.skip = None;
                self.queue = PlaybackQueue::default();
                self.user_audio_track_id = None;
                self.user_sub_track_id = None;
                self.user_subs_off = false;
                *self.snapshot.write() = PlayerSnapshot::default();
                self.active_path = None;
                // Cancel any pending automatic retry / watchdog state so
                // a stopped player can never resurrect itself.
                self.retry_count = 0;
                self.retry_path = None;
                self.next_retry_at = None;
                self.ever_loaded = false;
            }
            PlayerCommand::Seek {
                token,
                seconds,
                exact,
            } if token == active_token => {
                if self.server_started_stream {
                    self.seek_transcode(seconds.max(0.0), exact);
                    return Ok(());
                }
                self.cancel_deferred_resume();
                let window = self.snapshot.read().effective_seek_window();
                let seconds = window.map_or(seconds, |(a, b)| seconds.clamp(a, b));
                let exact = exact || window.is_some();
                self.snapshot.write().position_secs = seconds.max(0.0);
                self.mpv()?
                    .command(
                        "seek",
                        &[
                            &seconds.to_string(),
                            if exact { "absolute+exact" } else { "absolute+keyframes" },
                        ],
                    )
                    .map_err(|e| e.to_string())?;
            }
            PlayerCommand::SeekRel { token, seconds } if token == active_token => {
                if self.server_started_stream {
                    let cur = self.snapshot.read().position_secs.max(0.0);
                    self.seek_transcode((cur + seconds).max(0.0), false);
                    return Ok(());
                }
                {
                    let mut snap = self.snapshot.write();
                    let dur = snap.duration_secs.max(0.0);
                    let target = (snap.position_secs + seconds).max(0.0);
                    snap.position_secs = if dur > 0.0 { target.min(dur) } else { target };
                }
                self.mpv()?
                    .command("seek", &[&seconds.to_string(), "relative+keyframes"])
                    .map_err(|e| e.to_string())?;
            }
            PlayerCommand::Skip {
                token,
                seconds,
                exact,
            } if token == active_token => {
                self.begin_skip(seconds, exact);
            }
            PlayerCommand::SkipRel { token, seconds } if token == active_token => {
                let cur = self.snapshot.read().position_secs.max(0.0);
                self.begin_skip((cur + seconds).max(0.0), true);
            }
            PlayerCommand::FrameStep { token } if token == active_token => self
                .mpv()?
                .command("frame-step", &[])
                .map_err(|e| e.to_string())?,
            PlayerCommand::FrameBack { token } if token == active_token => self
                .mpv()?
                .command("frame-back-step", &[])
                .map_err(|e| e.to_string())?,
            PlayerCommand::SetSpeed { token, speed } if token == active_token => {
                let s = speed.clamp(0.1, 4.0);
                self.mpv()?
                    .set_property("speed", s)
                    .map_err(|e| e.to_string())?;
                self.snapshot.write().speed = s;
            }
            PlayerCommand::SetVolume { token, volume } if token == active_token => {
                if !volume.is_finite() { return Err("Invalid playback volume".into()); }
                let limit = self.video_preferences.as_ref().and_then(|p| p.vlc)
                    .map_or(crate::MAX_VOLUME, |p| f64::from(p.max_volume));
                let v = volume.clamp(0.0, limit);
                self.mpv()?
                    .set_property("volume", v)
                    .map_err(|e| e.to_string())?;
                self.snapshot.write().volume = v;
            }
            PlayerCommand::SetMute { token, muted } if token == active_token => {
                let muted = muted || self.video_preferences.as_ref().and_then(|p| p.vlc).is_some_and(|p| !p.audio);
                self.mpv()?
                    .set_property("mute", muted)
                    .map_err(|e| e.to_string())?;
                self.snapshot.write().muted = muted;
            }
            PlayerCommand::SetAudioOnly { token, enabled } if token == active_token => self
                .mpv()?
                .set_property("vid", if enabled { "no" } else { "auto" })
                .map_err(|e| e.to_string())?,
            PlayerCommand::SelectTrack { token, id, kind } if token == active_token => {
                // The kind comes from the caller (the list the user
                // clicked). Only legacy external callers that send an
                // empty kind fall back to resolving it from the current
                // track list — and even then the lookup is kind-agnostic
                // by id, never guessed. Deriving the kind from the
                // (possibly stale) snapshot list was the root cause of
                // "picking a subtitle changes the audio (and vice
                // versa)": during a load/restart the list is empty or
                // belongs to the previous file, so the pick silently
                // no-opped or landed on the wrong track.
                let kind = if kind == "audio" || kind == "sub" {
                    kind
                } else {
                    self.snapshot
                        .read()
                        .tracks
                        .iter()
                        .find(|track| track.id == id)
                        .map(|track| track.kind.clone())
                        .unwrap_or_default()
                };
                let property = match kind.as_str() {
                    "audio" => "aid",
                    "sub" => "sid",
                    _ => return Ok(()),
                };
                if self.snapshot.read().tracks.iter().any(|t|t.kind==kind && t.id==id && t.selected) {
                    return Ok(());
                }
                let mpv = self.mpv()?;
                mpv.set_property(property, id)
                    .or_else(|_| mpv.set_property(property, id.to_string()))
                    .map_err(|e|e.to_string())?;
                if property == "sid" {
                    self.auto_sub_resolved_path = self.active_path.clone();
                    self.user_sub_track_id = Some(id);
                    // A fresh explicit pick wins over an earlier
                    // "subs off" this item: without this the track pump
                    // re-applies sid=no within 250ms and the picked
                    // subtitle visibly snaps back to Off.
                    self.user_subs_off = false;
                } else {
                    self.user_audio_track_id = Some(id);
                }
                // All mapped audio tracks can be selected directly in mpv.
                // Reopening here would discard the stream query and cache.
                let mpv = self.mpv()?;
                if property == "sid" {
                    let _ = mpv.set_property("sub-visibility", true);
                }
                let mut snap = self.snapshot.write();
                for t in &mut snap.tracks {
                    if t.kind == kind {
                        t.selected = t.id == id;
                    }
                }
            }
            PlayerCommand::DisableSubtitles { token } if token == active_token => {
                self.auto_sub_resolved_path = self.active_path.clone();
                self.user_sub_track_id = None;
                self.user_subs_off = true;
                let mpv = self.mpv()?;
                let _ = mpv.set_property("sub-visibility", false);
                mpv.set_property("sid", "no")
                    .map_err(|e| e.to_string())?;
                let mut snap = self.snapshot.write();
                for t in &mut snap.tracks {
                    if t.kind == "sub" {
                        t.selected = false;
                    }
                }
            }
            PlayerCommand::LoadSubtitle { token, path } if token == active_token => {
                let direction = self.video_preferences.as_ref().map_or(0, |p| p.style.direction);
                if direction != 0 && self.directed_subtitles.len() >= 32 {
                    return Err("Reopen the video before adding more directional subtitles.".into());
                }
                let temp = source_options::directed_srt(&path, direction).map_err(|error| {
                    tracing::warn!(token, cause = ?error.kind(), "Subtitle direction conversion failed");
                    "Could not prepare subtitles. Use Automatic for non-UTF-8 or large files.".to_owned()
                })?;
                let file = temp.as_ref().map_or(path.as_path(), |f| f.path());
                let title = path.file_name().and_then(|v| v.to_str()).unwrap_or("Subtitles");
                let name = file.to_string_lossy();
                let args: &[&str] = if temp.is_some() { &[&name, "select", title] } else { &[&name, "select"] };
                self.mpv()?.command("sub-add", args).map_err(|error| {
                    tracing::warn!(token, %error, "Could not add subtitle track");
                    error.to_string()
                })?;
                if let Some(file) = temp { self.directed_subtitles.push(file); }
            }
            PlayerCommand::SetZoomToFill { token, enabled } if token == active_token => {
                let panscan = if enabled { 1.0 } else { 0.0 };
                let _ = self.mpv()?.set_property("panscan", panscan);
                self.snapshot.write().zoom_to_fill = enabled;
            }
            PlayerCommand::SetHdrBoost { token, enabled } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    if enabled {
                        let _ = mpv.set_property("tone-mapping", "bt.2446a");
                        let _ = mpv.set_property("hdr-compute-peak", "yes");
                        let _ = mpv.set_property("target-peak", 400.0_f64);
                    } else {
                        let _ = mpv.set_property("tone-mapping", "auto");
                        let _ = mpv.set_property("hdr-compute-peak", "auto");
                        let _ = mpv.set_property("target-peak", "auto");
                    }
                }
                self.snapshot.write().hdr_boost = enabled;
            }
            PlayerCommand::SetPictureControls {
                token,
                enabled,
                lighting,
                shadows,
                contrast,
                sharpness,
                vibrance,
                hue,
                deband,
                hdr_boost,
            } if token == active_token => {
                let next = if enabled {
                    (lighting, shadows, contrast, sharpness, vibrance, hue, deband, hdr_boost)
                } else {
                    (0, 0, 0, 0, 0, 0, false, 0)
                };
                let prev = self.last_picture;
                let post = self.video_preferences.as_ref().is_some_and(|p| p.source.postprocess);
                let dolby_vision = self.dovi_filter_applied;
                if let Ok(mpv) = self.mpv() {
                    if next.0 != prev.0 {
                        let _ = mpv.set_property("brightness", next.0 as i64);
                    }
                    if next.1 != prev.1 {
                        let _ = mpv.set_property("gamma", next.1 as i64);
                    }
                    if next.2 != prev.2 {
                        let _ = mpv.set_property("contrast", next.2 as i64);
                    }
                    if next.3 != prev.3 {
                        let _ = mpv.set_property("sharpen", (next.3 as f64) / 25.0);
                    }
                    if next.4 != prev.4 {
                        let _ = mpv.set_property("saturation", next.4 as i64);
                    }
                    if next.5 != prev.5 {
                        let _ = mpv.set_property("hue", next.5 as i64);
                    }
                    if next.6 != prev.6 {
                        apply_deband(mpv, post, next.6, dolby_vision);
                    }
                    if (next.7 > 0) != (prev.7 > 0) {
                        if next.7 > 0 {
                            let _ = mpv.set_property("tone-mapping", "bt.2446a");
                            let _ = mpv.set_property("hdr-compute-peak", "yes");
                            let _ = mpv.set_property("inverse-tone-mapping", "yes");
                            let _ = mpv.set_property(
                                "hdr-contrast-recovery",
                                0.3_f64 + (next.7 as f64 / 100.0) * 0.5,
                            );
                            let _ = mpv.set_property(
                                "target-peak",
                                200.0_f64 + (next.7 as f64) * 3.0,
                            );
                        } else {
                            let _ = mpv.set_property("inverse-tone-mapping", "no");
                            let _ = mpv.set_property("tone-mapping", "bt.2446a");
                            let _ = mpv.set_property("hdr-compute-peak", "yes");
                            let _ = mpv.set_property("hdr-contrast-recovery", 0.3_f64);
                            let _ = mpv.set_property("target-peak", "auto");
                        }
                    } else if next.7 > 0 && next.7 != prev.7 {
                        let _ = mpv.set_property(
                            "hdr-contrast-recovery",
                            0.3_f64 + (next.7 as f64 / 100.0) * 0.5,
                        );
                        let _ = mpv.set_property(
                            "target-peak",
                            200.0_f64 + (next.7 as f64) * 3.0,
                        );
                    }
                }
                self.last_picture = next;
                self.snapshot.write().hdr_boost = next.7 > 0;
            }
            PlayerCommand::SetBoostTier { token, tier } if token == active_token => {
                let chain = crate::audio_graph::boost_chain(tier)
                    .map(|(_, chain)| format!("{chain},{AUDIO_METER}"))
                    .unwrap_or_else(|| AUDIO_METER.to_owned());
                self.mpv()?
                    .command("af", &["set", &chain])
                    .map_err(|e| e.to_string())?;
                self.matrix_active = false;
            }
            PlayerCommand::SetZoomToFill { token, enabled } if token == active_token => {
                let panscan: f64 = if enabled { 1.0 } else { 0.0 };
                let _ = self.mpv()?.set_property("panscan", panscan);
                self.snapshot.write().zoom_to_fill = enabled;
            }
            PlayerCommand::SetAudioDelay { token, secs } if token == active_token => {
                let _ = self.mpv()?.set_property("audio-delay", secs.clamp(-10.0, 10.0));
            }
            PlayerCommand::SetSubDelay { token, secs } if token == active_token => {
                let _ = self.mpv()?.set_property("sub-delay", secs.clamp(-30.0, 30.0));
            }
            PlayerCommand::SetAudioBoostPreset { token, preset } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.command("af", &["remove", "@boost"]);
                    let chain = match preset.as_str() {
                        "light" => "@boost:lavfi=[dynaudnorm=f=100:g=11:b=1]",
                        "standard" => "@boost:lavfi=[volume=12dB,dynaudnorm=f=100:g=11:b=1,volume=-12dB]",
                        "dynamic" => "@boost:lavfi=[volume=12dB,acompressor,volume=-12dB]",
                        "night" => "@boost:lavfi=[volume=12dB,loudnorm=I=-16:TP=-1.5:LRA=11,volume=-12dB]",
                        _ => "",
                    };
                    if !chain.is_empty() {
                        let _ = mpv.command("af", &["add", chain]);
                    }
                }
            }
            PlayerCommand::SetSubtitleAppearance {
                token,
                scale,
                pos,
                color,
                bold,
                box_bg,
            } if token == active_token => {
                self.preferred_sub_pos = pos.clamp(0, 100) as f64;
                let position = subtitle_position(self.preferred_sub_pos, self.timeline_sub_pos, self.authored_sub_inset);
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("sub-scale", scale.clamp(0.4, 2.5));
                    let _ = mpv.set_property("sub-pos", position);
                    let _ = mpv.set_property("sub-color", color.as_str());
                    let _ = mpv.set_property("sub-bold", bold);
                    if box_bg {
                        let _ = mpv.set_property("sub-border-style", "background-box");
                        let _ = mpv.set_property("sub-back-color", "#AA000000");
                    } else {
                        let _ = mpv.set_property("sub-border-style", "outline-and-shadow");
                        let _ = mpv.set_property("sub-back-color", "#00000000");
                    }
                }
            }
            PlayerCommand::SetViewingOptions {
                token,
                aspect,
                zoom,
                panscan,
                rotate,
                hflip,
                vflip,
                ab_a,
                ab_b,
            } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property(
                        "video-aspect-override",
                        if aspect == "auto" { "-1" } else { aspect.as_str() },
                    );
                    let _ = mpv.set_property("video-zoom", zoom.clamp(-1.0, 2.0));
                    let _ = mpv.set_property("panscan", panscan.clamp(0.0, 1.0));
                    let _ = mpv.set_property("video-rotate", rotate);
                    let _ = mpv.command("vf", &["remove", "@hflip"]);
                    let _ = mpv.command("vf", &["remove", "@vflip"]);
                    if hflip {
                        let _ = mpv.command("vf", &["add", "@hflip:hflip"]);
                    }
                    if vflip {
                        let _ = mpv.command("vf", &["add", "@vflip:vflip"]);
                    }
                    match ab_a {
                        Some(a) => {
                            let _ = mpv.set_property("ab-loop-a", a);
                        }
                        None => {
                            let _ = mpv.set_property("ab-loop-a", "no");
                        }
                    }
                    match ab_b {
                        Some(b) => {
                            let _ = mpv.set_property("ab-loop-b", b);
                        }
                        None => {
                            let _ = mpv.set_property("ab-loop-b", "no");
                        }
                    }
                }
                self.snapshot.write().zoom_to_fill = panscan > 0.5;
            }
            PlayerCommand::SetEqualizer { token, bands_db } if token == active_token => {
                let effects = self.last_audio_effects.clone();
                playback_audio::apply_eq(self.mpv()?, &effects, bands_db, token)?;
                self.last_eq_bands = bands_db;
            }
            PlayerCommand::SetAudioEffects { token, effects } if token == active_token => {
                let bands_db = self.last_eq_bands;
                playback_audio::apply(self.mpv()?, &effects, bands_db, token)?;
                self.last_audio_effects = effects;
            }
            PlayerCommand::SetVideoEffects { token, effects } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("deband-range", effects.deband_range.clamp(1., 64.) as f64);
                    let _ = mpv.command("vf", &["remove", "@vfx"]);
                    let parts = crate::audio_graph::video_effects_filters(&effects);
                    if !parts.is_empty() {
                        let chain = format!("@vfx:lavfi=[{}]", parts.join(","));
                        let _ = mpv.command("vf", &["add", &chain]);
                    }
                }
            }
            PlayerCommand::SetPlayDirection { token, backward } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("play-direction", if backward { "backward" } else { "forward" });
                }
            }
            PlayerCommand::SetHdrToneMapping {
                token,
                enabled,
                strength,
            } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    if enabled {
                        let (algo, recovery) = match strength {
                            0 => ("reinhard", 0.15_f64),
                            2 => ("hable", 0.55_f64),
                            _ => ("bt.2446a", 0.30_f64),
                        };
                        let _ = mpv.set_property("tone-mapping", algo);
                        let _ = mpv.set_property("hdr-compute-peak", "yes");
                        let _ = mpv.set_property("hdr-contrast-recovery", recovery);
                    } else {
                        let _ = mpv.set_property("tone-mapping", "clip");
                        let _ = mpv.set_property("hdr-compute-peak", "no");
                    }
                }
            }
            PlayerCommand::SetCrop { token, crop } if token == active_token => {
                let (vw, vh) = {
                    let s = self.snapshot.read();
                    (s.video_width, s.video_height)
                };
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("video-crop", "");
                    let _ = mpv.set_property("video-aspect-override", "-1");
                    let _ = mpv.set_property("panscan", 0.0_f64);
                    let target_ratio = match crop.as_str() {
                        "fill" => {
                            let _ = mpv.set_property("panscan", 1.0_f64);
                            None
                        }
                        ratio => valor_core::settings::FramingDefaults::ratio(ratio),
                    };
                    if let Some(r) = target_ratio {
                        if vw > 16 && vh > 16 {
                            let src_w = vw as f64;
                            let src_h = vh as f64;
                            let (cw, ch) = if src_w / src_h > r {
                                (((src_h * r).round() as i64).min(vw), vh)
                            } else {
                                (vw, ((src_w / r).round() as i64).min(vh))
                            };
                            let cw = (cw & !1).max(16);
                            let ch = (ch & !1).max(16);
                            let x = (vw - cw).max(0) / 2;
                            let y = (vh - ch).max(0) / 2;
                            let spec = format!("{cw}x{ch}+{x}+{y}");
                            if mpv.set_property("video-crop", spec.as_str()).is_err() {
                                let _ = mpv.set_property("video-aspect-override", format!("{r:.4}").as_str());
                            }
                        } else {
                            let _ = mpv.set_property("panscan", 1.0_f64);
                        }
                    }
                    self.snapshot.write().zoom_to_fill = crop == "fill";
                }
            }
            PlayerCommand::SetAudioDownmix { token, mode } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let ch = match mode.as_str() {
                        "stereo" => "stereo",
                        "mono" => "mono",
                        "5.1" => "5.1",
                        "7.1" => "7.1",
                        _ => "auto-safe",
                    };
                    mpv.set_property("audio-channels", ch).map_err(|e| format!("Channel layout {ch}: {e}"))?;
                }
            }
            PlayerCommand::SetKeepAspect { token, keep } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("keepaspect", if keep { "yes" } else { "no" });
                }
            }
            PlayerCommand::SetSubMarginY { token, margin_y } if token == active_token => {
                self.timeline_sub_pos = sub_pos_from_margin_y(margin_y);
                let position = subtitle_position(self.preferred_sub_pos, self.timeline_sub_pos, self.authored_sub_inset);
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("sub-pos", position);
                    self.refresh_frame = true;
                }
            }
            PlayerCommand::SetAudioDevice { token, device }
                if token == active_token || token == 0 =>
            {
                let target = if device.trim().is_empty() {
                    "auto".to_string()
                } else {
                    device
                };
                self.preferred_audio_device = target.clone();
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("audio-device", target.as_str());
                }
                self.snapshot.write().audio_device = target;
            }
            PlayerCommand::SetTrackPreferences {
                default_audio_lang,
                default_sub_lang,
                subtitles_enabled,
                audio_device,
            } => {
                self.preferred_audio_lang = default_audio_lang.clone();
                self.preferred_sub_lang = default_sub_lang.clone();
                self.subtitles_enabled = subtitles_enabled;
                // Changing the global subtitle preference must not undo
                // an explicit per-item pick (or an explicit Off): the
                // pump re-applies picks every 250ms, so only adopt the
                // new default when the user has not chosen this item.
                if self.user_sub_track_id.is_none() && !self.user_subs_off {
                    self.auto_sub_resolved_path = None;
                }
                let dev = if audio_device.trim().is_empty() {
                    "auto".to_string()
                } else {
                    audio_device
                };
                self.preferred_audio_device = dev.clone();
                if let Ok(mpv) = self.mpv() {
                    apply_track_preferences_to_mpv(
                        mpv,
                        &default_audio_lang,
                        &default_sub_lang,
                        subtitles_enabled,
                        &dev,
                    );
                }
                self.snapshot.write().audio_device = dev;
            }
            PlayerCommand::Next { token } if token == active_token => {
                let path = self.queue.advance_next();
                self.play_queue_path(path, token)?
            }
            PlayerCommand::Prev { token } if token == active_token => {
                let path = self.queue.advance_previous();
                self.play_queue_path(path, token)?
            }
            PlayerCommand::JumpTo { token, index }
            | PlayerCommand::JumpToQueue { token, index }
                if token == active_token =>
            {
                let path = self.queue.jump_to(index);
                self.play_queue_path(path, token)?
            }
            PlayerCommand::RemoveQueueItem { token, index } if token == active_token => {
                if let Some(item) = self.queue.items.get(index).cloned() {
                    let was_current = self.queue.current_id.as_deref() == Some(item.id.as_str());
                    let next_path = self.queue.remove(&item.id);
                    if was_current {
                        if let Some(path) = next_path {
                            self.play_queue_path(Some(path), token)?;
                        } else {
                            self.mpv()?
                                .command("stop", &[])
                                .map_err(|e| e.to_string())?;
                            *self.snapshot.write() = PlayerSnapshot::default();
                        }
                    }
                }
            }
            PlayerCommand::MoveQueueItem { token, from, to } if token == active_token => {
                self.queue.move_to(from, to);
            }
            PlayerCommand::Enqueue { token, paths } if token == active_token => {
                for path in paths {
                    let next_idx = self.queue.items.len();
                    let title = if is_remote_stream_path(&path) {
                        clean_remote_media_title(&display_name_from_url(&path.to_string_lossy()))
                    } else {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    };
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_micros())
                        .unwrap_or(0);
                    self.queue.enqueue(QueueItem {
                        id: format!("{token}:q:{next_idx}:{ts}"),
                        fingerprint: String::new(),
                        path,
                        title,
                        duration_secs: None,
                    });
                }
            }
            PlayerCommand::ClearQueue { token } if token == active_token => {
                self.queue.clear_upcoming();
            }
            PlayerCommand::SetShuffle { token, enabled } if token == active_token => {
                self.queue.set_shuffle(enabled)
            }
            PlayerCommand::SetRepeat { token, mode } if token == active_token => {
                self.queue.repeat = mode
            }
            PlayerCommand::Play { .. }
            | PlayerCommand::Pause { .. }
            | PlayerCommand::Toggle { .. }
            | PlayerCommand::Stop { .. }
            | PlayerCommand::Seek { .. }
            | PlayerCommand::SeekRel { .. }
            | PlayerCommand::Skip { .. }
            | PlayerCommand::SkipRel { .. }
            | PlayerCommand::FrameStep { .. }
            | PlayerCommand::FrameBack { .. }
            | PlayerCommand::SetSpeed { .. }
            | PlayerCommand::SetVolume { .. }
            | PlayerCommand::SetMute { .. }
            | PlayerCommand::SelectTrack { .. }
            | PlayerCommand::DisableSubtitles { .. }
            | PlayerCommand::LoadSubtitle { .. }
            | PlayerCommand::SetBoostTier { .. }
            | PlayerCommand::SetAudioOnly { .. }
            | PlayerCommand::Next { .. }
            | PlayerCommand::Prev { .. }
            | PlayerCommand::JumpTo { .. }
            | PlayerCommand::JumpToQueue { .. }
            | PlayerCommand::Enqueue { .. }
            | PlayerCommand::ClearQueue { .. }
            | PlayerCommand::RemoveQueueItem { .. }
            | PlayerCommand::MoveQueueItem { .. }
            | PlayerCommand::SetShuffle { .. }
            | PlayerCommand::SetRepeat { .. }
            | PlayerCommand::SetZoomToFill { .. }
            | PlayerCommand::SetHdrBoost { .. }
            | PlayerCommand::SetPictureControls { .. }
            | PlayerCommand::SetAudioDelay { .. }
            | PlayerCommand::SetSubDelay { .. }
            | PlayerCommand::SetAudioBoostPreset { .. }
            | PlayerCommand::SetSubtitleAppearance { .. }
            | PlayerCommand::SetViewingOptions { .. }
            | PlayerCommand::SetEqualizer { .. }
            | PlayerCommand::SetAudioEffects { .. }
            | PlayerCommand::SetVideoEffects { .. }
            | PlayerCommand::SetPlayDirection { .. }
            | PlayerCommand::SetHdrToneMapping { .. }
            | PlayerCommand::SetCrop { .. }
            | PlayerCommand::SetAudioDownmix { .. }
            | PlayerCommand::SetKeepAspect { .. }
            | PlayerCommand::SetSubMarginY { .. }
            | PlayerCommand::SetAudioDevice { .. } => {}
            PlayerCommand::Retry { token } if token == 0 || token == active_token => {
                // Manual retry: fresh automatic-retry budget, reload the
                // current path at the last known media time.
                self.retry_count = 0;
                self.next_retry_at = None;
                self.retry_now(true);
            }
            PlayerCommand::Retry { .. } => {}
            PlayerCommand::Shutdown => {}
        }
        if queue_changed {
            self.publish_queue();
        }
        Ok(())
    }

    fn cancel_deferred_resume(&mut self) {
        if self.pending_seek_secs <= 0. { return; }
        self.pending_seek_secs = 0.;
        if let Some(cache) = &self.remote.disk {
            cache.finish_resume();
        }
    }

    fn begin_skip(&mut self, target_secs: f64, exact: bool) {
        self.cancel_deferred_resume();
        let (target, exact_mode) = {
            let mut snap = self.snapshot.write();
            let dur = snap.duration_secs.max(0.0);
            let clamped = target_secs.max(0.0);
            let clamped = if dur > 0.0 { clamped.min(dur) } else { clamped };
            let window = snap.effective_seek_window();
            let target = window.map_or(clamped, |(a, b)| clamped.clamp(a, b));
            snap.video_transition = (exact && snap.path.as_deref().is_some_and(is_remote_stream_path)
                && snap.playable_landing(target))
                .then(|| crate::VideoTransition::Seeking(Instant::now()));
            snap.position_secs = target;
            snap.seek_in_progress = true;
            snap.zip_byte_position = None;
            (target, exact || window.is_some())
        };
        if self.server_started_stream {
            self.skip = None;
            self.snapshot.write().seek_in_progress = false;
            self.seek_transcode(target, exact_mode);
            return;
        }
        let mode = if exact_mode { "absolute+exact" } else { "absolute+keyframes" };
        let issued = self.mpv().is_ok_and(|mpv| mpv.command("seek", &[&target.to_string(), mode]).is_ok());
        self.skip = issued.then(|| SkipTransition { token: self.token, started_at: Instant::now() });
        if !issued {
            let mut snap = self.snapshot.write();
            snap.video_transition = None;
            snap.seek_in_progress = false;
            drop(snap);
            *self.seek_guard.lock() = None;
        }
    }

    fn advance_skip(&mut self) {
        let Some(skip) = &self.skip else { return };
        if self.seek_slot.0.lock().is_ok_and(|slot| slot.pending.is_some()) {
            return;
        }
        // An exact seek on a slow link can still be decoding from the prior
        // keyframe after two seconds. Keep the requested base until it settles.
        if skip.token == self.token && skip.started_at.elapsed().as_secs() < 30
            && self.mpv.as_ref().is_some_and(|mpv| mpv.get_property::<bool>("seeking").unwrap_or(false)) {
            return;
        }
        self.skip = None;
        self.snapshot.write().seek_in_progress = false;
        *self.seek_guard.lock() = None;
    }

    fn request_switch(&mut self, path: PathBuf, mode: SwitchMode) {
        self.remote.switch = None;
        let pos = self.snapshot.read().position_secs.max(0.);
        let url = self.restart_url(&path.to_string_lossy(), pos);
        self.remote.mark("quality-request");
        if mode != SwitchMode::Urgent
            && self.ever_loaded
            && valor_server_started(&url)
            && stream_track_index_of(&url, "prep") == Some(1)
            && std::env::var_os("VALOR_IMMEDIATE_SWITCH").is_none()
        {
            self.remote.switch = Some(crate::remote::Switch::prepare(path, url, mode));
        } else {
            self.remote.fallback = self.active_path.replace(path).map(|old| (old, mode));
            self.restart_at_media_time(pos);
        }
    }

    fn poll_switch(&mut self) {
        let Some(pending) = &self.remote.switch else {
            return;
        };
        let ready = match pending.ready.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            result => result.unwrap_or(false),
        };
        let mode = pending.mode;
        let path = pending.path.clone();
        self.remote.switch = None;
        let (state, pos) = {
            let s = self.snapshot.read();
            (s.state, s.position_secs)
        };
        if ready
            && matches!(
                state,
                PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Buffering
            )
        {
            self.remote.mark("quality-ready");
            self.remote.fallback = self.active_path.replace(path).map(|old| (old, mode));
            self.restart_at_media_time(pos.max(0.));
        } else {
            self.remote.mark("quality-aborted");
            if mode == SwitchMode::Manual && !ready {
                let _ = self.event_tx.send(PlayerEvent::Toast(
                    "Couldn’t prepare that quality. Keeping the current quality.".into(),
                ));
            }
            self.auto.encoder_slow(Instant::now());
        }
    }

    // mpv packet timestamps are relative to the current server start.
    // Reuse a local window only when the decoder and target share that window.
    fn seek_transcode(&mut self, target: f64, exact: bool) {
        if self.ever_loaded && self.remote.fallback.is_none() && self.next_retry_at.is_none() {
            if let Some(mpv) = &self.mpv {
                let local = target - self.start_offset_secs;
                let mode = if exact { "absolute+exact" } else { "absolute+keyframes" };
                if local >= 0. && mpv.get_property::<bool>("seekable").unwrap_or(false)
                    && mpv.get_property::<f64>("time-pos").is_ok_and(|current| {
                        same_packet_window(&crate::remote::packet_ranges(mpv), current, local)
                    })
                    && mpv.command("seek", &[&local.to_string(), mode]).is_ok()
                {
                    self.pending_restart_secs = None;
                    self.snapshot.write().position_secs = target;
                    *self.seek_guard.lock() = Some((self.token, target, Instant::now()));
                    return;
                }
            }
        }
        self.restart_at_media_time(target);
    }

    /// Seek on an unseekable server-transcoded stream = reopen the URL
    /// at the target media time. The server answers with ffmpeg `-ss`
    /// before input (instant start); mpv must not seek afterwards.
    /// Debounced: rapid scrubbing coalesces to the last target.
    fn restart_at_media_time(&mut self, target_secs: f64) {
        if self.seek_restart_in_flight.elapsed() < std::time::Duration::from_millis(120) {
            // Record the newest target: snapshot shows it immediately and
            // the pump tail re-fires restart once the 120ms gate opens,
            // so the burst's final target always wins (previously dropped).
            self.snapshot.write().position_secs = target_secs;
            self.pending_restart_secs = Some(target_secs.max(0.0));
            return;
        }
        self.seek_restart_in_flight = Instant::now();
        self.pending_restart_secs = None;
        self.remote.switch=None;
        if self.remote.restore.is_none(){
            let s=self.snapshot.read();
            self.remote.restore=Some((s.state==PlaybackState::Paused,if s.speed>0. {s.speed} else {1.}));
        }
        let Some(current) = self.active_path.clone() else { return };
        let url = current.to_string_lossy().to_string();
        let new_url = self.restart_url(&url, target_secs);
        self.server_started_stream = valor_server_started(&new_url);
        self.start_offset_secs = if self.server_started_stream { target_secs } else { 0.0 };
        self.pending_seek_secs = if self.server_started_stream { 0.0 } else { target_secs };
        {
            let mut snap = self.snapshot.write();
            snap.active_quality=quality_token_of(&new_url).unwrap_or_else(||"original".into());
            snap.path = Some(PathBuf::from(&new_url));
            snap.position_secs = target_secs;
            snap.start_offset_secs = self.start_offset_secs;
            snap.server_started_stream = self.server_started_stream;
            snap.state = PlaybackState::Buffering;
        }
        let _ = self.event_tx.send(PlayerEvent::StateChanged {
            token: self.token,
            state: PlaybackState::Buffering,
        });
        let path = PathBuf::from(new_url);
        self.active_path = Some(path.clone());
        self.retry_resume_secs = target_secs;
        self.load_started_at = Instant::now();
        self.ever_loaded = false;
        if let Some(mpv) = self.mpv.as_mut() {
            self.remote.detach_disk();
            let config = *self.network_cache.read();
            if !self.server_started_stream && mpv.get_property::<String>("http-proxy").is_ok_and(|p| p.is_empty()) {
                self.remote.disk = crate::disk_cache::Session::start_at(
                    &path.to_string_lossy(),
                    config,
                    target_secs,
                );
            }
            configure_stream_buffer(mpv, config, &mut self.remote, &path);
            let original = path.to_string_lossy();
            let source = self.remote.disk.as_ref().map_or(original.as_ref(), |cache| cache.url.as_str());
            let _ = mpv.command("loadfile", &[source, "replace"]);
            let _ = mpv.set_property("pause", self.remote.restore.is_some_and(|r|r.0));
        }
    }

    fn restart_url(&self, url: &str, pos: f64) -> String {
        let q = quality_token_of(url);
        let mut next = valor_stream_url_with_bw(url, pos, q.as_deref(), self.auto.kbps.round() as u32);
        // mpv numbers audio and subtitle tracks from 1. The server uses
        // zero-based indices within each kind.
        let index = |id: i64| id.saturating_sub(1).max(0) as usize;
        let aid = self.user_audio_track_id.map(index).or_else(|| stream_track_index_of(url, "aid"));
        let sid = if self.user_subs_off { None } else {
            self.user_sub_track_id.map(index).or_else(|| stream_track_index_of(url, "sid"))
        };
        if aid.is_some() || sid.is_some() {
            next.push_str(&stream_track_params(aid.unwrap_or(0), sid));
        }
        next
    }

    /// Reload the current path immediately (used by automatic retries and
    /// the manual Retry command). For server-started streams the resume
    /// media time is encoded back into the URL; for seekable streams the
    /// pending-seek restores the position after FileLoaded.
    fn retry_now(&mut self, manual: bool) {
        let Some(current) = self.active_path.clone() else { return };
        self.next_retry_at = None;
        self.load_started_at = Instant::now();
        self.ever_loaded = false;
        let audio_lang = self.preferred_audio_lang.clone();
        let sub_lang = self.preferred_sub_lang.clone();
        let subs_on = self.subtitles_enabled;
        let audio_dev = self.preferred_audio_device.clone();
        if self.server_started_stream {
            let resume = self.retry_resume_secs.max(self.start_offset_secs).max(0.0);
            let url = current.to_string_lossy().to_string();
            let new_url = self.restart_url(&url, resume);
            self.start_offset_secs = resume;
            self.pending_seek_secs = 0.0;
            let path = PathBuf::from(new_url);
            {
                let mut snap = self.snapshot.write();
                snap.state = PlaybackState::Buffering;
                snap.position_secs = resume;
                snap.start_offset_secs = resume;
                snap.retry_in_progress = true;
                snap.retry_count = self.retry_count;
                snap.next_retry_at_ms = 0;
                snap.error_message = None;
            }
            let _ = self.event_tx.send(PlayerEvent::StateChanged {
                token: self.token,
                state: PlaybackState::Buffering,
            });
            self.active_path = Some(path.clone());
            if let Some(mpv) = self.mpv.as_mut() {
                self.remote.detach_disk();
                let _ = mpv.command("loadfile", &[&path.to_string_lossy(), "replace"]);
                let _ = mpv.set_property("pause", self.remote.restore.is_some_and(|r|r.0));
            }
        } else {
            self.pending_seek_secs = self.snapshot.read().position_secs.max(self.pending_seek_secs);
            {
                let mut snap = self.snapshot.write();
                snap.state = PlaybackState::Loading;
                snap.retry_in_progress = true;
                snap.retry_count = self.retry_count;
                snap.next_retry_at_ms = 0;
                snap.error_message = None;
            }
            let _ = self.event_tx.send(PlayerEvent::StateChanged {
                token: self.token,
                state: PlaybackState::Loading,
            });
            let retry_token = self.token_for_retry();
            let mut retry_prefs = self.video_preferences.clone();
            if let Some(prefs) = retry_prefs.as_mut().filter(|p| manual && p.vlc.is_some() && p.source.avi_repair == 0) {
                prefs.source.avi_repair = 1;
            }
            let PlayerCore {
                mpv,
                active_path,
                remote,
                snapshot,
                event_tx,
                ..
            } = self;
            let _ = load_path(
                match mpv.as_mut() {
                    Some(m) => m,
                    None => return,
                },
                retry_prefs.as_ref(),
                active_path,
                remote,
                *self.network_cache.read(),
                snapshot,
                event_tx,
                retry_token,
                current,
                self.pending_seek_secs,
                &audio_lang,
                &sub_lang,
                subs_on,
                &audio_dev,
            );
        }
    }

    fn token_for_retry(&self) -> u64 {
        self.token
    }

    fn halt_decoder_on_error(&mut self) {
        if let Some(mpv) = self.mpv.as_ref() {
            let _ = mpv.set_property("pause", true);
            let _ = mpv.command("stop", &[]);
        }
    }

    /// Handle a failed load / failed restart (mpv EndFile with a non-EOF
    /// reason, or a loadfile command error). Schedules automatic retries
    /// with backoff for transient stream failures, then surfaces a
    /// friendly, recoverable error. Already-loaded playback that ends in
    /// an error mid-stream is treated as a failure too (the stream died).
    fn handle_load_failure(&mut self, mpv_code: i32, detail: &str) {
        if self.snapshot.read().state == PlaybackState::Error { return; }
        self.remote.switch=None;
        if let Some((previous, mode)) = self.remote.fallback.take() {
            if mode == SwitchMode::Manual {
                let _ = self.event_tx.send(PlayerEvent::Toast(
                    "Couldn’t load that quality. Restoring the previous quality.".into(),
                ));
            }
            self.remote.mark("restore-prior-quality");
            self.active_path=Some(previous);
            self.auto.encoder_slow(Instant::now());
            self.restart_at_media_time(self.retry_resume_secs);
            return;
        }
        let Some(path) = self.active_path.clone() else { return };
        // A retry is already scheduled: further EndFile(ERROR) events
        // for the dead load must not consume more of the budget or
        // reset the backoff timer (mpv can emit duplicates).
        if self.next_retry_at.is_some() {
            return;
        }
        let issue = self.remote.disk.as_ref().and_then(|cache| cache.issue());
        let friendly = issue.map(str::to_owned).unwrap_or_else(|| friendly_load_error(mpv_code, detail));
        let is_remote = is_remote_stream_path(&path);
        // Format/codec problems won't fix themselves; surface them at
        // once instead of burning retries (manual Retry still works).
        let retryable = issue.is_none() && is_retryable_load_error(mpv_code);
        // Resume point for a possible retry of a server-started stream.
        if self.server_started_stream {
            self.retry_resume_secs = self
                .snapshot
                .read()
                .position_secs
                .max(self.start_offset_secs)
                .max(0.0);
        }
        let same_path = self.retry_path.as_ref() == Some(&path);
        if !same_path {
            self.retry_count = 0;
        }
        self.retry_path = Some(path.clone());
        let max_retries: u8 = if !retryable {
            0
        } else if is_remote {
            3
        } else {
            1
        };
        if self.retry_count < max_retries {
            self.retry_count = self.retry_count.saturating_add(1);
            let backoff_ms = match self.retry_count {
                1 => 800u64,
                2 => 2000,
                _ => 4000,
            };
            self.next_retry_at =
                Some(Instant::now() + std::time::Duration::from_millis(backoff_ms));
            {
                let mut snap = self.snapshot.write();
                snap.state = PlaybackState::Buffering;
                snap.error_message = None;
                snap.retry_count = self.retry_count;
                snap.retry_in_progress = true;
                snap.next_retry_at_ms = unix_millis_from_now(backoff_ms);
            }
            let _ = self.event_tx.send(PlayerEvent::StateChanged {
                token: self.token,
                state: PlaybackState::Buffering,
            });
            let _ = self.event_tx.send(PlayerEvent::Toast(format!(
                "Stream failed to load — retrying ({}/{})…",
                self.retry_count, max_retries
            )));
            return;
        }
        // Budget exhausted: terminal, friendly, recoverable error.
        self.next_retry_at = None;
        self.halt_decoder_on_error();
        {
            let mut snap = self.snapshot.write();
            snap.state = PlaybackState::Error;
            snap.error_message = Some(friendly.clone());
            snap.retry_count = self.retry_count;
            snap.retry_in_progress = false;
            snap.next_retry_at_ms = 0;
        }
        let _ = self.event_tx.send(PlayerEvent::LoadFailed {
            token: self.token,
            path,
            reason: friendly,
            recoverable: true,
        });
    }

    fn pump_auto_quality(&mut self) {
        let now = Instant::now();
        if self.remote.switch.is_some() || self.remote.fallback.is_some() || !self.ever_loaded || self.next_retry_at.is_some() || !self.auto.due(now)
            || self.pending_restart_secs.is_some() || self.skip.is_some() { return; }
        let Some(path) = &self.active_path else { return };
        let url = path.to_string_lossy();
        if !url.contains("/api/valor/stream/") || quality_token_of(&url).as_deref() != Some("auto") {
            return;
        }
        let (state, height, pos, duration, seeking) = {
            let s = self.snapshot.read();
            (s.state, s.video_height.max(0) as u32, s.position_secs, s.duration_secs, s.seek_in_progress)
        };
        if seeking || !matches!(state, PlaybackState::Playing | PlaybackState::Buffering) { return; }
        let Some(mpv) = self.mpv.as_ref() else { return };
        let rate = mpv.get_property::<i64>("cache-speed").unwrap_or(0).max(0) as u64;
        let kbps = (rate / 125).min(u32::MAX as u64) as u32;
        let buffer = mpv.get_property::<f64>("demuxer-cache-duration").ok();
        let stalled = mpv.get_property::<bool>("paused-for-cache").unwrap_or(false);
        let ceiling = auto_ceiling(&url);
        let current = stream_track_index_of(&url, "rung").map(|v| v as u32).unwrap_or(height).min(ceiling);
        // A fully buffered tail drains even on a fast link. Never reopen it.
        let tail = duration > pos && buffer.is_some_and(|s| s >= duration - pos - 0.5);
        let next = self.auto.observe(now, current, ceiling, kbps, buffer, stalled);
        if stalled || next.is_some_and(|h| h < current) {
            self.recent_rates.record(&url, now, 0);
        } else if !tail && kbps > 0 && buffer.is_some_and(|s| s >= 5.0) {
            self.recent_rates.record(&url, now, (self.auto.kbps * 0.8) as u32);
        }
        {
            let mut snap = self.snapshot.write();
            snap.measured_bw_kbps = self.auto.kbps.round() as u32;
            snap.auto_quality_height = height;
        }
        let Some(want) = next else { return };
        if tail { return; }
        // Keep the user's mode and requested rendition independent.
        let mode = if stalled && want < current { SwitchMode::Urgent } else { SwitchMode::Automatic };
        self.request_switch(PathBuf::from(with_auto_rung(&url, want)), mode);
    }

    fn pump_retries(&mut self) {
        if let Some(at) = self.next_retry_at {
            if Instant::now() >= at {
                self.retry_now(false);
            }
        }
    }

    fn play_queue_path(&mut self, path: Option<PathBuf>, token: u64) -> Result<(), String> {
        // Queue transitions reuse the token, so invalidate both stages of a seek.
        self.seek_slot.0.lock().unwrap_or_else(|e| e.into_inner()).pending = None;
        self.seek_guard.lock().take();
        self.skip = None;
        self.pending_restart_secs = None;
        self.pending_seek_secs = 0.0;
        self.retry_resume_secs = 0.0;
        self.next_retry_at = None;
        self.remote = Default::default();
        if let Some(path) = path {
            let standby = self.standby.take();
            if is_remote_stream_path(&path) {self.remote.open(token);}
            let _ = self.ensure_render_context();
            let url = path.to_string_lossy();
            self.server_started_stream = is_remote_stream_path(&path)
                && url.split('?').next().is_some_and(|base| base.contains("/api/valor/stream/"))
                && valor_server_started(&url);
            self.start_offset_secs = if self.server_started_stream {
                url.split_once('?')
                    .and_then(|(_, query)| query.split('&').find_map(|p| p.strip_prefix("t=")))
                    .and_then(|t| t.parse::<f64>().ok())
                    .filter(|t| t.is_finite() && *t > 0.)
                    .unwrap_or_default()
            } else {
                0.
            };
            {
                let mut snap = self.snapshot.write();
                snap.seek_in_progress = false;
                snap.start_offset_secs = self.start_offset_secs;
                snap.server_started_stream = self.server_started_stream;
                snap.retry_in_progress = false;
                snap.retry_count = 0;
            }
            self.user_audio_track_id = None;
            self.user_sub_track_id = None;
            self.user_subs_off = false;
            self.auto_sub_resolved_path = None;
            self.load_started_at = Instant::now();
            self.ever_loaded = false;
            self.retry_count = 0;
            self.retry_path = None;
            self.auto = Default::default();
            let audio_lang = self.preferred_audio_lang.clone();
            let sub_lang = self.preferred_sub_lang.clone();
            let subs_on = self.subtitles_enabled;
            let audio_dev = self.preferred_audio_device.clone();
            if let Some(prepared) = standby {
                if self.activate(prepared, &path, token) { return Ok(()); }
            }
            let PlayerCore {
                mpv,
                active_path,
                remote,
                snapshot,
                event_tx,
                ..
            } = self;
            load_path(
                mpv.as_mut()
                    .ok_or_else(|| "libmpv is unavailable".to_owned())?,
                self.video_preferences.as_ref(),
                active_path,
                remote,
                *self.network_cache.read(),
                snapshot,
                event_tx,
                token,
                path,
                self.start_offset_secs,
                &audio_lang,
                &sub_lang,
                subs_on,
                &audio_dev,
            )?;
        } else {
            self.retire_standby();
            self.active_path = None;
            self.remote.disk = None;
            {
                let mut ended = self.snapshot.write();
                ended.state = PlaybackState::Finished;
                ended.token = token;
                // Only snap to EOF when playback genuinely reached the end.
                // A premature HTTP EOF/disconnect must not overwrite the real
                // position with duration_secs (which marks Trakt watched and
                // wipes the resume checkpoint).
                if ended.duration_secs > 0.0
                    && (ended.position_secs / ended.duration_secs >= 0.95
                        || ended.duration_secs - ended.position_secs <= 5.0)
                {
                    ended.position_secs = ended.duration_secs;
                }
            }
            let _ = self.event_tx.send(PlayerEvent::EndOfQueue { token });
        }
        Ok(())
    }

    fn publish_queue(&self) {
        let mut snapshot = self.snapshot.write();
        snapshot.queue = self
            .queue
            .items
            .iter()
            .map(|item| PlayerQueueEntry {
                path: item.path.clone(),
                title: item.title.clone(),
                duration_secs: item.duration_secs,
            })
            .collect();
        snapshot.queue_index = self
            .queue
            .current_id
            .as_ref()
            .and_then(|id| self.queue.items.iter().position(|item| &item.id == id))
            .unwrap_or(0);
        snapshot.shuffle = self.queue.shuffle;
        snapshot.repeat = self.queue.repeat;
    }

    fn pump(&mut self) {
        if self.mpv.is_none() {
            return;
        }
        if let (Some(mpv), Some(prefs)) = (&self.mpv, &self.video_preferences) {
            shadow::update(mpv, prefs, &mut self.shadow_overlay);
        }
        if let Some(scan) = &self.subtitle_scan {
            if scan.poll(self.token, self.active_path.as_deref(), self.mpv.as_ref().unwrap()) {
                self.subtitle_scan = None;
            }
        }
        if let Some(cache) = &self.remote.disk {
            let scrubbing = self.seek_slot.0.lock().is_ok_and(|slot| slot.delay().is_some());
            cache.set_scrubbing(scrubbing);
        }
        if let Some(previous) = self.remote.direct_config {
            let config = *self.network_cache.read();
            if previous != config {
                if let Some(cache) = &self.remote.disk {
                    cache.set_config(config);
                }
                if let Some(mpv) = &self.mpv {
                    set_packet_limits(mpv, config);
                }
                self.remote.direct_config = Some(config);
            }
        }
        loop {
            let event = match self.mpv.as_mut().and_then(|mpv| mpv.wait_event(0.0)) {
                Some(Ok(event)) => event,
                // libmpv2 returns a failed EndFile as Error::Raw before
                // constructing Event::EndFile. Preserve its actual error code.
                Some(Err(libmpv2::Error::Raw(code @ (-20..=-13 | -2 | -1)))) => {
                    self.handle_load_failure(code, "");
                    continue;
                }
                Some(Err(error)) => {
                    let _ = self.event_tx.send(PlayerEvent::Fatal(error.to_string()));
                    break;
                }
                None => break,
            };
            // Drain late decoder events without reopening a stopped player.
            if self.active_path.is_none() || self.snapshot.read().state == PlaybackState::Error { continue; }
            match event {
                Event::FileLoaded => {
                    self.directed_subtitles.clear();
                    if self.matrix_active {
                        if let Some(mpv) = self.mpv.as_ref() {
                            let _ = playback_audio::set_matrix(mpv, false, self.token);
                        }
                        self.matrix_active = false;
                    }
                    self.subtitle_scan = self.video_preferences.as_ref().and_then(|prefs| {
                        prefs.vlc?;
                        source_options::SubtitleScan::start(self.token, self.active_path.as_deref()?,
                            prefs.source, &prefs.sub_folders)
                    });
                    self.last_meter_miss = None;
                    // Allow a full buffer wait even after a slow handshake.
                    self.load_started_at = Instant::now();
                    self.ever_loaded = true;
                    self.retry_count = 0;
                    self.retry_path = None;
                    self.next_retry_at = None;
                    // A (re)load supersedes any skip transition: the new
                    // file/URL already starts at the requested time.
                    self.skip = None;
                    self.snapshot.write().seek_in_progress = false;
                    if let Some(mpv) = self.mpv.as_mut() {
                        let _ = mpv.set_property("vo", VIDEO_OUTPUT);
                        let output = self.video_preferences.as_ref().and_then(|p| p.vlc).unwrap_or_default();
                        if let Err(error) = mpv.set_property("vid", if output.video { "auto" } else { "no" }) {
                            tracing::warn!(%error, token = self.token, "Could not apply video output");
                        }
                        if !output.audio {
                            if let Err(error) = mpv.set_property("mute", true) {
                                tracing::warn!(%error, token = self.token, "Could not mute disabled output");
                            }
                        }
                        // Re-apply explicit picks after a same-file
                        // restart (retry / queue replay): loadfile resets
                        // aid/sid to auto-selection, which made the
                        // user's sub/audio choices silently revert.
                        if let Some(aid) = self.user_audio_track_id {
                            let _ = mpv.set_property("aid", aid);
                        }
                        if self.user_subs_off {
                            let _ = mpv.set_property("sub-visibility", false);
                            let _ = mpv.set_property("sid", "no");
                        } else if let Some(sid) = self.user_sub_track_id {
                            let _ = mpv.set_property("sub-visibility", true);
                            let _ = mpv.set_property("sid", sid);
                        }
                    }
                    let duration = self.snapshot.read().duration_secs;
                    if std::mem::take(&mut self.remote.direct_start) {
                        self.pending_seek_secs = 0.0;
                    }
                    let zip_stream = self.remote.zip_buffer.is_some();
                    let cached_resume = self.pending_seek_secs > 0.0
                        && (zip_stream
                            || self.remote.disk.as_ref().is_some_and(|cache| {
                                cache.cached_span_at(duration, self.pending_seek_secs).is_some()
                            }));
                    let cache_ranges = self
                        .remote
                        .disk
                        .as_ref()
                        .is_some_and(crate::disk_cache::Session::supports_ranges);
                    let seek_blocked = remote_seek_blocked(
                        self.active_path.as_deref().is_some_and(is_remote_stream_path),
                        self.server_started_stream,
                        zip_stream,
                        cache_ranges,
                        cached_resume,
                        self.mpv.as_ref().is_some_and(supports_random_seek),
                    );
                    // Sequential sources expose their packet window after FileLoaded.
                    // Keep the checkpoint until the target becomes seekable, unless
                    // the disk cache or local ZIP proxy already holds the resume position.
                    if (!seek_blocked || cached_resume) && self.pending_seek_secs > 0.0 {
                        let target = self.pending_seek_secs;
                        let seek_mode = if zip_stream { "absolute+keyframes" } else { "absolute+exact" };
                        if let Some(mpv) = self.mpv.as_mut() {
                            if mpv
                                .command("seek", &[&target.to_string(), seek_mode])
                                .is_ok()
                            {
                                *self.seek_guard.lock() =
                                    Some((self.token, target, Instant::now()));
                                self.pending_seek_secs = 0.0;
                                if let Some(cache) = &self.remote.disk {
                                    cache.finish_resume();
                                }
                            }
                        }
                    } else if self.pending_seek_secs <= 0.0 {
                        if let Some(cache) = &self.remote.disk {
                            cache.finish_resume();
                        }
                    }
                    self.remote.fallback=None;
                    self.remote.ready();
                    let restore=self.remote.restore.take();
                    let paused = restore.is_some_and(|v| v.0);
                    if let Some(mpv) = self.mpv.as_mut() {
                        if let Some((_,speed))=restore {let _=mpv.set_property("speed",speed);}
                        if let Err(error) = mpv.set_property("pause", paused) {
                            let _ = self.event_tx.send(PlayerEvent::Fatal(format!(
                                "Could not start playback: {error}"
                            )));
                        }
                    }
                    let mpv_media_title = self
                        .active_path
                        .as_deref()
                        .filter(|p| is_remote_stream_path(p))
                        .and(self.mpv.as_ref())
                        .and_then(|mpv| {
                            read_mpv_remote_title(mpv, self.active_path.as_deref())
                        });
                    let chapters = self
                        .mpv
                        .as_ref()
                        .map(read_chapters)
                        .unwrap_or_default();
                    let file_size_bytes = self
                        .active_path
                        .as_ref()
                        .filter(|p| !is_remote_stream_path(p))
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| m.len())
                        .unwrap_or(0);
                    let mut updated_item_title = None;
                    {
                        let mut snapshot = self.snapshot.write();
                        snapshot.state = if paused {
                            PlaybackState::Paused
                        } else {
                            PlaybackState::Playing
                        };
                        snapshot.token = self.token;
                        snapshot.start_offset_secs = self.start_offset_secs;
                        snapshot.seek_blocked = seek_blocked;
                        snapshot.buffered_seek = None;
                        snapshot.queued_range = None;
                        snapshot.cache_pause = None;
                        snapshot.ram_ranges.clear(); snapshot.disk_ranges.clear();
                        snapshot.server_started_stream = self.server_started_stream;
                        snapshot.chapters = chapters;
                        snapshot.file_size_bytes = file_size_bytes;
                        snapshot.is_dolby_vision = false;
                        snapshot.error_message = None;
                        snapshot.retry_count = 0;
                        snapshot.retry_in_progress = false;
                        snapshot.next_retry_at_ms = 0;
                        if let Some(ref resolved) = mpv_media_title {
                            let cur_is_fallback = snapshot.title.as_deref().is_none_or(|t| {
                                t.eq_ignore_ascii_case("Remote Media")
                                    || t.eq_ignore_ascii_case("Shared video")
                                    || is_generic_or_opaque_remote_title(t)
                            });
                            if cur_is_fallback {
                                snapshot.title = Some(resolved.clone());
                                updated_item_title = Some(resolved.clone());
                            }
                        }
                        let _ = self.event_tx.send(PlayerEvent::StateChanged {
                            token: self.token,
                            state: snapshot.state,
                        });
                    }
                    if let (Some(path), Some(title)) = (self.active_path.clone(), updated_item_title) {
                        let _ = self.event_tx.send(PlayerEvent::ItemChanged {
                            token: self.token,
                            path,
                            title,
                        });
                    }
                }
                Event::PlaybackRestart => {
                    self.remote.mark("playback-restart");
                    // Force a fresh render and wake the UI thread after any handoff or
                    // intro/preview skip finishes seeking so the video frame never freezes.
                    self.refresh_frame = true;
                    if let Some(repaint) = &self.repaint {
                        let _ = repaint.try_send(());
                    }
                    let paused = self.mpv.as_ref().is_some_and(|mpv| mpv.get_property::<bool>("pause").unwrap_or(false));
                    let state = if paused { PlaybackState::Paused } else { PlaybackState::Playing };
                    {
                        let mut snap = self.snapshot.write();
                        snap.state = state;
                        if let Some(crate::VideoTransition::Seeking(at)) = snap.video_transition {
                            snap.video_transition = Some(crate::VideoTransition::AwaitingFrame(at));
                        }
                    }
                    let _ = self.event_tx.send(PlayerEvent::StateChanged { token: self.token, state });
                }
                Event::EndFile(0) => {
                    if let Some(path) = self.active_path.clone() {
                        let state = self.snapshot.read().clone();
                        let _ = self.event_tx.send(PlayerEvent::EndOfItem {
                            token: self.token,
                            path,
                            position_secs: state.position_secs,
                            duration_secs: state.duration_secs,
                        });
                    }
                    let stop = self.video_preferences.as_ref().and_then(|p| p.vlc).is_some_and(|p| p.stop_after_each);
                    let next = if stop { None } else { self.queue.advance_next() };
                    let _ = self.play_queue_path(next, self.token);
                    self.publish_queue();
                }
                Event::EndFile(reason) => {
                    // mpv sends EndFile(STOP=2) for the *previous* file
                    // when a quality switch / seek-restart / retry does
                    // loadfile-replace. That stale event must never count
                    // as a failure of the new load — only ERROR (4) and
                    // other genuine failures do. Non-EOF endings used to
                    // be swallowed (`EndFile(_) => {}`), which is exactly
                    // how a failed stream start surfaced as an infinite
                    // spinner / the raw "-13" with no recovery path.
                    const END_FILE_REASON_STOP: u32 = 2;
                    const END_FILE_REASON_QUIT: u32 = 3;
                    const END_FILE_REASON_REDIRECT: u32 = 5;
                    if !matches!(reason, END_FILE_REASON_STOP | END_FILE_REASON_QUIT | END_FILE_REASON_REDIRECT) {
                        self.handle_load_failure(mpv_error_from_end_file(reason), "");
                    }
                }
                Event::StartFile => {
                    self.dovi_filter_applied = false;
                    self.load_started_at = Instant::now();
                    self.ever_loaded = false;
                    if let Some(mpv) = self.mpv.as_mut() {
                        let _ = mpv.command("vf", &["remove", "@dovi"]);
                        let decoder = self.video_preferences.as_ref().map_or("auto-safe", VideoPreferences::hwdec);
                        let post = self.video_preferences.as_ref().is_some_and(|p| p.source.postprocess);
                        apply_deband(mpv, post, self.last_picture.6, false);
                        let _ = mpv.set_property("hwdec", decoder);
                    }
                    let mut snap = self.snapshot.write();
                    snap.state = PlaybackState::Loading;
                    snap.is_dolby_vision = false;
                }
                _ => {}
            }
        }
        // A terminal load stays idle until Retry or a new open changes state.
        if self.snapshot.read().state == PlaybackState::Error { return; }
        // Before FileLoaded, publish disk cache issues immediately instead of
        // waiting for mpv's network timeout. Once playback is already loaded,
        // keep draining cached frames until the decoder stalls on a missing gap.
        let disk_issue = self
            .remote
            .disk
            .as_ref()
            .and_then(|cache| cache.issue())
            .is_some();
        let decoder_stalled = self.ever_loaded
            && self
                .mpv
                .as_ref()
                .is_some_and(|m| m.get_property::<bool>("paused-for-cache").unwrap_or(false));
        if self.active_path.is_some() && disk_issue && (!self.ever_loaded || decoder_stalled) {
            self.next_retry_at = None;
            self.handle_load_failure(-13, "");
            return;
        }
        // Scheduled automatic retries (backoff) fire here; pump() runs
        // every UI frame, so no extra thread/timer is needed.
        self.pump_retries();
        // Watchdog: a stream (especially a cold transcode) that never
        // reaches FileLoaded is a load failure, not an endless spinner.
        // mpv normally also emits EndFile(ERROR) for this; the watchdog
        // covers the cases where it does not (e.g. stalled open).
        if !self.ever_loaded
            && self.active_path.is_some()
            && self.next_retry_at.is_none()
            && self.load_started_at.elapsed() > std::time::Duration::from_secs(70)
        {
            self.handle_load_failure(-13, "load timed out");
        }
        self.advance_skip();
        if self.last_snapshot.elapsed().as_millis() >= 34 {
            // While a skip transition runs, the snapshot position is the
            // committed target held by the UI; mpv's time-pos still reports
            // the pre-seek frame, so do not overwrite it mid-transition.
            let skip_running = self.skip.is_some();
            // During a remote reopen mpv can still report the prior stream's
            // timestamps. Don't combine them with the new stream's offset.
            if let Some(mpv) = self.mpv.as_mut().filter(|_| self.ever_loaded) {
                let (limited, position) = {
                    let snap = self.snapshot.read();
                    (snap.seek_blocked || snap.buffered_seek.is_some(), snap.position_secs)
                };
                // While restoring, the snapshot holds the requested time. Locate
                // retained packets using the decoder's actual playhead instead.
                let position = if self.pending_seek_secs > 0. {
                    mpv.get_property::<f64>("time-pos").unwrap_or_default()
                } else {
                    position
                };
                if self.active_path.as_deref().is_some_and(is_remote_stream_path)
                    && self.remote.timeline_sample.is_none_or(|t| t.elapsed().as_millis() >= 250)
                {
                    let now = Instant::now();
                    self.remote.timeline_sample = Some(now);
                    let transfer = self.remote.transfer(mpv, now);
                    let ranges = self.remote.disk.as_ref().and_then(|d| d.range_stats());
                    let playback_byte = (self.remote.zip_buffer.is_some() || self.remote.disk.is_some())
                        .then_some(()).and_then(|_| {
                        if mpv.get_property::<bool>("seeking").unwrap_or(false) {
                            return None;
                        }
                        let pos = u64::try_from(mpv.get_property::<i64>("stream-pos").ok()?).ok()?;
                        let queued = u64::try_from(crate::remote::forward_bytes(mpv)?).ok()?;
                        Some(pos.saturating_sub(queued))
                    });
                    let duration = self.snapshot.read().duration_secs;
                    if let Some(cache) = &self.remote.disk {
                        let (state, seeking, pos) = {
                            let snap = self.snapshot.read();
                            (snap.state, snap.seek_in_progress, snap.position_secs)
                        };
                        cache.observe_playback(state, seeking, pos, playback_byte);
                        cache.protect_playhead(playback_byte);
                    }
                    let disk = self.remote.disk.as_ref().map(|cache| cache.timeline(duration)).unwrap_or_default();
                    let queued = crate::remote::queued_range(mpv, self.start_offset_secs);
                    let ram = crate::remote::packet_ranges(mpv).into_iter()
                        .map(|(a,b)| (a + self.start_offset_secs, b + self.start_offset_secs)).collect();
                    let mut snap = self.snapshot.write();
                    if snap.token == self.token && snap.state != PlaybackState::Loading {
                        snap.transfer = transfer;
                        snap.zip_connections = ranges.map(|(active, limit, _)| (active, limit));
                        snap.range_stats = ranges.map(|(_,_,stats)| stats);
                        snap.zip_byte_position = if snap.seek_in_progress || self.remote.zip_buffer.is_none() {
                            None
                        } else {
                            playback_byte
                        };
                        snap.disk_ranges = disk;
                        snap.ram_ranges = ram;
                        snap.queued_range = queued.filter(|_| !snap.seek_in_progress);
                        snap.sequential_only = self
                            .remote
                            .disk
                            .as_ref()
                            .is_some_and(crate::disk_cache::Session::is_sequential);
                    }
                }
                let duration = self.snapshot.read().duration_secs;
                let cache_ranges = self
                    .remote
                    .disk
                    .as_ref()
                    .is_some_and(crate::disk_cache::Session::supports_ranges);
                let disk_window = self.remote.disk.as_ref().and_then(|cache| {
                    cache.sequential_window(duration).or_else(|| {
                        // Only clamp seeking to a warm disk-cached span when random
                        // seeking is not yet available (e.g., while the server handshake
                        // is still in flight during resume).
                        if !limited && self.pending_seek_secs <= 0. {
                            return None;
                        }
                        if cache_ranges || supports_random_seek(mpv) {
                            return None;
                        }
                        let probe = if self.pending_seek_secs > 0. {
                            self.pending_seek_secs
                        } else {
                            position
                        };
                        cache.cached_span_at(duration, probe)
                    })
                });
                if let Some(disk) = disk_window {
                    let packets = crate::remote::buffered_seek(mpv, position);
                    let window = cached_seek_window(disk, packets, position)
                        .or_else(|| {
                            (self.pending_seek_secs > 0.
                                && disk.1 > disk.0
                                && self.pending_seek_secs >= disk.0 - 1.
                                && self.pending_seek_secs <= disk.1)
                                .then_some(disk)
                        });
                    let mut snap = self.snapshot.write();
                    if snap.token == self.token && snap.state != PlaybackState::Loading {
                        snap.buffered_seek = window;
                        snap.seek_blocked = window.is_none();
                    }
                } else if limited && !skip_running {
                    let random = cache_ranges || supports_random_seek(mpv);
                    let window = if random { None } else { crate::remote::buffered_seek(mpv, position) };
                    let mut snap = self.snapshot.write();
                    if snap.token == self.token && snap.state != PlaybackState::Loading {
                        snap.buffered_seek = window;
                        snap.seek_blocked = !random && window.is_none();
                    }
                }
                if !skip_running && self.pending_seek_secs > 0. {
                    let target = self.pending_seek_secs;
                    let zip_stream = self.remote.zip_buffer.is_some();
                    let disk_ready = self.remote.disk.as_ref().is_some_and(|cache| {
                        cache.cached_span_at(duration, target).is_some()
                    });
                    let snap = self.snapshot.read();
                    if snap.state == PlaybackState::Error { return; }
                    let ready = zip_stream
                        || disk_ready
                        || (!snap.seek_blocked
                            && snap.buffered_seek.is_none_or(|(a, b)| (a..=b).contains(&target)));
                    let finite = snap.duration_secs > 0.;
                    drop(snap);
                    let seek_mode = if zip_stream { "absolute+keyframes" } else { "absolute+exact" };
                    let issued = ready && mpv.command("seek", &[&target.to_string(), seek_mode]).is_ok();
                    if issued || self.load_started_at.elapsed().as_secs() >= 30 {
                        if let Some(cache) = &self.remote.disk {
                            cache.finish_resume();
                        }
                        if !issued && finite {
                            // Never silently replace a saved checkpoint with playback at zero.
                            self.halt_decoder_on_error();
                            let mut snap = self.snapshot.write();
                            if snap.state != PlaybackState::Error {
                                let reason = "VAL-113".to_owned();
                                snap.state = PlaybackState::Error;
                                snap.error_message = Some(reason.clone());
                                if let Some(path) = self.active_path.clone() {
                                    let _ = self.event_tx.send(PlayerEvent::LoadFailed {
                                        token: self.token, path, reason, recoverable: true,
                                    });
                                }
                            }
                            return;
                        }
                        if issued {
                            *self.seek_guard.lock() = Some((self.token, target, Instant::now()));
                        }
                        self.pending_seek_secs = 0.;
                    }
                }
                if !skip_running {
                    if let Ok(value) = mpv.get_property::<f64>("time-pos") {
                        let position = media_position(value, self.start_offset_secs);
                        let guarded = self.seek_guard.lock().is_some();
                        let is_seeking_prop = guarded && mpv.get_property::<bool>("seeking").unwrap_or(false);
                        let hold_guard = {
                            let mut guard = self.seek_guard.lock();
                            if let Some((gtok, gpos, gt)) = *guard {
                                let max_hold_ms = if is_seeking_prop { 5000 } else { 2000 };
                                if gtok == self.token && gt.elapsed().as_millis() < max_hold_ms {
                                    if is_seeking_prop || (position - gpos).abs() > 1.75 {
                                        true
                                    } else {
                                        *guard = None;
                                        false
                                    }
                                } else {
                                    *guard = None;
                                    false
                                }
                            } else {
                                false
                            }
                        };
                        if !hold_guard && self.pending_seek_secs <= 0. {
                            self.snapshot.write().position_secs = position;
                        }
                    }
                }
                if let Ok(value) = mpv.get_property::<f64>("duration") {
                    let duration = value + self.start_offset_secs;
                    self.snapshot.write().duration_secs = duration;
                    if let Some(cache) = &self.remote.disk {
                        cache.set_duration(duration);
                    }
                }
                if self.last_tracks.elapsed().as_millis() >= 250 {
                    if self.video_preferences.as_ref().is_some_and(|p| p.collect_stats) {
                        let metric = |key: &str| mpv.get_property::<f64>(key).ok()
                            .filter(|v| v.is_finite() && *v >= 0.);
                        let stats = crate::PlaybackDiagnostics {
                            dropped: mpv.get_property::<i64>("decoder-frame-drop-count").ok().filter(|v| *v >= 0),
                            video_bps: metric("video-bitrate"),
                            audio_bps: metric("audio-bitrate"),
                            cache_secs: metric("demuxer-cache-duration"),
                        };
                        self.snapshot.write().diagnostics = (stats != Default::default()).then_some(stats);
                    }
                    if let Ok(gamma) = mpv.get_property::<String>("video-params/gamma") {
                        let is_hdr = matches!(gamma.as_str(), "pq" | "hlg" | "st2084" | "smpte2084" | "arib-std-b67");
                        self.snapshot.write().is_hdr = is_hdr;
                    }
                    let cm = mpv.get_property::<String>("video-params/colormatrix").unwrap_or_default();
                    let dv_prof = mpv.get_property::<i64>("video-params/dolby-vision-profile").unwrap_or(0);
                    if (cm == "dolbyvision" || dv_prof > 0) && !self.dovi_filter_applied {
                        self.dovi_filter_applied = true;
                        let _ = mpv.set_property("hwdec", "auto-copy");
                        let _ = mpv.set_property("deband", "no");
                        let _ = mpv.set_property("scale", "bilinear");
                        let _ = mpv.command("vf", &["remove", "@dovi"]);
                        let _ = mpv.command(
                            "vf",
                            &[
                                "add",
                                "@dovi:libplacebo=apply_dolbyvision=true:tonemapping=bt.2446a:gamut_mode=perceptual:colorspace=bt709:color_primaries=bt709:color_trc=bt709:format=nv12:dithering=none:upscaler=bilinear:downscaler=bilinear",
                            ],
                        );
                        self.snapshot.write().is_dolby_vision = true;
                    }
                    if let Ok(codec) = mpv.get_property::<String>("video-codec") {
                        self.snapshot.write().video_codec = Some(codec);
                    }
                    if let (Ok(w), Ok(h)) = (mpv.get_property::<i64>("width"), mpv.get_property::<i64>("height")) {
                        let mut snap = self.snapshot.write();
                        snap.video_width = w;
                        snap.video_height = h;
                    }
                    if let Ok(fps) = mpv.get_property::<f64>("container-fps") {
                        self.snapshot.write().video_fps = fps;
                    }
                    if let Ok(pix) = mpv.get_property::<String>("video-params/pixelformat") {
                        let is_10bit = pix.contains("p010") || pix.contains("p10") || pix.contains("10le") || pix.contains("10be");
                        let mut snap = self.snapshot.write();
                        snap.is_10bit = is_10bit;
                        snap.pixel_format = Some(pix);
                    }
                    if let Ok(hw) = mpv.get_property::<String>("hwdec-current") {
                        self.snapshot.write().hwdec_current = if hw.is_empty() || hw == "no" { None } else { Some(hw) };
                    }
                }
                if let Ok(value) = mpv.get_property::<f64>("volume") {
                    self.snapshot.write().volume = value;
                }
                if let Ok(value) = mpv.get_property::<f64>("speed") {
                    self.snapshot.write().speed = value;
                }
                if let Ok(value) = mpv.get_property::<bool>("mute") {
                    self.snapshot.write().muted = value;
                }
                // Metadata is unavailable until the first decoded audio frame.
                if self.last_meter_miss.is_none_or(|t| t.elapsed().as_millis() >= 150) {
                    let peak = meter_peak(mpv);
                    self.last_meter_miss = peak.is_none().then(Instant::now);
                    self.snapshot.write().audio_peak = peak.unwrap_or_default();
                }
                if let Ok(paused) = mpv.get_property::<bool>("pause") {
                    let cache_paused = mpv.get_property::<bool>("paused-for-cache").unwrap_or(false);
                    // mpv reports progress toward its active cache-pause threshold,
                    // including changes to the wait target during recovery.
                    let filling = cache_paused && !paused
                        && !mpv.get_property::<bool>("seeking").unwrap_or(true);
                    let percent = if filling && mpv.get_property::<f64>("demuxer-cache-duration")
                        .is_ok_and(|secs| secs.is_finite() && secs >= 0.) {
                        mpv.get_property::<i64>("cache-buffering-state").ok()
                            .filter(|v| (0..100).contains(v)).map(|v| v as u8)
                    } else { None };
                    let mut snap = self.snapshot.write();
                    snap.cache_pause = (filling && !snap.seek_in_progress && !snap.retry_in_progress)
                        .then(|| (snap.cache_pause.map_or_else(Instant::now, |p| p.0), percent));
                    if snap.state == PlaybackState::Playing && (paused || cache_paused) {
                        snap.state = if cache_paused { PlaybackState::Buffering } else { PlaybackState::Paused };
                    } else if !paused && !cache_paused
                        && (snap.state == PlaybackState::Paused
                            || (self.ever_loaded && matches!(snap.state, PlaybackState::Buffering | PlaybackState::Loading)))
                    {
                        snap.state = PlaybackState::Playing;
                    }
                }
                if self.last_tracks.elapsed().as_millis() >= 250 {
                    if mpv.get_property::<bool>("cache-on-disk").unwrap_or(false) {
                        let size = self.video_preferences.as_ref().map_or(0, |p| p.source.timeshift_size);
                        let used = mpv.get_property::<i64>("demuxer-cache-state/file-cache-bytes").ok();
                        source_options::limit_timeshift(mpv, size, used, self.token);
                    }
                    let mut tracks = read_tracks(mpv, false);
                    // Explicit user picks (this item) beat the one-shot
                    // auto-resolve below: applying them here keeps the
                    // snapshot truthful and stops the auto path from
                    // stomping a subtitle/audio choice made moments ago.
                    if let Some(aid) = self.user_audio_track_id {
                        if tracks.iter().any(|t| t.kind == "audio" && t.id == aid) {
                            let audio_sel = tracks.iter().any(|t| t.kind == "audio" && t.id == aid && t.selected);
                            if !audio_sel {
                                let _ = mpv.set_property("aid", aid);
                            }
                            for t in &mut tracks {
                                if t.kind == "audio" {
                                    t.selected = t.id == aid;
                                }
                            }
                        }
                    }
                    if self.user_subs_off {
                        let sub_sel = tracks.iter().any(|t| t.kind == "sub" && t.selected);
                        if sub_sel {
                            let _ = mpv.set_property("sub-visibility", false);
                            let _ = mpv.set_property("sid", "no");
                            for t in &mut tracks {
                                if t.kind == "sub" {
                                    t.selected = false;
                                }
                            }
                        }
                        if !tracks.is_empty() {
                            self.auto_sub_resolved_path = self.active_path.clone();
                        }
                    } else if let Some(sid) = self.user_sub_track_id {
                        if tracks.iter().any(|t| t.kind == "sub" && t.id == sid) {
                            let _ = mpv.set_property("sub-visibility", true);
                            let sub_sel = tracks.iter().any(|t| t.kind == "sub" && t.id == sid && t.selected);
                            if !sub_sel {
                                let _ = mpv.set_property("sid", sid);
                            }
                            for t in &mut tracks {
                                if t.kind == "sub" {
                                    t.selected = t.id == sid;
                                }
                            }
                            self.auto_sub_resolved_path = self.active_path.clone();
                        }
                    }
                    let sub_tracks: Vec<_> = tracks.iter().filter(|t| t.kind == "sub").cloned().collect();
                    let allow_auto_sub =
                        self.subtitles_enabled && !self.preferred_sub_lang.eq_ignore_ascii_case("off");
                    let not_resolved_yet = self.auto_sub_resolved_path != self.active_path;
                    if not_resolved_yet && !sub_tracks.is_empty() {
                        if allow_auto_sub {
                            let target_id = if !sub_tracks.iter().any(|t| t.selected) {
                                pick_preferred_sub_track(&sub_tracks, &self.preferred_sub_lang)
                            } else {
                                None
                            };
                            if let Some(id) = target_id {
                                let _ = mpv.set_property("sub-visibility", true);
                                let _ = mpv.set_property("sid", id.to_string());
                                for t in &mut tracks {
                                    if t.kind == "sub" {
                                        t.selected = t.id == id;
                                    }
                                }
                            }
                        } else {
                            let _ = mpv.set_property("sub-visibility", false);
                            let _ = mpv.set_property("sid", "no");
                            for t in &mut tracks {
                                if t.kind == "sub" {
                                    t.selected = false;
                                }
                            }
                        }
                        self.auto_sub_resolved_path = self.active_path.clone();
                    }
                    // PGS already positions its pixels within a full-frame canvas.
                    // Only use the measured window when the track is unambiguous.
                    let pgs = |t: &&crate::PlayerTrack| t.kind == "sub" && !t.external
                        && matches!(t.codec.as_deref(), Some("hdmv_pgs_subtitle" | "pgs"));
                    let mut bitmap_tracks = tracks.iter().filter(pgs);
                    let inset = if bitmap_tracks.next().is_some_and(|t| t.selected)
                        && bitmap_tracks.next().is_none()
                    {
                        self.remote.disk.as_ref().map_or(0., |cache| cache.pgs_margin_percent())
                    } else { 0. };
                    if self.authored_sub_inset != inset {
                        self.authored_sub_inset = inset;
                        let position = subtitle_position(self.preferred_sub_pos, self.timeline_sub_pos, inset);
                        let _ = mpv.set_property("sub-pos", position);
                    }
                    let matrix = self.video_preferences.as_ref().is_some_and(|p| p.vlc.is_some())
                        && playback_audio::matrix_needed(&self.last_audio_effects, &tracks);
                    if matrix != self.matrix_active {
                        match playback_audio::set_matrix(mpv, matrix, self.token) {
                            Ok(()) => self.matrix_active = matrix,
                            Err(error) => tracing::warn!(token = self.token, %error, "Could not change matrix decoding"),
                        }
                    }
                    self.snapshot.write().tracks = tracks;
                    self.last_tracks = Instant::now();
                }
                if self.last_audio_devices.elapsed().as_millis() >= 5000 {
                    let devs = read_audio_devices(mpv);
                    let cur = mpv
                        .get_property::<String>("audio-device")
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| self.preferred_audio_device.clone());
                    let mut snap = self.snapshot.write();
                    if !devs.is_empty() {
                        snap.audio_devices = devs;
                    }
                    snap.audio_device = cur;
                    self.last_audio_devices = Instant::now();
                }
            }
            if self.ever_loaded && self.active_path.as_deref().is_some_and(is_remote_stream_path) {
                let (remaining, disk_ahead) = {
                    let s = self.snapshot.read();
                    let pos = s.position_secs;
                    let disk_ahead = s
                        .disk_ranges
                        .iter()
                        .filter(|&&(a, b)| b > a && a <= pos && b >= pos)
                        .map(|&(_, b)| (b - pos).max(0.0))
                        .fold(0.0_f64, f64::max);
                    (s.duration_secs - pos, disk_ahead)
                };
                if let Some(starving) = self
                    .mpv
                    .as_ref()
                    .and_then(|m| self.remote.sample_with_disk(m, remaining, disk_ahead))
                {
                    self.snapshot.write().remote_starving = starving;
                }
            }
            self.poll_switch();
            self.pump_auto_quality();
            if let Some(target) = self.pending_restart_secs {
                if self.seek_restart_in_flight.elapsed() >= std::time::Duration::from_millis(120) {
                    self.pending_restart_secs = None;
                    self.restart_at_media_time(target);
                }
            }
            let position = {
                let state = self.snapshot.read();
                PlayerEvent::Position {
                    token: state.token,
                    position_secs: state.position_secs,
                    duration_secs: state.duration_secs,
                }
            };
            let _ = self.event_tx.send(position);
            self.last_snapshot = Instant::now();
        }
    }

    fn ensure_render_context(&mut self) -> Result<(), String> {
        if cfg!(test) { return Ok(()); }
        if self.render_context.is_some() {
            return Ok(());
        }
        let mpv = self
            .mpv
            .as_ref()
            .ok_or_else(|| "libmpv is unavailable".to_owned())?;
        self.render_context = Some(Self::create_context(mpv, self.repaint.as_deref())?);
        Ok(())
    }

    fn create_context(mpv: &Mpv, repaint: Option<&Sender<()>>) -> Result<NonNull<mpv_sys::mpv_render_context>, String> {
        let api_type = mpv_sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void;
        let mut init_params = mpv_sys::mpv_opengl_init_params {
            get_proc_address: Some(mpv_get_gl_proc),
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        // The render thread also reads synchronous mpv properties. Advanced
        // control can deadlock those reads while mpv waits for a frame update.
        let mut advanced_control: std::os::raw::c_int = 0;
        let mut params = [
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: api_type,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut init_params as *mut mpv_sys::mpv_opengl_init_params).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_ADVANCED_CONTROL,
                data: (&mut advanced_control as *mut std::os::raw::c_int).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context = std::ptr::null_mut();
        let result = unsafe {
            mpv_sys::mpv_render_context_create(
                &mut context,
                mpv.ctx.as_ptr(),
                params.as_mut_ptr(),
            )
        };
        if result < 0 {
            return Err(format!(
                "Could not initialize video render context (mpv error {result})"
            ));
        }
        unsafe {
            mpv_sys::mpv_render_context_set_update_callback(
                context,
                Some(on_mpv_update),
                repaint.map_or(std::ptr::null_mut(), |tx|
                    std::ptr::from_ref(tx).cast_mut().cast()),
            );
        }
        let _ = mpv.set_property("vo", VIDEO_OUTPUT);
        let _ = mpv.set_property("vid", "auto");
        let _ = mpv.set_property("hr-seek", "no");
        let _ = mpv.set_property("hr-seek-framedrop", "yes");
        // Render context creation can follow load_path. Keep its per-source cache limits.
        NonNull::new(context).ok_or_else(|| "missing render context".into())
    }

    fn render_frame(&mut self, fbo: i32, width: i32, height: i32, cached: bool) -> Result<bool, String> {
        if self.mpv.is_none() {
            return Ok(false);
        }
        self.ensure_render_context()?;
        self.drive_standby();
        let context = self
            .render_context
            .as_ref()
            .ok_or_else(|| "video render context unavailable".to_owned())?;
        let updates = unsafe { mpv_sys::mpv_render_context_update(context.as_ptr()) };
        if cached && !self.refresh_frame && updates == 0 { return Ok(false); }
        let mut target = mpv_sys::mpv_opengl_fbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        // The macOS window thread must keep dispatching events even if the
        // display clock stalls during a minimize/restore transition.
        let mut block_for_target = i32::from(!cfg!(target_os = "macos")
            && self.snapshot.read().state == PlaybackState::Playing);
        let mut flip_y = 1;
        let mut params = [
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut target as *mut mpv_sys::mpv_opengl_fbo).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut i32).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block_for_target as *mut i32).cast(),
            },
            mpv_sys::mpv_render_param {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let result =
            unsafe { mpv_sys::mpv_render_context_render(context.as_ptr(), params.as_mut_ptr()) };
        if result < 0 {
            return Err(format!("Video frame render failed (mpv error {result})"));
        }
        unsafe { mpv_sys::mpv_render_context_report_swap(context.as_ptr()) };
        if self.refresh_frame {
            let mut snap = self.snapshot.write();
            if let Some(crate::VideoTransition::AwaitingFrame(at)) = snap.video_transition {
                // A late frame must not restart an already expired fade.
                snap.video_transition = (at.elapsed() < Duration::from_millis(350))
                    .then(|| crate::VideoTransition::Presented(Instant::now()));
            }
            self.refresh_frame = false;
        }
        if self.remote.frame && !cached {self.remote.mark("frame-rendered");self.remote.frame=false;}
        Ok(true)
    }

    fn shutdown(&mut self) {
        self.standby.take();
        self.retired.clear();
        self.remote.disk = None;
        if let Some(context) = self.render_context.take() {
            unsafe { mpv_sys::mpv_render_context_free(context.as_ptr()) };
        }
        if let Some(mpv) = self.mpv.take() {
            let _ = mpv.command("quit", &[]);
        }
        self.snapshot.write().state = PlaybackState::Idle;
    }
}

fn media_position(time_pos: f64, stream_start: f64) -> f64 {
    time_pos + stream_start
}

// Measure only the overall peak, resetting each audio frame so a loud
// sample cannot pin the indicator for the rest of the episode.
const AUDIO_METER: &str = "@valor-meter:lavfi=[astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=Peak_level]";

fn meter_peak(mpv: &Mpv) -> Option<f32> {
    let db = mpv.get_property::<String>("af-metadata/valor-meter/lavfi.astats.Overall.Peak_level")
        .ok()?.parse::<f32>().ok()?;
    if db == f32::NEG_INFINITY { return Some(0.); }
    db.is_finite().then(|| 10_f32.powf(db.min(0.) / 20.))
}

fn read_tracks(mpv: &Mpv, video_only: bool) -> Vec<crate::PlayerTrack> {
    let Ok(name) = CString::new("track-list") else {
        return Vec::new();
    };
    let mut node: mpv_sys::mpv_node = unsafe { std::mem::zeroed() };
    let result = unsafe {
        mpv_sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            mpv_sys::mpv_format_MPV_FORMAT_NODE,
            &mut node as *mut _ as *mut c_void,
        )
    };
    if result < 0 {
        return Vec::new();
    }
    let tracks = if node.format == mpv_sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        unsafe {
            let list = node.u.list;
            if list.is_null() || (*list).num <= 0 || (*list).num > 4096 {
                Vec::new()
            } else {
                (0..(*list).num as usize)
                    .filter_map(|index| {
                        let item = &*(*list).values.add(index);
                        if item.format != mpv_sys::mpv_format_MPV_FORMAT_NODE_MAP {
                            return None;
                        }
                        let fields = (*item.u.list).num;
                        if fields <= 0 || fields > 128 {
                            return None;
                        }
                        let mut track = crate::PlayerTrack::default();
                        for field in 0..fields as usize {
                            let key = *(*item.u.list).keys.add(field);
                            if key.is_null() {
                                continue;
                            }
                            let key = std::ffi::CStr::from_ptr(key).to_string_lossy();
                            let value = &*(*item.u.list).values.add(field);
                            match key.as_ref() {
                                "id" if value.format == mpv_sys::mpv_format_MPV_FORMAT_INT64 => {
                                    track.id = value.u.int64
                                }
                                "type" => track.kind = node_string(value).unwrap_or_default(),
                                "title" => track.title = node_string(value),
                                "lang" => track.language = node_string(value),
                                "codec" => track.codec = node_string(value),
                                "demux-channel-count" if value.format == mpv_sys::mpv_format_MPV_FORMAT_INT64 => {
                                    track.channels = Some(value.u.int64.to_string());
                                }
                                "demux-channel-count" => track.channels = node_string(value),
                                "selected"
                                    if value.format == mpv_sys::mpv_format_MPV_FORMAT_FLAG =>
                                {
                                    track.selected = value.u.flag != 0
                                }
                                "default"
                                    if value.format == mpv_sys::mpv_format_MPV_FORMAT_FLAG =>
                                {
                                    track.is_default = value.u.flag != 0
                                }
                                "external"
                                    if value.format == mpv_sys::mpv_format_MPV_FORMAT_FLAG =>
                                {
                                    track.external = value.u.flag != 0
                                }
                                _ => {}
                            }
                        }
                        (if video_only {track.kind=="video"} else {matches!(track.kind.as_str(),"audio"|"sub")}).then_some(track)
                    })
                    .collect()
            }
        }
    } else {
        Vec::new()
    };
    unsafe {
        mpv_sys::mpv_free_node_contents(&mut node);
    }
    tracks
}

fn read_chapters(mpv: &Mpv) -> Vec<crate::PlayerChapter> {
    let Ok(name) = CString::new("chapter-list") else {
        return Vec::new();
    };
    let mut node: mpv_sys::mpv_node = unsafe { std::mem::zeroed() };
    let result = unsafe {
        mpv_sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            mpv_sys::mpv_format_MPV_FORMAT_NODE,
            &mut node as *mut _ as *mut c_void,
        )
    };
    if result < 0 {
        return Vec::new();
    }
    let chapters = if node.format == mpv_sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        unsafe {
            let list = node.u.list;
            if list.is_null() || (*list).num <= 0 || (*list).num > 1024 {
                Vec::new()
            } else {
                (0..(*list).num as usize)
                    .filter_map(|index| {
                        let item = &*(*list).values.add(index);
                        if item.format != mpv_sys::mpv_format_MPV_FORMAT_NODE_MAP {
                            return None;
                        }
                        let fields = (*item.u.list).num;
                        if fields <= 0 || fields > 64 {
                            return None;
                        }
                        let mut title = String::new();
                        let mut start_secs = None;
                        for field in 0..fields as usize {
                            let key = *(*item.u.list).keys.add(field);
                            if key.is_null() {
                                continue;
                            }
                            let key = std::ffi::CStr::from_ptr(key).to_string_lossy();
                            let value = &*(*item.u.list).values.add(field);
                            match key.as_ref() {
                                "title" => {
                                    if let Some(t) = node_string(value) {
                                        title = t;
                                    }
                                }
                                "time" => {
                                    if value.format == mpv_sys::mpv_format_MPV_FORMAT_DOUBLE {
                                        start_secs = Some(value.u.double_);
                                    } else if value.format == mpv_sys::mpv_format_MPV_FORMAT_INT64 {
                                        start_secs = Some(value.u.int64 as f64);
                                    }
                                }
                                _ => {}
                            }
                        }
                        let start = start_secs?;
                        if title.trim().is_empty() {
                            title = format!("Chapter {}", index + 1);
                        }
                        Some(crate::PlayerChapter {
                            title,
                            start_secs: start,
                        })
                    })
                    .collect()
            }
        }
    } else {
        Vec::new()
    };
    unsafe {
        mpv_sys::mpv_free_node_contents(&mut node);
    }
    chapters
}

unsafe fn node_string(node: &mpv_sys::mpv_node) -> Option<String> {
    if node.format != mpv_sys::mpv_format_MPV_FORMAT_STRING || node.u.string.is_null() {
        return None;
    }
    Some(
        std::ffi::CStr::from_ptr(node.u.string)
            .to_string_lossy()
            .into_owned(),
    )
}

unsafe extern "C" fn on_mpv_update(context: *mut c_void) {
    // Only signal the UI here. Calling mpv or waiting on its lock can deadlock.
    if let Some(tx) = unsafe { context.cast::<Sender<()>>().as_ref() } {
        let _ = tx.try_send(());
    }
}

pub(crate) unsafe extern "C" fn mpv_get_gl_proc(
    _context: *mut c_void,
    name: *const std::os::raw::c_char,
) -> *mut c_void {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    #[cfg(windows)]
    {
        use std::os::raw::c_char;
        #[link(name = "opengl32")]
        unsafe extern "system" {
            fn wglGetProcAddress(name: *const c_char) -> *mut c_void;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
        }

        let address = unsafe { wglGetProcAddress(name) };
        let addr_val = address as usize;
        if addr_val > 3 && (address as isize) != -1 {
            return address;
        }

        static OPENGL: OnceLock<usize> = OnceLock::new();
        let module = *OPENGL.get_or_init(|| unsafe {
            GetModuleHandleA(c"opengl32.dll".as_ptr()) as usize
        });
        if module != 0 {
            let address = unsafe { GetProcAddress(module as *mut c_void, name) };
            if !address.is_null() {
                return address;
            }
        }
        std::ptr::null_mut()
    }
    #[cfg(unix)]
    {
        let Ok(name_str) = (unsafe { std::ffi::CStr::from_ptr(name) }).to_str() else {
            return std::ptr::null_mut();
        };
        native_gl_proc(&(), name_str)
    }
}

impl Drop for PlayerCore {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn expand_lang_list(code: &str) -> String {
    let trimmed = code.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("auto")
        || trimmed.eq_ignore_ascii_case("off")
    {
        return String::new();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "eng" | "en" | "english" => "eng,en,English".to_string(),
        "hin" | "hi" | "hindi" => "hin,hi,Hindi".to_string(),
        "jpn" | "ja" | "japanese" => "jpn,ja,Japanese".to_string(),
        "kor" | "ko" | "korean" => "kor,ko,Korean".to_string(),
        "spa" | "es" | "spanish" => "spa,es,Spanish".to_string(),
        "fre" | "fra" | "fr" | "french" => "fre,fra,fr,French".to_string(),
        "ger" | "deu" | "de" | "german" => "ger,deu,de,German".to_string(),
        "por" | "pt" | "portuguese" => "por,pt,Portuguese".to_string(),
        "ita" | "it" | "italian" => "ita,it,Italian".to_string(),
        "chi" | "zho" | "zh" | "chinese" => "chi,zho,zh,Chinese".to_string(),
        "ara" | "ar" | "arabic" => "ara,ar,Arabic".to_string(),
        _ => trimmed.to_string(),
    }
}

fn pick_preferred_sub_track(sub_tracks: &[crate::PlayerTrack], pref_lang: &str) -> Option<i64> {
    let expanded = expand_lang_list(pref_lang);
    let wanted: Vec<String> = expanded
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if !wanted.is_empty() {
        if let Some(tr) = sub_tracks.iter().find(|t| {
            t.language.as_deref().is_some_and(|l| {
                let low = l.to_ascii_lowercase();
                wanted.iter().any(|w| low == *w || low.contains(w))
            }) || t.title.as_deref().is_some_and(|ttl| {
                let low = ttl.to_ascii_lowercase();
                wanted.iter().any(|w| w.len() >= 3 && low.contains(w))
            })
        }) {
            return Some(tr.id);
        }
    }
    sub_tracks
        .iter()
        .find(|t| t.is_default)
        .or_else(|| sub_tracks.first())
        .map(|t| t.id)
}

fn apply_track_preferences_to_mpv(
    mpv: &Mpv,
    default_audio_lang: &str,
    default_sub_lang: &str,
    subtitles_enabled: bool,
    audio_device: &str,
) {
    let alang = expand_lang_list(default_audio_lang);
    let slang = expand_lang_list(default_sub_lang);
    let _ = mpv.set_property("alang", alang.as_str());
    let _ = mpv.set_property("slang", slang.as_str());
    let subs_on = subtitles_enabled && !default_sub_lang.eq_ignore_ascii_case("off");
    let _ = mpv.set_property("sub-visibility", subs_on);
    let dev = if audio_device.trim().is_empty() {
        "auto"
    } else {
        audio_device.trim()
    };
    let _ = mpv.set_property("audio-device", dev);
}

fn read_audio_devices(mpv: &Mpv) -> Vec<PlayerAudioDevice> {
    let Ok(name) = CString::new("audio-device-list") else {
        return Vec::new();
    };
    let mut node: mpv_sys::mpv_node = unsafe { std::mem::zeroed() };
    let result = unsafe {
        mpv_sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            mpv_sys::mpv_format_MPV_FORMAT_NODE,
            &mut node as *mut _ as *mut c_void,
        )
    };
    if result < 0 {
        return Vec::new();
    }
    let devices = if node.format == mpv_sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        unsafe {
            let list = node.u.list;
            if list.is_null() || (*list).num <= 0 || (*list).num > 512 {
                Vec::new()
            } else {
                (0..(*list).num as usize)
                    .filter_map(|index| {
                        let item = &*(*list).values.add(index);
                        if item.format != mpv_sys::mpv_format_MPV_FORMAT_NODE_MAP {
                            return None;
                        }
                        let fields = (*item.u.list).num;
                        if fields <= 0 || fields > 32 {
                            return None;
                        }
                        let mut dev = PlayerAudioDevice::default();
                        for field in 0..fields as usize {
                            let key = *(*item.u.list).keys.add(field);
                            if key.is_null() {
                                continue;
                            }
                            let key = std::ffi::CStr::from_ptr(key).to_string_lossy();
                            let value = &*(*item.u.list).values.add(field);
                            match key.as_ref() {
                                "name" => dev.name = node_string(value).unwrap_or_default(),
                                "description" => {
                                    dev.description = node_string(value).unwrap_or_default()
                                }
                                _ => {}
                            }
                        }
                        if dev.name.is_empty() {
                            return None;
                        }
                        if dev.description.trim().is_empty() {
                            dev.description = if dev.name == "auto" {
                                "Autoselect device".to_string()
                            } else {
                                dev.name.clone()
                            };
                        }
                        Some(dev)
                    })
                    .collect()
            }
        }
    } else {
        Vec::new()
    };
    unsafe {
        mpv_sys::mpv_free_node_contents(&mut node);
    }
    devices
}

fn rebase_valor_path(path: &std::path::Path, old: &str, new: &str) -> Option<PathBuf> {
    let raw = path.to_str()?;
    let rest = raw.strip_prefix(old.trim_end_matches('/'))?;
    rest.starts_with("/api/valor/stream/").then(|| PathBuf::from(format!("{}{rest}", new.trim_end_matches('/'))))
}

/// Rebuild a Valor Share stream URL at a new media time / quality.
/// Preserves the `st` auth token; drops any previous `t`/`quality`.
/// Returns the input unchanged for non-Valor URLs.
pub fn valor_stream_url_with(url: &str, t_secs: f64, quality: Option<&str>) -> String {
    valor_stream_url_with_bw(url, t_secs, quality, 0)
}

/// Same as `valor_stream_url_with`, plus the measured `bw_kbps` hint the
/// server uses when `quality=auto` to pick the first transcode height
/// (server-side twin of the client ladder in `auto_height_for_bw`).
pub fn valor_stream_url_with_bw(url: &str, t_secs: f64, quality: Option<&str>, bw_kbps: u32) -> String {
    let (base, query) = match url.split_once('?') {
        Some((b, q)) => (b, q),
        None => (url, ""),
    };
    if !base.contains("/api/valor/stream/") {
        return url.to_string();
    }
    let mut params: Vec<String> = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() { continue; }
        let key = pair.split_once('=').map(|(k, _)| k).unwrap_or(pair);
        let key_lc = key.to_ascii_lowercase();
        if key_lc == "t" || key_lc == "quality" || key_lc == "bw_kbps" || key_lc == "aid" || key_lc == "sid" { continue; }
        if key_lc == "rung" && quality != Some("auto") { continue; }
        params.push(pair.to_string());
    }
    if t_secs > 0.5 {
        params.push(format!("t={:.2}", t_secs));
    }
    if let Some(q) = quality {
        if !q.is_empty() {
            params.push(format!("quality={q}"));
        }
    }
    if bw_kbps > 0
        && params.iter().any(|p| p == "quality=auto")
    {
        params.push(format!("bw_kbps={bw_kbps}"));
    }
    if params.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", params.join("&"))
    }
}

const AUTO_LADDER: [u32; 4] = [360, 480, 720, 1080];

fn auto_ceiling(url: &str) -> u32 {
    let src = stream_track_index_of(url, "src_h").filter(|&h| h > 0).unwrap_or(1080);
    let limit = stream_track_index_of(url, "limit_h").unwrap_or(1080);
    src.min(limit).min(1080) as u32
}

pub fn with_auto_rung(url: &str, height: u32) -> String {
    let Some((base, query)) = url.split_once('?') else { return url.to_owned() };
    let params = query.split('&').filter(|p| !p.starts_with("rung=")).collect::<Vec<_>>();
    format!("{base}?{}&rung={height}", params.join("&"))
}

/// Share serves a file directly at native resolution. Only a server seek
/// changes the origin of the decoded timeline.
pub fn valor_server_started(url: &str) -> bool {
    let Some(q) = quality_token_of(url) else { return false };
    let limit = auto_ceiling(url);
    if limit == 0 { return false; }
    let target = if q == "auto" {
        stream_track_index_of(url, "rung").map(|v| v as u32).unwrap_or_else(|| {
            stream_track_index_of(url, "bw_kbps").map_or(720, |v| auto_height_for_bw(v as u32, 1080))
        })
    } else if let Ok(h) = q.trim_end_matches('p').parse::<u32>() { h }
    else { return false };
    stream_track_index_of(url, "src_h").filter(|&h| h > 0)
        .is_none_or(|src| (target.min(limit) as usize) < src)
}

pub fn auto_height_for_bw(bw_kbps: u32, src_height: u32) -> u32 {
    let max_h = if src_height > 0 { src_height } else { 1080 };
    let want = match bw_kbps {
        0..=1400 => 360,
        1401..=3000 => 480,
        3001..=8000 => 720,
        _ => 1080,
    };
    want.min(max_h.max(360))
}

/// Next Auto move from `current` given EWMA throughput: only step one
/// rung at a time (down fast for stalls, up cautiously), never above
/// the source. Returns `current` when no move is warranted.
pub fn auto_next_height(current: u32, bw_kbps: u32, src_height: u32) -> u32 {
    let target = auto_height_for_bw(bw_kbps, src_height);
    if current == 0 {
        return target;
    }
    if target < current {
        // Step down immediately to the target rung (stall avoidance).
        for h in AUTO_LADDER.iter().rev() {
            if *h <= target && *h < current {
                return *h;
            }
        }
        return target.min(current);
    }
    if target > current {
        // Step up one rung only.
        for h in AUTO_LADDER.iter() {
            if *h > current {
                return (*h).min(if src_height > 0 { src_height } else { *h });
            }
        }
    }
    current
}

/// Parse the `quality=` token out of a Valor Share stream URL.
pub fn quality_token_of(url: &str) -> Option<String> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or(url);
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k.eq_ignore_ascii_case("quality") {
                let tok = v.trim().to_ascii_lowercase();
                if !tok.is_empty() {
                    return Some(tok);
                }
            }
        }
    }
    None
}

/// Server-side track indexes for same-item restarts.
fn stream_track_params(audio_idx: usize, sub_idx: Option<usize>) -> String {
    let mut out = format!("&aid={audio_idx}");
    if let Some(sid) = sub_idx {
        out.push_str(&format!("&sid={sid}"));
    }
    out
}

/// Parse an `aid=`/`sid=` per-kind index back out of a stream URL.
/// Used to keep restart URLs carrying the tracks the current session
/// was muxed with when the user has not made an explicit pick.
fn stream_track_index_of(url: &str, key: &str) -> Option<usize> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or(url);
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k.eq_ignore_ascii_case(key) {
                if let Ok(n) = v.trim().parse::<usize>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// Estimate LAN throughput (kbps) from a completed/playing item's size
/// and elapsed wall time is unreliable inside mpv; instead callers pass
/// the snapshot file size + duration for direct streams. 0 = unknown.
pub fn estimate_bw_kbps(file_size_bytes: u64, duration_secs: f64) -> u32 {
    if file_size_bytes == 0 || duration_secs <= 0.0 { return 0; }
    ((file_size_bytes as f64 * 8.0 / 1000.0) / duration_secs) as u32
}

/// Map an mpv end-file reason / raw mpv error code to a friendly,
/// user-facing sentence. The raw numeric code is never the headline —
/// "-13" (MPV_ERROR_LOADING_FAILED) is what users were seeing as
/// "raw 13"; it now reads as a plain-language explanation. Transient
/// codes (loading failed, generic, event queue full) are retryable;
/// format/codec problems are not worth auto-retrying aggressively.
pub fn friendly_load_error(code: i32, _detail: &str) -> String {
    match code {
        -13 => "The stream could not be loaded. The server may still be \
                starting the transcode, or it may be offline — check the \
                connection and try again."
            .to_string(),
        -17 => "That file format isn't supported for streaming here. \
                Try another quality or the original file."
            .to_string(),
        -18 => "That stream format isn't supported. Try another quality \
                or the original file."
            .to_string(),
        -16 => "Nothing to play — the stream was empty. Try again."
            .to_string(),
        -14 => "No audio output device is available. Check your speakers \
                or audio settings."
            .to_string(),
        -15 => "Video output failed to start. Try reloading, or change \
                the hardware acceleration setting."
            .to_string(),
        -2 => "Not enough memory to start playback. Close other apps \
                and try again."
            .to_string(),
        _ => "Playback failed. Check that the server is reachable, then \
              retry — if it keeps happening, try a lower quality."
            .to_string(),
    }
}

/// Whether a failed load with this mpv code is worth automatic retries.
/// Loading failures on cold transcodes are the classic transient case.
pub fn is_retryable_load_error(code: i32) -> bool {
    matches!(code, -13 | -20 | -1 | -16)
}

/// Fallback for an EndFile reason with no detailed mpv error.
fn mpv_error_from_end_file(reason: u32) -> i32 {
    match reason {
        4 => -13,
        2 | 3 => -20,
        _ => -20,
    }
}

/// Epoch millis `ms` from now, for snapshot `next_retry_at_ms`.
fn unix_millis_from_now(ms: u64) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    now + ms
}

fn is_remote_stream_path(path: &std::path::Path) -> bool {
    crate::is_network_source(path)
}

/// Returns true when a title/segment is generic, a raw URL, or an opaque token/hash.
pub fn is_generic_or_opaque_remote_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("rtmp://")
        || lower.starts_with("udp://")
        || lower.starts_with("tcp://")
        || lower.starts_with("hls://")
    {
        return true;
    }
    let stem = lower
        .rsplit_once('.')
        .filter(|(_, ext)| {
            matches!(
                *ext,
                "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" | "flv" | "wmv" | "mpg"
                    | "mpeg" | "m3u8" | "mpd"
            )
        })
        .map_or(lower.as_str(), |(s, _)| s);
    let clean = stem.trim();
    if matches!(
        clean,
        "" | "remote stream"
            | "remote media"
            | "embedded video"
            | "embedded media"
            | "video"
            | "untitled"
            | "unknown title"
            | "unknown series"
            | "unknown media"
            | "stream"
            | "play"
            | "index"
            | "manifest"
            | "master"
            | "playlist"
            | "chunk"
            | "file"
            | "files"
            | "media"
            | "remote"
            | "watch"
            | "embed"
            | "hls"
            | "dash"
            | "api"
            | "v1"
            | "v2"
            | "v3"
    ) {
        return true;
    }
    if clean.len() >= 16 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    // Reject long opaque tokens/hashes (e.g. base64/signature segments >= 20 chars)
    // while allowing dotted release filenames ("Show.S01E01.1080p") or multi-word titles.
    let raw_stem = trimmed
        .rsplit_once('.')
        .filter(|(_, ext)| {
            let ext_l = ext.to_ascii_lowercase();
            matches!(
                ext_l.as_str(),
                "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" | "flv" | "wmv" | "mpg"
                    | "mpeg" | "m3u8" | "mpd"
            )
        })
        .map_or(trimmed, |(s, _)| s)
        .trim();
    raw_stem.len() >= 20 && raw_stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'='))
}

fn decode_base64_str(input: &str) -> Option<String> {
    let mut b64: Vec<u8> = Vec::with_capacity(input.len() + 3);
    for b in input.bytes() {
        let mapped = match b {
            b'-' => b'+',
            b'_' => b'/',
            _ => b,
        };
        if mapped.is_ascii_alphanumeric() || mapped == b'+' || mapped == b'/' || mapped == b'=' {
            b64.push(mapped);
        } else {
            return None;
        }
    }
    while !b64.len().is_multiple_of(4) {
        b64.push(b'=');
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((b64.len() / 4) * 3);
    for chunk in b64.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Checks if a URL path segment is Base64/Base64URL encoded and carries an embedded path or media filename.
fn try_decode_base64_segment(segment: &str) -> Option<String> {
    let candidate = segment.trim();
    if candidate.is_empty() {
        return None;
    }
    let mut parts_to_try = vec![candidate];
    if let Some((stem, _)) = candidate.rsplit_once('.') {
        if !stem.is_empty() {
            parts_to_try.push(stem);
        }
    }
    for part in parts_to_try {
        if part.len() < 16 {
            continue;
        }
        let Some(decoded) = decode_base64_str(part) else {
            continue;
        };
        if decoded.bytes().any(|b| b < 0x20 && !matches!(b, b'\t')) {
            continue;
        }
        let lower = decoded.to_ascii_lowercase();
        let has_media_ext = [".mkv", ".mp4", ".webm", ".avi", ".m4v", ".ts", ".mov", ".flv", ".wmv"]
            .iter()
            .any(|ext| lower.contains(ext));
        if decoded.contains('/') || decoded.contains('\\') || has_media_ext {
            if let Some(last) = decoded.split(['/', '\\']).rfind(|s| !s.trim().is_empty()) {
                let unescaped = percent_decode_uri_component(last.trim());
                if !unescaped.is_empty() {
                    return Some(unescaped);
                }
            }
        }
    }
    None
}

/// Strips a trailing media extension from a resolved header filename.
pub fn clean_title_from_filename(file_name: &str) -> String {
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_ext = trimmed
        .rsplit_once('.')
        .filter(|(_, ext)| {
            let ext_l = ext.to_ascii_lowercase();
            matches!(
                ext_l.as_str(),
                "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" | "flv" | "wmv" | "mpg"
                    | "mpeg"
            )
        })
        .map_or(trimmed, |(s, _)| s)
        .trim();
    if without_ext.is_empty() {
        trimmed.to_string()
    } else {
        without_ext.to_string()
    }
}

/// Parses HTTP Content-Disposition (`filename*=UTF-8''...` or `filename="..."`) matching Valor Devs.
pub fn parse_content_disposition(header: &str) -> Option<String> {
    let header = header.trim();
    if header.is_empty() {
        return None;
    }
    for part in header.split(';').skip(1) {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if let Some(rest_start) = lower.strip_prefix("filename*") {
            if let Some(eq_pos) = rest_start.find('=') {
                let mut val = part["filename*".len() + eq_pos + 1..].trim();
                if val.starts_with('"') && val.ends_with('"') && val.len() >= 2 {
                    val = &val[1..val.len() - 1];
                }
                let encoded = val.split_once("''").map_or(val, |(_, enc)| enc).trim();
                let decoded = percent_decode_uri_component(encoded);
                if let Some(last) = decoded.split(['/', '\\']).rfind(|s| !s.trim().is_empty()) {
                    let clean = last.trim().to_string();
                    if !clean.is_empty() {
                        return Some(clean);
                    }
                }
            }
        }
    }
    for part in header.split(';').skip(1) {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if let Some(rest_start) = lower.strip_prefix("filename") {
            let trimmed_rest = rest_start.trim_start();
            if trimmed_rest.starts_with('=') {
                let eq_offset = part.find('=')? + 1;
                let mut val = part[eq_offset..].trim();
                if val.starts_with('"') && val.ends_with('"') && val.len() >= 2 {
                    val = &val[1..val.len() - 1];
                }
                let decoded = percent_decode_uri_component(val);
                if let Some(last) = decoded.split(['/', '\\']).rfind(|s| !s.trim().is_empty()) {
                    let clean = last.trim().to_string();
                    if !clean.is_empty() {
                        return Some(clean);
                    }
                }
            }
        }
    }
    None
}

fn read_mpv_remote_title(mpv: &Mpv, active_path: Option<&std::path::Path>) -> Option<String> {
    let url_str = active_path.map(|p| p.to_string_lossy()).unwrap_or_default();
    let raw_last = url_str
        .split(['?', '#'])
        .next()
        .unwrap_or(&url_str)
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    for key in ["metadata/by-key/title", "media-title"] {
        if let Ok(raw) = mpv.get_property::<String>(key) {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed == url_str.as_ref()
                || (!raw_last.is_empty() && trimmed == raw_last && is_generic_or_opaque_remote_title(trimmed))
                || is_generic_or_opaque_remote_title(trimmed)
            {
                continue;
            }
            let cleaned = clean_remote_media_title(trimmed);
            if !cleaned.is_empty() && !is_generic_or_opaque_remote_title(&cleaned) {
                return Some(cleaned);
            }
        }
    }
    None
}

/// Display name for a remote URL, following Valor Devs + VLC naming rules:
/// `/api/valor/stream/` -> `"Shared video"`; query `title`/`name`/`file`/`filename`;
/// base64-encoded media filename segments; right-to-left non-generic/non-opaque path segments;
/// bare host when path is empty; and `"Remote Media"` when no readable name can be derived.
pub fn display_name_from_url(url: &str) -> String {
    let url = url.trim();
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let (authority, path_and_query) = match after_scheme.find('/') {
        Some(pos) => (&after_scheme[..pos], &after_scheme[pos..]),
        None => (after_scheme, ""),
    };
    let (path_part, query_part) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, q.split('#').next().unwrap_or(q)),
        None => (path_and_query.split('#').next().unwrap_or(path_and_query), ""),
    };
    let path = path_part.trim_end_matches('/');
    if path.starts_with("/api/valor/stream/") {
        return "Shared video".to_owned();
    }
    if !query_part.is_empty() {
        for pair in query_part.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if matches!(
                    k.to_ascii_lowercase().as_str(),
                    "title" | "name" | "file" | "filename"
                ) {
                    let decoded = percent_decode_uri_component(&v.replace('+', " "));
                    let clean = decoded.trim().replace('/', " ");
                    if !is_generic_or_opaque_remote_title(&clean) {
                        return clean;
                    }
                }
            }
        }
    }
    if path.is_empty() {
        return if authority.is_empty() {
            "Remote Media".to_owned()
        } else {
            authority.to_string()
        };
    }
    for segment in path.rsplit('/').filter(|s| !s.is_empty()) {
        if let Some(decoded_b64) = try_decode_base64_segment(segment) {
            let clean = decoded_b64.trim().replace('/', " ");
            if !is_generic_or_opaque_remote_title(&clean) {
                return clean;
            }
        }
        let decoded = percent_decode_uri_component(segment);
        let name = decoded.trim().replace('/', " ");
        if !is_generic_or_opaque_remote_title(&name) {
            return name;
        }
    }
    "Remote Media".to_owned()
}

/// Regex-style remote media filename/title cleaner matching Valor Devs (`classifyVideoTitle`):
/// strips extensions, bracketed release tags, website prefixes, codec/resolution junk,
/// and formats series (`Title · S01E08`) or movies (`Title (2026)` / `Title`).
pub fn clean_remote_media_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.eq_ignore_ascii_case("Remote Media") || trimmed.eq_ignore_ascii_case("Shared video") {
        return trimmed.to_string();
    }
    // Preserve bare host[:port] names (when a URL had no path).
    if !trimmed.contains(' ') && !trimmed.contains('/') && trimmed.contains(':') {
        let host_like = trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'));
        if host_like && !trimmed.rsplit('.').next().is_some_and(is_media_ext) {
            return trimmed.to_string();
        }
    }

    fn is_media_ext(ext: &str) -> bool {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" | "flv" | "wmv" | "mpg"
                | "mpeg" | "iso" | "m3u8" | "mpd"
        )
    }

    fn is_junk_token(tok: &str) -> bool {
        let low = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '-' | ':' | ',')).to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "2160p" | "1080p" | "720p" | "576p" | "480p" | "4k" | "uhd" | "hd" | "sd"
                | "web-dl" | "webdl" | "web-rip" | "webrip" | "web" | "dl"
                | "bluray" | "blu-ray" | "bdrip" | "brrip" | "hdrip" | "dvdrip" | "remux" | "imax"
                | "camrip" | "telesync" | "hdcam" | "hdtv"
                | "x264" | "x265" | "h264" | "h265" | "hevc" | "avc" | "av1" | "xvid" | "divx"
                | "10bit" | "8bit" | "hdr" | "hdr10" | "hdr10+" | "dv" | "sdr"
                | "viu" | "nf" | "amzn" | "dsnp" | "hmax" | "atvp" | "yts" | "psa" | "rarbg"
                | "eztv" | "tgx" | "galaxytv" | "bollyflix" | "bilibili"
                | "dual-audio" | "multi-audio" | "multi-sub" | "esub" | "esubs" | "subs"
                | "subbed" | "dubbed" | "dub" | "dubs" | "proper" | "repack" | "rerip"
                | "ddp5" | "dd5" | "ddp" | "dd" | "atmos" | "truehd" | "dts" | "dts-hd"
                | "aac" | "aac2" | "ac3" | "mp3" | "flac" | "eac3"
                | "ita" | "eng" | "english" | "hindi" | "tamil" | "telugu" | "korean"
                | "japanese" | "spanish" | "french" | "german" | "mandarin" | "cantonese"
                | "thai" | "vietnamese" | "russian" | "italian"
        ) {
            return true;
        }
        // DDP5.1 / AAC5.1 / 2.0 trailing number parts after normalizing '.' -> ' '
        low.starts_with("ddp5") || low.starts_with("aac2") || low.starts_with("aac5")
    }

    fn strip_brackets(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut sq = 0usize;
        let mut cur = 0usize;
        for ch in s.chars() {
            match ch {
                '[' => { sq += 1; out.push(' '); }
                ']' if sq > 0 => { sq -= 1; out.push(' '); }
                '{' => { cur += 1; out.push(' '); }
                '}' if cur > 0 => { cur -= 1; out.push(' '); }
                _ if sq == 0 && cur == 0 => out.push(ch),
                _ => {}
            }
        }
        out
    }

    fn parse_year(tok: &str) -> Option<u32> {
        let clean = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '-' | ':' | ','));
        if clean.len() == 4 && clean.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(y) = clean.parse::<u32>() {
                if (1900..=2039).contains(&y) {
                    return Some(y);
                }
            }
        }
        None
    }

    fn parse_se_token(tok: &str) -> Option<(u32, u32)> {
        let low = tok.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | '-' | ':' | ',')).to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix('s') {
            if let Some((s_str, e_str)) = rest.split_once('e') {
                let s_digits = s_str.trim();
                let e_digits: String = e_str.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !s_digits.is_empty() && s_digits.bytes().all(|b| b.is_ascii_digit()) && !e_digits.is_empty() {
                    if let (Ok(s), Ok(e)) = (s_digits.parse::<u32>(), e_digits.parse::<u32>()) {
                        return Some((s, e));
                    }
                }
            }
        }
        if let Some((s_str, e_str)) = low.split_once('x') {
            if !s_str.is_empty()
                && !e_str.is_empty()
                && s_str.bytes().all(|b| b.is_ascii_digit())
                && e_str.bytes().all(|b| b.is_ascii_digit())
                && s_str.len() <= 2
                && e_str.len() <= 3
            {
                if let (Ok(s), Ok(e)) = (s_str.parse::<u32>(), e_str.parse::<u32>()) {
                    return Some((s, e));
                }
            }
        }
        None
    }

    fn clean_title_tokens(tokens: &[String]) -> (String, Option<u32>) {
        let mut kept: Vec<String> = Vec::new();
        let mut year: Option<u32> = None;
        for (idx, tok) in tokens.iter().enumerate() {
            if let Some(y) = parse_year(tok) {
                if idx > 0 || !kept.is_empty() {
                    year = Some(y);
                    break;
                }
            }
            if idx > 0 && is_junk_token(tok) {
                break;
            }
            if is_junk_token(tok) {
                break;
            }
            let cleaned = tok.trim_matches(|c: char| matches!(c, '-' | '–' | '—' | ':'));
            if !cleaned.is_empty() {
                kept.push(cleaned.to_string());
            }
        }
        let joined = kept
            .join(" ")
            .trim_matches(|c: char| matches!(c, '-' | '–' | '—' | ':' | ' '))
            .to_string();
        (joined, year)
    }

    fn strip_leading_site_prefix(input: &str) -> &str {
        let mut s = input.trim_start();
        loop {
            let trimmed = s.trim_start_matches(|c: char| matches!(c, '-' | '–' | '—' | '_' | '|' | ':' | ' '));
            let Some(sep_idx) = trimmed.find(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '|' | ':')) else {
                return s;
            };
            let first = &trimmed[..sep_idx];
            let rest = trimmed[sep_idx..]
                .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '_' | '|' | ':'));
            if rest.is_empty() || !first.contains('.') {
                return s;
            }
            let host = first.strip_prefix("www.").or_else(|| first.strip_prefix("WWW.")).unwrap_or(first);
            let Some((label, tld)) = host.rsplit_once('.') else {
                return s;
            };
            let is_tld = matches!(
                tld.to_ascii_lowercase().as_str(),
                "com" | "net" | "org" | "info" | "biz" | "me" | "co" | "io" | "tv" | "cc"
                    | "to" | "ws" | "pw" | "la" | "sh" | "bz" | "su" | "in" | "eu" | "uk"
                    | "ru" | "de" | "fr" | "vip" | "xyz" | "site" | "online" | "club"
                    | "fun" | "pro" | "live" | "app" | "tel" | "moe" | "mx" | "is" | "st"
                    | "sx" | "lc" | "ag" | "vc" | "gg" | "fm" | "ai" | "link" | "click"
                    | "top" | "world" | "watch" | "movies" | "stream" | "media"
            );
            let valid_label = !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
            if is_tld && valid_label {
                s = rest;
                continue;
            }
            return s;
        }
    }

    // 1. Strip media extension
    let without_ext = trimmed
        .rsplit_once('.')
        .filter(|(_, ext)| is_media_ext(ext))
        .map_or(trimmed, |(stem, _)| stem)
        .trim();

    // 2. Strip bracketed tags `[...]` / `{...}` and leading website domain prefixes.
    let no_brackets = strip_brackets(without_ext);
    let no_site = strip_leading_site_prefix(&no_brackets);

    // 3. Normalize '.' and '_' into spaces (scene names use dots between every word)
    let normalized: String = no_site
        .chars()
        .map(|c| if c == '.' || c == '_' { ' ' } else { c })
        .collect();
    let tokens: Vec<String> = normalized.split_whitespace().map(str::to_string).collect();
    if tokens.is_empty() {
        return trimmed.to_string();
    }

    // 4. Detect TV patterns: `S01E08`, `1x08`, `S01 E08`, `Season 1 Episode 8`, `Episode 8`
    for i in 0..tokens.len() {
        if let Some((s, e)) = parse_se_token(&tokens[i]) {
            let (series_raw, year) = clean_title_tokens(&tokens[..i]);
            let series = if series_raw.is_empty() {
                "Unknown Series".to_string()
            } else if let Some(y) = year {
                format!("{series_raw} ({y})")
            } else {
                series_raw
            };
            return format!("{series} · S{s:02}E{e:02}");
        }
        if i + 1 < tokens.len() {
            let a = tokens[i].to_ascii_lowercase();
            let b = tokens[i + 1].to_ascii_lowercase();
            if a.starts_with('s')
                && a[1..].bytes().all(|x| x.is_ascii_digit())
                && !a[1..].is_empty()
                && b.starts_with('e')
                && b[1..].bytes().all(|x| x.is_ascii_digit())
                && !b[1..].is_empty()
            {
                if let (Ok(s), Ok(e)) = (a[1..].parse::<u32>(), b[1..].parse::<u32>()) {
                    let (series_raw, year) = clean_title_tokens(&tokens[..i]);
                    let series = if series_raw.is_empty() {
                        "Unknown Series".to_string()
                    } else if let Some(y) = year {
                        format!("{series_raw} ({y})")
                    } else {
                        series_raw
                    };
                    return format!("{series} · S{s:02}E{e:02}");
                }
            }
            if matches!(a.as_str(), "episode" | "ep") && b.bytes().all(|x| x.is_ascii_digit()) {
                if let Ok(e) = b.parse::<u32>() {
                    let (series_raw, _) = clean_title_tokens(&tokens[..i]);
                    let series = if series_raw.is_empty() {
                        "Unknown Series".to_string()
                    } else {
                        series_raw
                    };
                    return format!("{series} · Episode {e}");
                }
            }
        }
    }

    // 5. Movie / general title cleanup
    let (movie_title, year) = clean_title_tokens(&tokens);
    let final_title = if movie_title.is_empty() {
        tokens.join(" ")
    } else {
        movie_title
    };
    if let Some(y) = year {
        format!("{final_title} ({y})")
    } else {
        final_title
    }
}

/// Best human-readable playback title for UI overlays and player skins.
pub fn resolve_snapshot_title(snapshot: &crate::PlayerSnapshot, remote_title: Option<&str>) -> String {
    let is_remote = snapshot.path.as_deref().is_some_and(is_remote_stream_path);
    if let Some(rt) = remote_title.map(str::trim).filter(|s| !s.is_empty()) {
        if !is_remote {
            return rt.to_owned();
        }
        if rt.eq_ignore_ascii_case("Remote Media") || rt.eq_ignore_ascii_case("Shared video") {
            return rt.to_owned();
        }
        if !is_generic_or_opaque_remote_title(rt) {
            return clean_remote_media_title(rt);
        }
    }
    if let Some(st) = snapshot.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !is_remote {
            return st.to_owned();
        }
        if st.eq_ignore_ascii_case("Remote Media") || st.eq_ignore_ascii_case("Shared video") {
            return st.to_owned();
        }
        if !is_generic_or_opaque_remote_title(st) {
            return clean_remote_media_title(st);
        }
    }
    if let Some(path) = snapshot.path.as_deref() {
        if is_remote_stream_path(path) {
            let from_url = display_name_from_url(&path.to_string_lossy());
            return clean_remote_media_title(&from_url);
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()).filter(|s| !s.trim().is_empty()) {
            return name.to_owned();
        }
    }
    if is_remote {
        "Remote Media".to_owned()
    } else {
        "Playing".to_owned()
    }
}

/// Strict RFC 3986 percent-decoding for a URI component: only "%XX"
/// sequences are decoded ('+' is a literal plus outside form bodies),
/// invalid escapes are kept verbatim, and the result is UTF-8 (lossy
/// only when the escapes encode invalid UTF-8 bytes).
fn percent_decode_uri_component(s: &str) -> String {
    fn hex_val(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex_val(b[i + 1]), hex_val(b[i + 2])) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

// sub-pos shifts a bitmap relative to its authored position. Subtract the
// built-in padding from the requested lift and never push it below native.
fn subtitle_position(preferred: f64, timeline: f64, authored_inset: f64) -> f64 {
    preferred.min(timeline + authored_inset)
}

/// Converts a 720-unit bottom margin into mpv's `sub-pos` percentage (0=top, 100=bottom).
/// Using `sub-pos` ensures ASS and bitmap (PGS/VobSub) subtitles lift above the timeline
/// just like SRT subtitles, which `sub-margin-y` alone does not move in mpv 0.42.
fn sub_pos_from_margin_y(margin_y: i64) -> f64 {
    100.0 - margin_y.clamp(0, 360) as f64 * 100.0 / 720.0
}

fn apply_deband(mpv: &Mpv, post: bool, picture: bool, dolby_vision: bool) {
    if let Err(error) = mpv.set_property("deband", (post || picture) && !dolby_vision) {
        tracing::warn!(%error, "Could not update video debanding");
    }
}

fn configure_local_buffer(mpv: &Mpv) {
    let _ = mpv.set_property("demuxer-donate-buffer", "yes");
    // Local files are seekable and already benefit from the OS file cache.
    let _ = mpv.set_property("cache-pause-wait", 0.1_f64);
    let _ = mpv.set_property("cache-secs", 12.0_f64);
    let _ = mpv.set_property("demuxer-readahead-secs", 8.0_f64);
    let _ = mpv.set_property("demuxer-max-bytes", 48_i64 * 1_048_576);
    let _ = mpv.set_property("demuxer-max-back-bytes", 16_i64 * 1_048_576);
}

fn zip_ahead_seconds(config: NetworkCache, until_skip: Option<f64>, playlist: bool) -> u32 {
    // Leave room above the 30 s staging threshold between packet samples.
    let normal = if !config.disk_enabled { 180 }
        else if playlist { 40 }
        else { 30 };
    // Leave room for decoding and cache-pause recovery at the boundary.
    until_skip.map_or(normal, |secs| (secs.floor() as u32).clamp(2, normal))
}

fn configure_zip_buffer(mpv: &Mpv, config: NetworkCache, seconds: u32) {
    // Keep unconsumed forward capacity from becoming extra history.
    let _ = mpv.set_property("demuxer-donate-buffer", "no");
    let (_, ahead, back) = crate::remote_zip::ram_budget(config);
    let _ = mpv.set_property("demuxer-max-bytes", i64::from(ahead) * 1_048_576);
    let _ = mpv.set_property("demuxer-max-back-bytes", i64::from(back) * 1_048_576);
    let _ = mpv.set_property("cache-secs", f64::from(seconds));
    let _ = mpv.set_property("demuxer-readahead-secs", f64::from(seconds.min(20)));
}

fn configure_stream_buffer(mpv: &Mpv, config: NetworkCache, remote: &mut crate::remote::Remote, path: &std::path::Path) {
    let url = path.to_string_lossy();
    let zip = url.starts_with("http://127.0.0.1:") && url.contains("/valor-zip/");
    configure_remote_buffer(mpv, config, config.disk_enabled && (zip || remote.disk.is_some()));
    remote.direct_config = (!zip).then_some(config);
    remote.zip_buffer = zip.then(|| {
        // Avoid filling the whole buffer before the first bookmark lookup, and
        // start playback as soon as buffered frames arrive.
        let window = 6;
        configure_zip_buffer(mpv, config, window);
        (config, window)
    });
}

fn set_packet_limits(mpv: &Mpv, config: NetworkCache) {
    let (ahead, back) = config.ram_split();
    let _ = mpv.set_property("demuxer-donate-buffer", "no");
    let _ = mpv.set_property("demuxer-max-bytes", i64::from(ahead) * 1_048_576);
    let _ = mpv.set_property("demuxer-max-back-bytes", i64::from(back) * 1_048_576);
}

fn configure_remote_buffer(mpv: &Mpv, config: NetworkCache, disk: bool) {
    set_packet_limits(mpv, config);
    let _ = mpv.set_property("cache-secs", if disk { 30_f64 } else { 180_f64 });
    let _ = mpv.set_property("cache-pause-wait", crate::remote::pause_wait_for_stalls(0, 0.));
    let _ = mpv.set_property("network-timeout", 90.0_f64);
    let _ = mpv.set_property("demuxer-readahead-secs", if disk { 20_f64 } else { 60_f64 });
    let _ = mpv.set_property("hr-seek", "no");
}

#[allow(clippy::too_many_arguments)]
fn load_path(
    mpv: &mut Mpv,
    preferences: Option<&VideoPreferences>,
    active_path: &mut Option<PathBuf>,
    remote: &mut crate::remote::Remote,
    config: NetworkCache,
    snapshot: &SharedSnapshot,
    events: &Sender<PlayerEvent>,
    token: u64,
    path: PathBuf,
    resume_secs: f64,
    default_audio_lang: &str,
    default_sub_lang: &str,
    subtitles_enabled: bool,
    audio_device: &str,
) -> Result<(), String> {
    // VLC-style display name for remote sources: a URL has no meaningful
    // "file name" (Path::file_name on "http://host:9472/api/valor/stream/fp"
    // yields just the fingerprint), so remote titles use the last URL path
    // segment with any query stripped, percent-decoded, and '/' -> ' '.
    let title = if is_remote_stream_path(&path) {
        clean_remote_media_title(&display_name_from_url(&path.to_string_lossy()))
    } else {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    *active_path = Some(path.clone());
    let is_remote = is_remote_stream_path(&path);
    remote.detach_disk();
    let endpoint = preferences.map_or("", |p| p.http_proxy.as_str());
    let proxied = source_options::configure_proxy(mpv, &path, remote.zip_buffer.is_some(), endpoint, token)?;
    if proxied && endpoint.starts_with("https://") {
        remote.secure_proxy = Some(secure_proxy::Session::start(endpoint, &path.to_string_lossy(), token)?);
    }
    if is_remote {
        if !proxied {
            remote.disk = crate::disk_cache::Session::start_at(
                &path.to_string_lossy(), config, resume_secs,
            );
        }
        configure_stream_buffer(mpv, config, remote, &path);
    } else {
        configure_local_buffer(mpv);
    }
    let _ = mpv.set_property("vo", VIDEO_OUTPUT);
    let _ = mpv.set_property("vid", "auto");
    let mut source_settings = preferences.map(|p| p.source).unwrap_or_default();
    if preferences.is_some_and(|p| p.vlc.is_some()) && matches!(source_settings.subtitle_match, 3 | 4) {
        // Rust handles these two modes because mpv exact also accepts language suffixes.
        source_settings.load_subtitles = false;
    }
    let folders = preferences.map_or("", |p| p.sub_folders.as_str());
    source_options::timeshift(mpv, &path, preferences.map_or("", |p| p.timeshift_folder.as_str()), token);
    source_options::prepare(mpv, source_settings, &path, remote.zip_buffer.is_some(), token, folders)?;
    apply_track_preferences_to_mpv(
        mpv,
        default_audio_lang,
        default_sub_lang,
        subtitles_enabled,
        audio_device,
    );
    let subs_on = subtitles_enabled && !default_sub_lang.eq_ignore_ascii_case("off");
    // NOTE: callers that reload the same item (retry) patch sid/aid back
    // to the remembered picks on FileLoaded and in the track pump; a
    // fresh Open clears those picks first, so auto-selection applies.
    let _ = mpv.set_property("sid", if subs_on { "auto" } else { "no" });
    let _ = mpv.set_property("aid", "auto");
    let original = path.to_string_lossy();
    let source = remote.disk.as_ref().map_or(original.as_ref(), |cache| cache.url.as_str());
    let source = remote.secure_proxy.as_ref().map_or(source, |proxy| proxy.url.as_str());
    let _ = mpv.set_property("start", "none");
    let start_applied = if remote.zip_buffer.is_some() && resume_secs > 0.0 {
        let _ = mpv.set_property("hr-seek", "no");
        let start_str = format!("{resume_secs:.3}");
        mpv.set_property("start", start_str.as_str()).is_ok()
    } else {
        false
    };
    remote.direct_start = start_applied;
    mpv.command("loadfile", &[source, "replace"])
        .map_err(|error| error.to_string())?;
    publish_item(
        mpv,
        snapshot,
        events,
        PlaybackItem { token, path, title, resume_secs },
        audio_device,
        PlaybackState::Loading,
    );
    Ok(())
}

struct PlaybackItem {
    token: u64,
    path: PathBuf,
    title: String,
    resume_secs: f64,
}

fn publish_item(
    mpv: &Mpv,
    snapshot: &SharedSnapshot,
    events: &Sender<PlayerEvent>,
    PlaybackItem { token, path, title, resume_secs }: PlaybackItem,
    audio_device: &str,
    initial: PlaybackState,
) {
    let is_remote = is_remote_stream_path(&path);
    let devices = read_audio_devices(mpv);
    let mut state = snapshot.write();
    state.token = token;
    state.state = initial;
    // Only a promoted standby publishes directly into Playing.
    state.video_transition = (initial == PlaybackState::Playing)
        .then(|| crate::VideoTransition::AwaitingFrame(Instant::now()));
    state.seek_blocked = is_remote;
    state.zip_byte_position = None;
    state.buffered_seek = None;
    state.queued_range = None;
    state.cache_pause = None;
    state.ram_ranges.clear(); state.disk_ranges.clear();
    state.sequential_only = false;
    state.path = Some(path.clone());
    state.title = Some(title.clone());
    state.position_secs = resume_secs.max(0.0);
    state.duration_secs = 0.0;
    state.error_message = None;
    state.next_retry_at_ms = 0;
    state.remote_starving=false;
    state.active_quality = quality_token_of(&path.to_string_lossy()).unwrap_or_default();
    state.auto_quality_height = 0;
    state.measured_bw_kbps = 0;
    state.transfer = None;
    if !devices.is_empty() {
        state.audio_devices = devices;
    }
    state.audio_device = if audio_device.trim().is_empty() {
        "auto".to_string()
    } else {
        audio_device.to_string()
    };
    let _ = events.send(PlayerEvent::StateChanged {
        token,
        state: initial,
    });
    let _ = events.send(PlayerEvent::ItemChanged { token, path, title });
}

#[cfg(unix)]
fn native_gl_proc(_: &(), name: &str) -> *mut c_void {
    let Ok(name) = CString::new(name) else {
        return std::ptr::null_mut();
    };
    #[cfg(target_os = "linux")]
    {
        type GlxGetProc = unsafe extern "C" fn(*const u8) -> *mut c_void;
        static GL: OnceLock<usize> = OnceLock::new();
        let module = *GL.get_or_init(|| unsafe {
            libc::dlopen(b"libGL.so.1\0".as_ptr().cast(), libc::RTLD_NOW) as usize
        });
        if module == 0 {
            return std::ptr::null_mut();
        }
        let glx = unsafe {
            libc::dlsym(
                module as *mut c_void,
                b"glXGetProcAddressARB\0".as_ptr().cast(),
            )
        };
        if !glx.is_null() {
            let get_proc: GlxGetProc = unsafe { std::mem::transmute(glx) };
            let result = unsafe { get_proc(name.as_bytes_with_nul().as_ptr()) };
            if !result.is_null() {
                return result;
            }
        }
        unsafe { libc::dlsym(module as *mut c_void, name.as_ptr()) }
    }
    #[cfg(target_os = "macos")]
    {
        // libmpv calls the supplied loader even for core OpenGL symbols.
        // Keep the framework loaded for the lifetime of both render contexts.
        static OPENGL: OnceLock<usize> = OnceLock::new();
        let handle = *OPENGL.get_or_init(|| unsafe {
            libc::dlopen(c"/System/Library/Frameworks/OpenGL.framework/OpenGL".as_ptr(), libc::RTLD_LAZY) as usize
        });
        if handle == 0 {return std::ptr::null_mut();}
        unsafe {libc::dlsym(handle as *mut c_void, name.as_ptr())}
    }
    #[cfg(not(any(target_os = "linux",target_os = "macos")))]
    {std::ptr::null_mut()}
}

#[cfg(not(any(windows, unix)))]
fn native_gl_proc(_: &(), _: &str) -> *mut c_void {
    std::ptr::null_mut()
}

#[cfg(test)]
mod tests {
    #[test]
    fn framing_defaults_resolution_selection() {
        let tracks = [(1, 2160), (4, 720), (2, 1080), (3, 0)];
        assert_eq!(super::preferred_video(&tracks, 0), Some(1));
        assert_eq!(super::preferred_video(&tracks, 1), Some(2));
        assert_eq!(super::preferred_video(&tracks, 2), Some(4));
        assert_eq!(super::preferred_video(&[(10, 1080), (11, 1440)], 2), Some(10));
        assert_eq!(super::preferred_video(&[], 0), None);
    }

    #[test]
    fn capture_layout_reaches_player() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut settings = valor_core::settings::Settings::default();
        settings.skin_id = "vlc".into();
        settings.vlc_video_layout = valor_core::settings::VideoLayout {
            deinterlace: 1, deinterlace_method: 0, zoom_mode: 2, pixel_ratio: [5, 4], position: 1,
        };
        player.set_video_preferences((&settings).into());
        {
            let core = player.core.lock();
            let mpv = core.mpv.as_ref().unwrap();
            assert_eq!(mpv.get_property::<f64>("monitorpixelaspect").unwrap(), 1.25);
            assert_eq!(mpv.get_property::<f64>("video-align-y").unwrap(), -1.);
            assert_eq!(mpv.get_property::<String>("video-unscaled").unwrap(), "yes");
            assert_eq!(mpv.get_property::<String>("deinterlace").unwrap(), "yes");
        }
        for method in [1, 2] {
            settings.vlc_video_layout.deinterlace_method = method;
            player.set_video_preferences((&settings).into());
            player.set_deinterlace(true).unwrap();
            {
                let core = player.core.lock();
                let mpv = core.mpv.as_ref().unwrap();
                assert_eq!(mpv.get_property::<String>("deinterlace").unwrap(), "no");
                assert!(mpv.command("vf", &["remove", "@valor_deint"]).is_ok());
            }
            player.set_deinterlace(true).unwrap();
            player.set_deinterlace(false).unwrap();
        }
        settings.skin_id = "netflix".into();
        player.set_video_preferences((&settings).into());
        let core = player.core.lock();
        let mpv = core.mpv.as_ref().unwrap();
        assert_eq!(mpv.get_property::<f64>("monitorpixelaspect").unwrap(), 1.);
        assert_eq!(mpv.get_property::<String>("video-unscaled").unwrap(), "no");
    }

    #[test]
    fn vlc_mixer_profile_reaches_mpv() {
        use super::*;
        let mpv = PlayerService::create_mpv().unwrap();
        for (role, music, name, classify) in [
            (Some(0), false, "Valor Video", true),
            (Some(1), true, "Valor Music", true),
            (Some(2), false, "Valor Communication", false),
            (None, false, "mpv", false),
        ] {
            configure_mixer(&mpv, role, music);
            assert_eq!(mpv.get_property::<String>("audio-client-name").unwrap(), name);
            assert_eq!(mpv.get_property::<bool>("audio-set-media-role").unwrap(), classify);
        }
    }

    #[test]
    fn vlc_subtitle_style_reaches_mpv() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut s = valor_core::settings::Settings::default();
        s.skin_id = "vlc".into();
        s.subtitle_backdrop = "transparent".into();
        s.vlc_sub_style.bold = true;
        s.vlc_sub_style.position = 1;
        s.vlc_sub_style.shadow = true;
        s.vlc_sub_style.distance = 2;
        s.vlc_sub_style.opacity = 50;
        s.vlc_sub_style.outline_rgb = [0x12, 0x34, 0x56];
        s.subtitle_font = "Mono".into();
        s.vlc_mono_font = "Menlo".into();
        player.set_video_preferences((&s).into());
        let core = player.core.lock();
        let mpv = core.mpv.as_ref().unwrap();
        assert!(mpv.get_property::<bool>("sub-bold").unwrap());
        assert_eq!(mpv.get_property::<String>("sub-font").unwrap(), "Menlo");
        assert_eq!(mpv.get_property::<f64>("sub-pos").unwrap(), 50.);
        assert_eq!(mpv.get_property::<f64>("sub-shadow-offset").unwrap(), 3.);
        assert_eq!(mpv.get_property::<String>("sub-color").unwrap().to_uppercase(), "#80FFFFFF");
        assert!(mpv.get_property::<String>("sub-outline-color").unwrap().ends_with("123456"));
    }

    #[test]
    fn vlc_deband_respects_picture_and_dolby_vision() {
        use super::*;
        let mpv = PlayerService::create_mpv().unwrap();
        for (post, picture, dolby, expected) in [
            (true, false, false, true), (false, true, false, true),
            (true, true, true, false), (false, false, false, false),
        ] {
            apply_deband(&mpv, post, picture, dolby);
            assert_eq!(mpv.get_property::<bool>("deband").unwrap(), expected);
        }
    }

    #[test]
    fn vlc_stats_opt_out_clears_samples() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut settings = valor_core::settings::Settings::default();
        settings.skin_id = "vlc".into();
        assert!(VideoPreferences::from(&settings).collect_stats);
        player.snapshot().write().diagnostics = Some(crate::PlaybackDiagnostics {
            dropped: Some(3), ..Default::default()
        });
        settings.vlc_collect_stats = false;
        player.set_video_preferences((&settings).into());
        assert!(player.snapshot().read().diagnostics.is_none());
        assert!(!player.core.lock().video_preferences.as_ref().unwrap().collect_stats);
        settings.skin_id = "netflix".into();
        settings.vlc_collect_stats = true;
        assert!(!VideoPreferences::from(&settings).collect_stats);
    }

    #[test]
    fn vlc_output_enforces_limits_and_isolates_skins() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut settings = valor_core::settings::Settings::default();
        settings.skin_id = "vlc".into();
        settings.vlc_output.max_volume = 125;
        settings.vlc_output.audio = false;
        settings.vlc_output.inhibit_sleep = false;
        player.set_video_preferences((&settings).into());
        {
            let mut core = player.core.lock();
            core.handle_command(PlayerCommand::SetVolume { token: 0, volume: 180. }).unwrap();
            core.handle_command(PlayerCommand::SetMute { token: 0, muted: false }).unwrap();
            assert!(core.handle_command(PlayerCommand::SetVolume { token: 0, volume: f64::NAN }).is_err());
            let mpv = core.mpv().unwrap();
            assert_eq!(mpv.get_property::<f64>("volume").unwrap(), 125.);
            assert!(mpv.get_property::<bool>("mute").unwrap());
            assert!(!mpv.get_property::<bool>("stop-screensaver").unwrap());
        }
        settings.skin_id = "netflix".into();
        player.set_video_preferences((&settings).into());
        let mut core = player.core.lock();
        core.handle_command(PlayerCommand::SetVolume { token: 0, volume: 180. }).unwrap();
        core.handle_command(PlayerCommand::SetMute { token: 0, muted: false }).unwrap();
        let mpv = core.mpv().unwrap();
        assert_eq!(mpv.get_property::<f64>("volume").unwrap(), 180.);
        assert!(!mpv.get_property::<bool>("mute").unwrap());
    }

    #[test]
    fn remote_skip_bursts_are_bounded_and_do_not_delay_other_media() {
        use super::*;
        let mut slot = SeekCoalesceSlot::default();
        let start = Instant::now();
        slot.schedule_skip(1, true, start);
        assert!(slot.dispatch_at.is_none());
        for step in 1..=14 {
            slot.schedule_skip(1, true, start + Duration::from_millis(step * 50));
            let deadline = (step * 50 + 100).min(700);
            assert_eq!(slot.dispatch_at, Some(start + Duration::from_millis(deadline)));
        }
        slot.schedule_skip(2, true, start + Duration::from_millis(750));
        assert!(slot.dispatch_at.is_none());
        slot.schedule_skip(2, false, start + Duration::from_millis(800));
        assert!(slot.dispatch_at.is_none());
    }

    #[test]
    fn range_capable_cache_prevents_seek_clamping() {
        // Confirmed byte-range cache overrides stale/errored mpv partially-seekable.
        assert!(!super::remote_seek_blocked(true, false, false, true, false, false));
        // Unconfirmed remote stream without random seek remains blocked.
        assert!(super::remote_seek_blocked(true, false, false, false, false, false));
        // Other seek-capable sources stay unblocked.
        assert!(!super::remote_seek_blocked(true, true, false, false, false, false));
        assert!(!super::remote_seek_blocked(true, false, true, false, false, false));
        assert!(!super::remote_seek_blocked(true, false, false, false, true, false));
        assert!(!super::remote_seek_blocked(true, false, false, false, false, true));
        // Local files are never seek-blocked.
        assert!(!super::remote_seek_blocked(false, false, false, false, false, false));
    }

    #[test]
    fn cached_transcode_seeks_require_continuity_and_landing_room() {
        let ranges = [(0., 12.), (15., 26.)];
        assert!(super::same_packet_window(&ranges, 6., 10.));
        assert!(super::same_packet_window(&ranges, 6., 2.));
        for target in [0., 11.9, 14., 19., 27.] {
            assert!(!super::same_packet_window(&ranges, 6., target));
        }
    }

    #[test]
    fn queue_transition_discards_pending_seeks_and_uses_new_stream_offset() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        core.seek_restart_in_flight = Instant::now();
        core.restart_at_media_time(91.);
        assert_eq!(core.pending_restart_secs, Some(91.));
        core.seek_slot.0.lock().unwrap().pending =
            Some((0, PendingSeekTarget::Absolute { seconds: 8., exact: false }));
        *core.seek_guard.lock() = Some((0, 91., Instant::now()));
        core.snapshot.write().seek_in_progress = true;

        let url = "http://127.0.0.1:1/api/valor/stream/episode?src_h=1080&quality=480p&t=12.5";
        core.play_queue_path(Some(url.into()), 0).unwrap();
        assert!(core.pending_restart_secs.is_none());
        assert!(core.seek_slot.0.lock().unwrap().pending.is_none());
        assert!(core.seek_guard.lock().is_none());
        assert!(core.server_started_stream);
        assert_eq!(core.pending_seek_secs, 0.);
        {
            let snap = core.snapshot.read();
            assert!(!snap.seek_in_progress);
            assert!(snap.server_started_stream);
            assert_eq!((snap.start_offset_secs, snap.position_secs), (12.5, 12.5));
        }
        core.seek_restart_in_flight = Instant::now() - Duration::from_secs(1);
        core.handle_command(PlayerCommand::Seek { token: 0, seconds: 67., exact: true }).unwrap();
        assert!(core.active_path.as_ref().unwrap().to_string_lossy().contains("t=67.00"));
        let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/remote_zip/opening.mkv");
        core.play_queue_path(Some(local), 0).unwrap();
        assert!(!core.server_started_stream);
        assert_eq!(core.snapshot.read().start_offset_secs, 0.);
    }

    #[test]
    fn exhausted_watchdog_reports_once_and_manual_retry_rearms_it() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        core.active_path = Some("http://127.0.0.1:1/api/valor/stream/a?quality=360p".into());
        core.server_started_stream = true;
        core.load_started_at = Instant::now() - Duration::from_secs(75);
        core.retry_path = core.active_path.clone();
        core.retry_count = 3;
        for _ in 0..4 { core.pump(); }
        core.handle_load_failure(-13, "");
        assert_eq!(core.snapshot.read().state, PlaybackState::Error);
        let failures = player.events().try_iter()
            .filter(|e| matches!(e, PlayerEvent::LoadFailed { .. })).count();
        assert_eq!(failures, 1);
        core.handle_command(PlayerCommand::Retry { token: 0 }).unwrap();
        assert_eq!(core.snapshot.read().state, PlaybackState::Buffering);
        core.handle_load_failure(-13, "");
        assert_eq!(core.retry_count, 1);
        assert!(core.next_retry_at.is_some());
    }

    #[test]
    fn decoder_rejects_unknown_format_without_retry_or_fatal_error() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        core.active_path = Some("https://example.invalid/bad.mkv".into());
        core.mpv().unwrap().command("loadfile", &["memory://invalid-media", "replace"]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && core.snapshot.read().state != PlaybackState::Error {
            core.pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        let snap = core.snapshot.read();
        assert_eq!(snap.error_message, Some(friendly_load_error(-17, "")));
        assert_eq!(snap.retry_count, 0);
        assert!(core.next_retry_at.is_none());
        assert!(!player.events().try_iter().any(|e| matches!(e, PlayerEvent::Fatal(_))));
    }

    #[test]
    fn failed_preparation_preserves_playback_and_only_notifies_manual_choices() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        let old = PathBuf::from("http://peer/api/valor/stream/a?quality=original");
        core.active_path = Some(old.clone());
        core.snapshot.write().state = PlaybackState::Paused;
        for mode in [SwitchMode::Manual, SwitchMode::Automatic] {
            // An invalid preparation URL fails locally without contacting a server.
            core.remote.switch = Some(crate::remote::Switch::prepare(
                "new".into(), "invalid\nurl".into(), mode,
            ));
            let deadline = Instant::now() + Duration::from_secs(2);
            while core.remote.switch.is_some() && Instant::now() < deadline {
                core.poll_switch();
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(core.remote.switch.is_none());
            assert_eq!(core.active_path.as_ref(), Some(&old));
            assert_eq!(core.snapshot.read().state, PlaybackState::Paused);
            let notified = player.events().try_iter().any(|e| matches!(e, PlayerEvent::Toast(_)));
            assert_eq!(notified, mode == SwitchMode::Manual);
        }
    }

    #[test]
    fn transient_stream_failure_stays_in_buffering_until_retries_are_exhausted() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        core.active_path = Some(PathBuf::from("https://example.org/episode.mkv"));
        core.snapshot.write().position_secs = 42.;
        for attempt in 1..=3 {
            core.handle_load_failure(-13, "");
            assert!(core.next_retry_at.take().is_some());
            let snap = core.snapshot.read();
            assert_eq!(snap.state, PlaybackState::Buffering);
            assert!(snap.retry_in_progress && snap.error_message.is_none());
            assert_eq!(snap.retry_count, attempt);
            assert_eq!(snap.position_secs, 42.);
        }
        core.handle_load_failure(-13, "");
        let snap = core.snapshot.read();
        assert_eq!(snap.state, PlaybackState::Error);
        assert!(!snap.retry_in_progress && snap.error_message.is_some());
    }

    #[test]
    fn mid_playback_cache_issue_waits_for_cached_drain_and_halts_decoder_on_error() {
        use super::*;
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/rate-limit.mkv", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = conn.read(&mut buf);
                let body = br#"{"success":false,"value":"file_rate_limited_captcha_required"}"#;
                let _ = write!(
                    conn,
                    "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = conn.write_all(body);
            }
        });

        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        let disk = crate::disk_cache::Session::start_with_resume(&url, NetworkCache::default(), false).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && disk.issue().is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(disk.issue(), Some("VAL-115"));

        // Load a real playable source into mpv so it is actively playing (not paused-for-cache).
        core.active_path = Some(PathBuf::from(&url));
        core.mpv()
            .unwrap()
            .command("loadfile", &["av://lavfi:sine=frequency=440:duration=10", "replace"])
            .unwrap();
        let loaded_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < loaded_deadline && !core.ever_loaded {
            core.pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(core.ever_loaded);
        assert_eq!(core.snapshot.read().state, PlaybackState::Playing);
        assert!(!core.mpv.as_ref().unwrap().get_property::<bool>("idle-active").unwrap_or(true));

        // Attach the rate-limited disk cache mid-playback while decoder still has cached frames.
        // While not paused-for-cache, pump() must NOT abort prematurely.
        core.remote.disk = Some(disk);
        core.pump();
        assert_eq!(core.snapshot.read().state, PlaybackState::Playing);

        // Once playback actually fails/stalls on the uncached gap, terminal error halts mpv immediately.
        core.handle_load_failure(-13, "");
        assert_eq!(core.snapshot.read().state, PlaybackState::Error);
        assert_eq!(core.snapshot.read().error_message.as_deref(), Some("VAL-115"));
        let stop_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < stop_deadline
            && !core.mpv.as_ref().unwrap().get_property::<bool>("idle-active").unwrap_or(false)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(core.mpv.as_ref().unwrap().get_property::<bool>("idle-active").unwrap_or(false));
    }

    #[test]
    fn web_response_ends_loading_without_retries() {
        use super::*;
        use std::io::{Read, Write};
        for (status, expected) in [
            ("200 OK", "VAL-114"),
            ("401 Unauthorized", "VAL-102"),
            ("403 Forbidden", "VAL-102"),
            ("404 Not Found", "VAL-104"),
            ("429 Too Many Requests", "VAL-115"),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let path = PathBuf::from(format!(
                "http://{}/movie.mkv",
                listener.local_addr().unwrap()
            ));
            std::thread::spawn(move || {
                let (mut conn, _) = listener.accept().unwrap();
                let mut buf = [0; 2048];
                let _ = conn.read(&mut buf).unwrap();
                write!(conn, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 4\r\n\r\npage").unwrap();
            });
            let player = PlayerService::spawn(None);
            player
                .send(PlayerCommand::Open {
                    paths: vec![path.clone()],
                    start_index: 0,
                    start_position_secs: 0.,
                    origin: crate::OpenOrigin::default(),
                    server_started: false,
                })
                .unwrap();
            let start = Instant::now();
            loop {
                player.pump();
                let snapshot = player.snapshot().read().clone();
                if snapshot.state == PlaybackState::Error {
                    assert_eq!(snapshot.error_message.as_deref(), Some(expected));
                    assert_eq!(snapshot.path, Some(path));
                    assert!(!snapshot.retry_in_progress);
                    assert_eq!(snapshot.retry_count, 0);
                    break;
                }
                assert!(start.elapsed().as_secs() < 5, "{:?}", snapshot.state);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }

    #[test]
    fn remote_streams_enable_adaptive_buffering() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        let PlayerCore { mpv, remote, .. } = &mut *core;
        let m = mpv.as_ref().unwrap();
        for path in ["https://example.invalid/video.mkv", "http://127.0.0.1:1234/valor-zip/a/video.mkv"] {
            configure_stream_buffer(m, NetworkCache::default(), remote, std::path::Path::new(path));
            assert!(m.get_property::<bool>("cache-pause").unwrap());
            assert!(m.get_property::<bool>("cache-pause-initial").unwrap());
            assert_eq!(m.get_property::<f64>("cache-pause-wait").unwrap(), 5.);
        }
    }

    #[test]
    fn local_buffer_is_bounded_after_network_playback() {
        use super::*;
        let player = PlayerService::spawn(None);
        let core = player.core.lock();
        let mpv = core.mpv.as_ref().unwrap();
        configure_remote_buffer(mpv, NetworkCache::default(), false);
        configure_local_buffer(mpv);
        assert_eq!(mpv.get_property::<i64>("demuxer-max-bytes").unwrap(), 48 * 1_048_576);
        assert_eq!(mpv.get_property::<i64>("demuxer-max-back-bytes").unwrap(), 16 * 1_048_576);
        assert_eq!(mpv.get_property::<f64>("cache-secs").unwrap(), 12.);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_subtitle_uploads_avoid_stale_glyphs() {
        let player = super::PlayerService::spawn(None);
        let core = player.core.lock();
        let mpv = core.mpv.as_ref().unwrap();
        assert!(!mpv.get_property::<bool>("opengl-pbo").unwrap());
        assert!(mpv.get_property::<bool>("force-rgba-osd-rendering").unwrap());
    }

    #[test]
    fn pgs_padding_is_not_added_twice() {
        let timeline = super::sub_pos_from_margin_y(82);
        assert_eq!(super::subtitle_position(100., timeline, 12.03), 100.);
        assert_eq!(super::subtitle_position(100., timeline, 0.), timeline);
        assert_eq!(super::subtitle_position(100., timeline, 5.), timeline + 5.);
        assert_eq!(super::subtitle_position(75., timeline, 12.03), 75.);
    }

    #[test]
    fn subtitle_margin_maps_to_sub_pos_for_all_formats() {
        let player = super::PlayerService::spawn(None);
        let mut core = player.core.lock();
        let token = core.snapshot.read().token;
        let position = |core: &super::PlayerCore| core.mpv.as_ref().unwrap().get_property::<f64>("sub-pos").unwrap();
        assert_eq!(core.mpv.as_ref().unwrap().get_property::<i64>("sub-margin-y").unwrap(), 0);
        assert!((position(&core) - 85.27778).abs() < 0.001);
        assert!((super::sub_pos_from_margin_y(82) - 88.61111).abs() < 0.001);
        core.handle_command(super::PlayerCommand::SetSubMarginY { token, margin_y: 144 }).unwrap();
        core.handle_command(super::PlayerCommand::SetSubtitleAppearance {
            token, scale: 1., pos: 100, color: "#FFFFFF".into(), bold: false, box_bg: false,
        }).unwrap();
        assert_eq!(position(&core), 80.);
        assert_eq!(super::sub_pos_from_margin_y(0), 100.);
    }

    #[test]
    fn subtitle_settings_override_formats_and_stay_independent_of_video_scaling() {
        let player = super::PlayerService::spawn(None);
        let mut core = player.core.lock();
        let token = core.snapshot.read().token;
        {
            let mpv = core.mpv.as_ref().unwrap();
            assert_eq!(mpv.get_property::<String>("sub-ass-override").unwrap(), "strip");
            assert!(!mpv.get_property::<bool>("embeddedfonts").unwrap());
            assert!(mpv.get_property::<bool>("sub-ass-scale-with-window").unwrap());
            assert!(mpv.get_property::<bool>("sub-scale-with-window").unwrap());
            assert!(mpv.get_property::<bool>("sub-scale-by-window").unwrap());
            assert_eq!(mpv.get_property::<String>("sub-ass-use-video-data").unwrap(), "none");
            assert_eq!(mpv.get_property::<String>("blend-subtitles").unwrap(), "no");
            assert!(!mpv.get_property::<bool>("stretch-dvd-subs").unwrap());
            assert!(!mpv.get_property::<bool>("stretch-image-subs-to-screen").unwrap());
            assert!(mpv.get_property::<bool>("sub-use-margins").unwrap());
            assert!(mpv.get_property::<bool>("sub-ass-force-margins").unwrap());
        }

        core.handle_command(super::PlayerCommand::SetSubtitleAppearance {
            token,
            scale: 1.35,
            pos: 78,
            color: "#FFF5D547".into(),
            bold: true,
            box_bg: true,
        })
        .unwrap();

        // Switch through Stretch, Fit, and Fill; subtitle appearance & window anchoring must not change.
        for (keep, panscan, zoom) in [(false, 0.0, 0.0), (true, 0.0, 0.0), (true, 1.0, 0.0)] {
            core.handle_command(super::PlayerCommand::SetKeepAspect { token, keep })
                .unwrap();
            core.handle_command(super::PlayerCommand::SetViewingOptions {
                token,
                aspect: "auto".into(),
                zoom,
                panscan,
                rotate: 0,
                hflip: false,
                vflip: false,
                ab_a: None,
                ab_b: None,
            })
            .unwrap();
            let mpv = core.mpv.as_ref().unwrap();
            assert!((mpv.get_property::<f64>("sub-scale").unwrap() - 1.35).abs() < 1e-5);
            assert_eq!(mpv.get_property::<f64>("sub-pos").unwrap(), 78.0);
            assert_eq!(mpv.get_property::<String>("sub-color").unwrap(), "#FFF5D547");
            assert_eq!(mpv.get_property::<String>("sub-ass-override").unwrap(), "strip");
            assert!(mpv.get_property::<bool>("sub-ass-scale-with-window").unwrap());
            assert_eq!(mpv.get_property::<String>("sub-ass-use-video-data").unwrap(), "none");
        }
    }

    #[test]
    fn zip_queue_can_reach_staging_threshold_before_the_marker() {
        use super::{zip_ahead_seconds, NetworkCache};
        let config = NetworkCache::default();
        let limit = 40;
        assert_eq!(zip_ahead_seconds(config, None, true), limit);
        assert_eq!(zip_ahead_seconds(config, Some(11.), true), 11);
        assert_eq!(zip_ahead_seconds(config, None, false), 30);
    }

    #[test]
    fn zip_buffer_follows_marker_and_restores_live_ram_split() {
        use super::*;
        let player = PlayerService::spawn(None);
        {
            let mut core = player.core.lock();
            let PlayerCore { mpv, remote, .. } = &mut *core;
            configure_stream_buffer(mpv.as_ref().unwrap(), NetworkCache::default(), remote,
                std::path::Path::new("http://127.0.0.1:1234/valor-zip/a/video.mkv"));
        }
        let check = |expected: f64| {
            let core = player.core.lock();
            let m = core.mpv.as_ref().unwrap();
            assert_eq!(m.get_property::<f64>("cache-secs").unwrap(), expected);
            assert_eq!(m.get_property::<f64>("demuxer-readahead-secs").unwrap(), expected.min(20.));
        };
        check(6.);
        player.update_zip_buffer(0, Some(9.5));
        check(9.);
        player.update_zip_buffer(0, Some(0.));
        check(2.);
        player.set_network_cache(NetworkCache { ram_mib: 128, ram_forward_pct: 75, ..Default::default() });
        player.update_zip_buffer(0, None);
        check(30.);
        let core = player.core.lock();
        let m = core.mpv.as_ref().unwrap();
        assert!(!m.get_property::<bool>("demuxer-donate-buffer").unwrap());
        assert_eq!(m.get_property::<i64>("demuxer-max-bytes").unwrap(), 72 * 1_048_576);
        assert_eq!(m.get_property::<i64>("demuxer-max-back-bytes").unwrap(), 24 * 1_048_576);
    }

    #[test]
    fn direct_packet_limits_follow_live_settings() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        let PlayerCore { mpv, remote, .. } = &mut *core;
        configure_stream_buffer(mpv.as_ref().unwrap(), NetworkCache::default(), remote,
            std::path::Path::new("https://example.invalid/movie.mp4"));
        for (ram_mib, ram_forward_pct) in [(128, 75), (16, 25)] {
            let config = NetworkCache { ram_mib, ram_forward_pct, ..Default::default() };
            player.set_network_cache(config);
            core.pump();
            let m = core.mpv.as_ref().unwrap();
            let (ahead, back) = config.ram_split();
            assert_eq!(m.get_property::<i64>("demuxer-max-bytes").unwrap(), i64::from(ahead) << 20);
            assert_eq!(m.get_property::<i64>("demuxer-max-back-bytes").unwrap(), i64::from(back) << 20);
        }
    }

    #[test]
    fn network_cache_allocation_reaches_mpv_and_survives_skips() {
        use super::*;
        let player = PlayerService::spawn(None);
        player.set_network_cache(NetworkCache {
            disk_enabled: false,
            ram_mib: 128,
            ram_forward_pct: 75,
            ..Default::default()
        });
        let mut core = player.core.lock();
        let config = *core.network_cache.read();
        configure_remote_buffer(core.mpv.as_ref().unwrap(), config, false);
        core.remote.seek();
        core.remote.seek();
        let PlayerCore { remote, mpv, .. } = &mut *core;
        let m = mpv.as_ref().unwrap();
        remote.sample_with_disk(m, 600., 0.);
        assert_eq!(m.get_property::<i64>("demuxer-max-bytes").unwrap(), 96 * 1_048_576);
        assert_eq!(m.get_property::<i64>("demuxer-max-back-bytes").unwrap(), 32 * 1_048_576);
    }

    #[test]
    fn disk_and_packet_windows_allow_cached_skips_without_crossing_gaps() {
        use super::cached_seek_window;
        let disk = (30., 90.);
        assert_eq!(cached_seek_window(disk, Some((10., 45.)), 35.), Some((10., 90.)));
        assert_eq!(cached_seek_window(disk, Some((5., 20.)), 12.), Some((5., 20.)));
        assert_eq!(cached_seek_window(disk, None, 45.), Some(disk));
        assert_eq!(cached_seek_window(disk, None, 12.), None);
        assert_eq!(cached_seek_window((0., 0.), Some((1., 12.)), 5.), Some((1., 12.)));
    }

    #[test]
    fn sequential_seek_stays_within_retained_packets() {
        let mut snap = crate::PlayerSnapshot::default();
        assert_eq!(snap.seek_target(600.), 600.);
        snap.buffered_seek = Some((18., 49.));
        assert_eq!(snap.seek_target(0.), 18.);
        assert_eq!(snap.seek_target(34.), 34.);
        assert_eq!(snap.seek_target(600.), 49.);
    }

    #[test]
    #[ignore = "requires VALOR_PLAYBACK_SOURCE pointing to a private text file with a seekable video or ZIP URL"]
    fn live_remote_playback_and_seeks() {
        use super::*;
        use crate::remote_zip::{inspect_source, InspectedSource, Opening, Source};
        let input = std::fs::read_to_string(std::env::var_os("VALOR_PLAYBACK_SOURCE").unwrap()).unwrap();
        let config = NetworkCache { ram_mib: 256, disk_mb: 256, retention_minutes: 0, ..Default::default() };
        let start = Instant::now();
        let (url, proxy) = match inspect_source(input.trim().into()).unwrap() {
            InspectedSource::Direct(media) => (media.url, None),
            InspectedSource::List(col) => {
                let Source::Play(stream) = col.select_with_cache(0, config).unwrap() else { panic!() };
                (stream.url.clone(), Some(stream))
            }
        };
        println!("inspected in {:.2}s", start.elapsed().as_secs_f64());
        crate::range_plan::trial_ms();
        let player = PlayerService::spawn(None);
        player.set_network_cache(config);
        player.send(PlayerCommand::Open {
            paths: vec![url.clone().into()], start_index: 0, start_position_secs: 0.,
            origin: Default::default(), server_started: false,
        }).unwrap();
        let mut token = 0;
        let mut peak = 0;
        let mut report = Instant::now();
        let sustain = std::env::var("VALOR_PLAYBACK_SECONDS").ok().and_then(|s| s.parse::<f64>().ok()).unwrap_or(5.);
        for (target, advance) in [(0., 3.), (73., 2.), (8., 2.), (58., sustain)] {
            println!("begin target={target} ms={}",crate::range_plan::trial_ms());
            let since = Instant::now();
            if target > 0. {
                player.send(PlayerCommand::Seek {token, seconds:target, exact:true}).unwrap();
            }
            let mut landed = None;
            let mut stalls = 0;
            let mut was_buffering = false;
            let mut first_clock = None;
            let mut last_motion = Instant::now();
            let mut last_pts = -1.;
            let mut longest_gap = Duration::ZERO;
            loop {
                player.pump();
                let s = player.snapshot().read().clone();
                assert!(!matches!(s.state, PlaybackState::Error | PlaybackState::Finished), "unexpected state at {target}: {:?}", s.state);
                let mut stats = s.transfer;
                peak = peak.max(s.zip_connections.unwrap_or_default().0);
                if let Some(stream) = &proxy {
                    stream.update_playback(&url, &s, None, false, false, &Opening::default());
                    player.update_zip_buffer(s.token, None);
                    let ahead = stream.buffered(&url, s.duration_secs).into_iter()
                        .filter(|&(a,b)| a <= s.position_secs && b >= s.position_secs)
                        .map(|(_,b)| b-s.position_secs).fold(0., f64::max);
                    player.set_zip_disk_ahead(s.token, ahead);
                    stats = stream.transfer(&url);
                    peak = peak.max(stream.connections(&url).unwrap_or_default().0);
                }
                let (pts, width, paused, seeking) = {
                    let core = player.core.lock();
                    let m = core.mpv.as_ref().unwrap();
                    (m.get_property::<f64>("time-pos").unwrap_or(-1.),
                     m.get_property::<i64>("video-out-params/w").unwrap_or(0),
                     m.get_property::<bool>("paused-for-cache").unwrap_or(false),
                     m.get_property::<bool>("seeking").unwrap_or(true))
                };
                if report.elapsed() >= Duration::from_secs(5) {
                    println!("target={target} state={:?} pts={pts:.2} paused={paused} MB/s={:.2} peak={peak}",
                        s.state, stats.unwrap_or_default().bytes_per_second as f64 / 1e6);
                    report = Instant::now();
                }
                if landed.is_some() && pts > last_pts {
                    longest_gap = longest_gap.max(last_motion.elapsed());
                    last_motion = Instant::now();
                    last_pts = pts;
                }
                if landed.is_some() && paused && !was_buffering {stalls += 1;}
                was_buffering = paused;
                if s.state == PlaybackState::Playing && !s.seek_in_progress && !seeking && !paused && width > 0 && pts >= target - 0.1 {
                    if landed.is_none() && pts < target + 3. {
                        let first = first_clock.get_or_insert(pts);
                        if pts <= *first + 0.01 {
                            assert!(since.elapsed().as_secs_f64() < 45.);
                            std::thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                        token = s.token;
                        landed = Some(pts);
                        last_motion = Instant::now();
                        last_pts = pts;
                        println!("target={target} first_pts={pts:.3} width={width} landed={:.2}s",since.elapsed().as_secs_f64());
                    }
                    if landed.is_some_and(|p| pts >= p + advance) {
                        println!("advanced to {pts:.3}s, stalls={stalls}, longest_gap_ms={}, elapsed={:.2}s",longest_gap.as_millis(),since.elapsed().as_secs_f64());
                        break;
                    }
                }
                assert!(since.elapsed().as_secs_f64() < advance + 45., "target={target}, pts={pts}, state={:?}",s.state);
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    #[test]
    #[ignore = "run scripts/test_buffering.py for the throttled long-GOP fixture"]
    fn playback_buffering_and_skips() {
        use super::*;
        let stall = std::env::var_os("VALOR_TEST_STALL").is_some();
        let player = PlayerService::spawn(None);
        player.set_network_cache(NetworkCache {
            disk_enabled: !stall, disk_mb: 64, retention_minutes: 0, ..Default::default()
        });
        player.send(PlayerCommand::Open {
            paths: vec![std::env::var("VALOR_STRESS_URL").unwrap().into()],
            start_index: 0, start_position_secs: 0., origin: Default::default(), server_started: false,
        }).unwrap();

        let start = Instant::now();
        let mut next = start;
        let mut count = 0;
        let mut base = None;
        let mut accelerated = false;
        let mut measured = false;
        let mut drained = false;
        let mut resumed = false;
        loop {
            std::thread::sleep(Duration::from_millis(10));
            player.pump();
            let s = player.snapshot().read().clone();
            assert!(start.elapsed() < Duration::from_secs(35), "{:?} at {}", s.state, s.position_secs);
            assert_ne!(s.state, PlaybackState::Error);
            let Some(core) = player.core.try_lock() else { continue };
            let Some(m) = &core.mpv else { continue };
            let Ok(pts) = m.get_property::<f64>("time-pos") else { continue };
            let playing = s.state == PlaybackState::Playing && !s.seek_in_progress
                && !m.get_property::<bool>("seeking").unwrap_or(true)
                && !m.get_property::<bool>("paused-for-cache").unwrap_or(true);
            if stall {
                if !accelerated && playing && pts > 0.1 {
                    m.set_property("speed", 3.0_f64).unwrap();
                    accelerated = true;
                }
                if pts > 20. && s.state == PlaybackState::Buffering {
                    drained |= s.queued_range.is_none() && crate::remote::forward_bytes(m) == Some(0);
                    measured |= s.cache_pause.is_some_and(|(since, pct)|
                        since.elapsed().as_millis() >= 1500 && matches!(pct, Some(1..=99)));
                }
                if measured && playing {
                    assert!(s.cache_pause.is_none());
                    resumed |= s.queued_range.is_some_and(|(a,b)| a <= pts + 1. && b > pts + 1.)
                        && !s.ram_ranges.iter().any(|&(a,b)| a <= pts && pts <= b)
                        && crate::remote::forward_bytes(m).unwrap_or_default() > 0;
                }
                if pts > 31. {
                    assert!(drained && measured && resumed, "drained={drained} measured={measured} resumed={resumed}");
                    break;
                }
                continue;
            }
            drop(core);
            if playing && pts > 0.4 && !s.seek_blocked {
                base.get_or_insert(s.position_secs);
            }
            let Some(origin) = base else { continue };
            if count < 3 && Instant::now() >= next {
                player.send(PlayerCommand::SkipRel { token: s.token, seconds: 10. }).unwrap();
                count += 1;
                next = Instant::now() + Duration::from_millis(170);
            } else if count == 3 && playing && pts > origin + 30.25 {
                assert!(pts < origin + 32., "landed at {pts}");
                player.send(PlayerCommand::SkipRel { token: s.token, seconds: -10. }).unwrap();
                count += 1;
            } else if count == 4 && playing && pts > origin + 20.75 && pts < origin + 22. {
                break;
            }
        }
    }


    #[test]
    #[ignore = "run scripts/stress_remote.py with a local test clip"]
    fn rapid_remote_skips() {
        use super::*;
        use crate::remote_zip::{inspect_source, InspectedSource, Opening, Source};
        let started = Instant::now();
        let input = std::env::var("VALOR_STRESS_URL").unwrap();
        let config = NetworkCache { disk_mb: 64, retention_minutes: 0, ..Default::default() };
        let source = inspect_source(input).unwrap();
        let listed = started.elapsed();
        let (url, stream) = match source {
            InspectedSource::Direct(media) => (media.url, None),
            InspectedSource::List(col) => {
                let Source::Play(s) = col.select_with_cache(0, config).unwrap() else { panic!() };
                (s.url.clone(), Some(s))
            }
        };
        let selected = started.elapsed();
        let player = PlayerService::spawn(None);
        player.set_network_cache(config);
        player.send(PlayerCommand::Open {
            paths: vec![url.clone().into()], start_index: 0, start_position_secs: 0.,
            origin: Default::default(), server_started: false,
        }).unwrap();
        let tick = || {
            player.pump();
            let s = player.snapshot().read().clone();
            assert_ne!(s.state, PlaybackState::Error, "{:?}", s.error_message);
            if let Some(stream) = &stream {
                stream.update_playback(&url, &s, None, false, false, &Opening::default());
                player.update_zip_buffer(s.token, None);
            }
            std::thread::sleep(Duration::from_millis(10));
            s
        };
        let decoder = || {
            let c = player.core.try_lock()?;
            let m = c.mpv.as_ref()?;
            if m.get_property::<bool>("seeking").unwrap_or(true)
                || m.get_property::<bool>("paused-for-cache").unwrap_or(true) { return None; }
            m.get_property::<f64>("time-pos").ok()
        };
        let token = loop {
            let s = tick();
            assert!(started.elapsed() < Duration::from_secs(35), "startup {:?}", s.state);
            if s.state == PlaybackState::Playing && !s.seek_blocked && decoder().is_some_and(|t| t > 0.1) {
                assert!(s.duration_secs > 90.);
                break s.token;
            }
        };
        println!("listed_ms={} selected_ms={} playing_ms={}", listed.as_millis(), selected.as_millis(), started.elapsed().as_millis());
        let scrub = std::env::var_os("VALOR_STRESS_SCRUB").is_some();
        for (index, final_pos) in [73., 8., 58.].into_iter().enumerate() {
            if scrub {
                let config = NetworkCache {
                    disk_mb: [128, 64, 96][index],
                    disk_forward_pct: [90, 10, 50][index],
                    ram_mib: [64, 16, 40][index],
                    ram_forward_pct: [75, 25, 80][index],
                    ..config
                };
                player.set_network_cache(config);
                if let Some(stream) = &stream { stream.set_network_cache(config); }
            }
            for seconds in [60., 4., 80., 16., 51., 7., 85., 25., 69., 10., 42., final_pos] {
                let command = if scrub {
                    PlayerCommand::Seek { token, seconds, exact: true }
                } else {
                    PlayerCommand::Skip { token, seconds, exact: true }
                };
                player.send(command).unwrap();
                for _ in 0..if scrub { 2 } else { 5 } { tick(); }
            }
            let wait = Instant::now();
            let mut landed = None;
            loop {
                let s = tick();
                let actual = decoder();
                if let Some(pos) = actual.filter(|t| *t >= final_pos - 0.1 && *t < final_pos + 4.) {
                    if pos - *landed.get_or_insert(pos) > 0.25 && !s.seek_in_progress {
                        println!("target={final_pos} advancing_ms={}", wait.elapsed().as_millis());
                        break;
                    }
                }
                assert!(wait.elapsed() < Duration::from_secs(25),
                    "target={final_pos} decoder={actual:?} ui={} state={:?}", s.position_secs, s.state);
            }
        }
    }

    #[test]
    #[ignore = "set VALOR_TEST_STREAM to a long HTTP video and VALOR_SEQUENTIAL for no ranges"]
    fn progressive_http() {
        use super::*;
        let url = std::env::var("VALOR_TEST_STREAM").unwrap();
        let sequential = std::env::var_os("VALOR_SEQUENTIAL").is_some();
        let player = PlayerService::spawn(None);
        if std::env::var_os("VALOR_RAM_ONLY").is_some() {
            player.set_network_cache(NetworkCache { disk_enabled: false, ..Default::default() });
        }
        player.send(PlayerCommand::Open {
            paths: vec![url.into()],
            start_index: 0,
            start_position_secs: 0.,
            origin: crate::OpenOrigin::default(),
            server_started: false,
        }).unwrap();
        let start = Instant::now();
        let mut target = None;
        let mut returning = false;
        let mut saw_ram = false;
        let mut saw_disk = false;
        let mut saw_transfer = false;
        loop {
            player.pump();
            let snap = player.snapshot().read().clone();
            saw_disk |= !snap.disk_ranges.is_empty();
            if let Some(stats) = snap.transfer {
                saw_transfer |= !stats.estimated && stats.bytes > 0;
            }
            saw_ram |= !snap.ram_ranges.is_empty();
            assert_ne!(snap.state, PlaybackState::Error, "{:?}", snap.error_message);
            assert!(start.elapsed().as_secs() < 75, "{:?} at {}", snap.state, snap.position_secs);
            if snap.state == PlaybackState::Playing && snap.position_secs > 0.5 {
                if sequential && (snap.seek_blocked || snap.buffered_seek.is_some_and(|(_, end)| end < 14.)) {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                    continue;
                }
                assert!(!snap.seek_blocked);
                assert_eq!(snap.buffered_seek.is_some(), sequential);
                if let Some(t) = target {
                    if returning {
                        if snap.position_secs > 3.5 && snap.position_secs < 5. {
                            assert!(saw_ram);
                            if std::env::var_os("VALOR_CHECK_DISK").is_some() {
                                assert_eq!(saw_disk, std::env::var_os("VALOR_RAM_ONLY").is_none());
                                if saw_disk { assert!(saw_transfer); }
                            }
                            break;
                        }
                    } else if snap.position_secs > t {
                        player.send(PlayerCommand::Skip { token: snap.token, seconds: 3., exact: true }).unwrap();
                        returning = true;
                    }
                } else if snap.duration_secs > 20. {
                    let seconds = if sequential { 11. } else { snap.duration_secs * 0.7 };
                    eprintln!("playing after {:?}, seeking to {seconds}", start.elapsed());
                    player.send(PlayerCommand::Seek { token: snap.token, seconds, exact: true }).unwrap();
                    target = Some(seconds + 0.5);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    use super::{
        auto_height_for_bw, auto_next_height, clean_remote_media_title,
        clean_title_from_filename, quality_token_of, valor_stream_url_with_bw,
        display_name_from_url, friendly_load_error, is_remote_stream_path,
        is_retryable_load_error, mpv_error_from_end_file, parse_content_disposition,
        percent_decode_uri_component,
    };
    use std::path::Path;

    #[test]
    #[cfg(target_os="macos")]
    fn mac_gl_loader_resolves_core_functions() {
        for symbol in ["glGetString","glBindTexture","glClear","glBindFramebuffer"] {
            assert!(!super::native_gl_proc(&(),symbol).is_null(),"{symbol}");
        }
    }

    #[test]
    fn server_seek_uses_absolute_playhead() {
        assert_eq!(super::media_position(0.25, 720.0), 720.25);
        assert_eq!(super::media_position(720.25, 0.0), 720.25);
    }

    #[test]
    fn meter_tracks_decoded_tone_and_returns_to_silence() {
        let player = super::PlayerService::spawn(None);
        let core = player.core.lock();
        let mpv = core.mpv.as_ref().unwrap();
        assert_eq!(super::meter_peak(mpv), None);
        mpv.command("loadfile", &["av://lavfi:sine=frequency=440:duration=1,apad=pad_dur=1"]).unwrap();
        let start = std::time::Instant::now();
        let mut heard = false;
        while start.elapsed().as_secs() < 4 {
            if let Some(peak) = super::meter_peak(mpv) {
                if peak > 0.05 { heard = true; }
                if heard && peak == 0. { return; }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("expected tone followed by silence, heard tone = {heard}");
    }

    #[test]
    fn remote_display_name_follows_vlc_item_naming() {
        // Last path segment, query stripped, percent-decoded, '/' -> ' '.
        assert_eq!(
            display_name_from_url("http://192.168.31.10:9472/api/valor/stream/abc123?st=42&quality=auto"),
            "Shared video"
        );
        assert_eq!(
            display_name_from_url("http://h:9472/files/My%20Movie%20(2020).mkv"),
            "My Movie (2020).mkv"
        );
        // Valid UTF-8 multi-byte escapes decode as text, not mojibake.
        assert_eq!(
            display_name_from_url("http://h:9472/files/Caf%C3%A9%20Society.mkv"),
            "Café Society.mkv"
        );
        // '+' in a path is a literal plus (RFC 3986), never a space.
        assert_eq!(
            display_name_from_url("http://h:9472/files/C%2B%2B%20Primer.mp4"),
            "C++ Primer.mp4"
        );
        assert_eq!(display_name_from_url("http://h:9472/a+b.mkv"), "a+b.mkv");
        // No path -> host is the name.
        assert_eq!(display_name_from_url("http://myhost:9472/"), "myhost:9472");
        assert_eq!(display_name_from_url("http://myhost:9472"), "myhost:9472");
        // Invalid escapes stay verbatim.
        assert_eq!(percent_decode_uri_component("100%zz"), "100%zz");
        assert_eq!(percent_decode_uri_component("100%25"), "100%");
    }

    #[test]
    fn remote_display_name_handles_tokens_base64_and_fallback() {
        // Opaque token/hash path segments fall back to "Remote Media".
        assert_eq!(
            display_name_from_url(
                "https://cdn.example.com/v2/MTc5NzQ0MTkxOTpkODdlVXc4QUdudmRMRURoV2VMVjFGdms4ZnAtazdTSF3VVVNGRzZ"
            ),
            "Remote Media"
        );
        assert_eq!(
            display_name_from_url("https://cdn.example.com/stream/master.m3u8"),
            "Remote Media"
        );
        // Base64-encoded embedded path yields the filename cleanly.
        assert_eq!(
            display_name_from_url(
                "https://cdn.example.com/MTc5NDk5L2VjaG8xMS9raURuYXAuR0FNRS5TMDFFMDYubWt2"
            ),
            "kiDnap.GAME.S01E06.mkv"
        );
        // Query title overrides generic path segments.
        assert_eq!(
            display_name_from_url("https://cdn.example.com/watch?title=Spirited%20Away"),
            "Spirited Away"
        );
        assert_eq!(
            parse_content_disposition(
                r#"attachment; filename="Movie.mkv"; filename*=UTF-8''Spirited%20Away%20(2001).mkv"#
            ).as_deref(),
            Some("Spirited Away (2001).mkv")
        );
        assert_eq!(clean_title_from_filename("Spirited Away (2001).mkv"), "Spirited Away (2001)");
        // Regex cleaner formats remote series & movie filenames just like Valor Devs.
        assert_eq!(
            clean_remote_media_title("kiDnap.GAME.S01E08.VIU.x264.1080p[MkvDrama.net].mkv"),
            "kiDnap GAME · S01E08"
        );
        assert_eq!(
            clean_remote_media_title("By.Any.Means.2026.1080p.WEB-DL.H264[TGx].mp4"),
            "By Any Means (2026)"
        );
        assert_eq!(
            clean_remote_media_title("DDLBase.com Only the River Flows"),
            "Only the River Flows"
        );
        assert_eq!(
            clean_remote_media_title("www.DDLBase.com - Only.the.River.Flows.2023.1080p.mkv"),
            "Only the River Flows (2023)"
        );
        assert_eq!(
            clean_remote_media_title("1TamilMV.org - Movie.2026.720p.WEB-DL.mkv"),
            "Movie (2026)"
        );
        assert_eq!(clean_remote_media_title("Mr. Robot"), "Mr Robot");
        assert_eq!(clean_remote_media_title("Remote Media"), "Remote Media");
    }

    #[test]
    fn remote_stream_urls_bypass_local_is_file_check() {
        assert!(is_remote_stream_path(Path::new("http://192.168.31.10:9472/api/valor/stream/abc?st=123")));
        assert!(is_remote_stream_path(Path::new("https://plex.example.com:32400/library/parts/1/file.mkv")));
        assert!(is_remote_stream_path(Path::new("rtsp://10.0.0.5:554/stream")));
        assert!(!is_remote_stream_path(Path::new(r"F:\Movies\Heat.mkv")));
    }

    #[test]
    fn auto_ladder_steps_one_up_and_any_down() {
        assert_eq!(auto_height_for_bw(0, 1080), 360);
        assert_eq!(auto_height_for_bw(1400, 1080), 360);
        assert_eq!(auto_height_for_bw(1401, 1080), 480);
        assert_eq!(auto_height_for_bw(3001, 1080), 720);
        assert_eq!(auto_height_for_bw(8001, 1080), 1080);
        assert_eq!(auto_height_for_bw(99_000, 720), 720);
        assert_eq!(auto_next_height(360, 99_000, 1080), 480);
        assert_eq!(auto_next_height(1080, 900, 1080), 360);
        assert_eq!(auto_next_height(720, 5000, 1080), 720);
        assert_eq!(auto_next_height(0, 5000, 1080), 720);
        assert_eq!(quality_token_of("http://h/api/valor/stream/x?quality=auto&t=3").as_deref(), Some("auto"));
        let u = valor_stream_url_with_bw("http://h/api/valor/stream/x?st=tok", 12.0, Some("auto"), 5000);
        assert!(u.contains("quality=auto"), "{u}");
        assert!(u.contains("bw_kbps=5000"), "{u}");
        assert!(u.contains("st=tok"), "{u}");
        let u2 = valor_stream_url_with_bw("http://h/api/valor/stream/x", 0.0, Some("720p"), 5000);
        assert!(!u2.contains("bw_kbps"), "{u2}");
    }

    #[test]
    fn auto_survives_seek_and_native_transition() {
        let url = "http://h/api/valor/stream/a?src_h=1080&limit_h=1080&quality=auto&st=x";
        let lower = super::with_auto_rung(url, 480);
        let seek = valor_stream_url_with_bw(&lower, 91.0, Some("auto"), 20000);
        assert!(super::valor_server_started(&seek));
        let native = super::with_auto_rung(&seek, 1080);
        assert!(!super::valor_server_started(&native));
        assert_eq!(quality_token_of(&native).as_deref(), Some("auto"));
        assert_eq!(native.matches("rung=").count(), 1);
        assert!(native.contains("st=x"));
        assert!(!super::valor_server_started(&lower.replace("limit_h=1080", "limit_h=0")));
        assert!(!valor_stream_url_with_bw(&lower, 0.0, Some("720p"), 0).contains("rung="));
    }

    #[test]
    fn network_rebase_matches_the_exact_peer_and_preserves_playback_params() {
        let old = "http://192.168.1.7:9000";
        let new = "http://192.168.1.10:9000";
        let tail = "/api/valor/stream/clip?quality=auto&rung=480&t=15&aid=1";
        let from = |s: &str| super::rebase_valor_path(std::path::Path::new(s), old, new);
        assert_eq!(from(&format!("{old}{tail}")), Some(std::path::PathBuf::from(format!("{new}{tail}"))));
        assert_eq!(from(&format!("{old}1{tail}")), None);
        assert_eq!(from(&format!("{old}/movie.mkv")), None);
    }

    #[test]
    fn raw_13_is_friendly_and_retryable() {
        // -13 == MPV_ERROR_LOADING_FAILED: the "raw 13" users saw.
        let msg = friendly_load_error(-13, "");
        assert!(!msg.contains("13"), "raw code leaked into message: {msg}");
        assert!(!msg.contains("-13"));
        assert!(msg.contains("could not be loaded"));
        assert!(is_retryable_load_error(-13));
        // EndFile ERROR reason (4) must land on the loading-failed text.
        assert_eq!(mpv_error_from_end_file(4), -13);
        assert!(friendly_load_error(mpv_error_from_end_file(4), "")
            .contains("could not be loaded"));
    }

    #[test]
    fn restart_urls_carry_track_params_and_drop_stale_ones() {
        use super::{stream_track_index_of, stream_track_params, valor_stream_url_with};
        // Rebuilds drop previous aid/sid so a stale pick can never ride
        // along after the user switched tracks.
        let rebuilt = valor_stream_url_with(
            "http://h/api/valor/stream/x?st=tok&aid=1&sid=2&quality=720p&t=9",
            42.0,
            Some("480p"),
        );
        assert!(!rebuilt.contains("aid="), "{rebuilt}");
        assert!(!rebuilt.contains("sid="), "{rebuilt}");
        assert!(rebuilt.contains("quality=480p"), "{rebuilt}");
        assert!(rebuilt.contains("st=tok"), "{rebuilt}");
        // The suffix every restart path appends carries both kinds.
        let suffix = stream_track_params(2, Some(1));
        assert_eq!(suffix, "&aid=2&sid=1");
        let with_tracks = format!("{rebuilt}{suffix}");
        assert_eq!(stream_track_index_of(&with_tracks, "aid"), Some(2));
        assert_eq!(stream_track_index_of(&with_tracks, "sid"), Some(1));
        assert_eq!(stream_track_index_of(&with_tracks, "AID"), Some(2));
        assert_eq!(stream_track_index_of("http://h/x", "aid"), None);
        // Subs-off restarts carry audio only.
        assert_eq!(stream_track_params(0, None), "&aid=0");
    }

    #[test]
    fn network_source_detection_matches_stream_paths() {
        use crate::is_network_source;
        use std::path::Path;
        assert!(is_network_source(Path::new(
            "http://192.168.1.5:9472/api/valor/stream/abc?st=1"
        )));
        assert!(is_network_source(Path::new("https://example.com/movie.mkv")));
        assert!(is_network_source(Path::new("rtsp://10.0.0.5:554/stream")));
        assert!(!is_network_source(Path::new(r"F:\Movies\Heat.mkv")));
        assert!(!is_network_source(Path::new("C:/Movies/Heat.mkv")));
        assert!(!is_network_source(Path::new("")));
    }

    #[test]
    fn manual_switch_preserves_state_and_recovers_failed_rendition() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        core.mpv = None;
        let old = "http://peer/api/valor/stream/a?src_h=1080&quality=original";
        core.active_path = Some(old.into());
        core.user_audio_track_id = Some(2);
        core.user_sub_track_id = Some(3);
        {
            let mut s = core.snapshot.write();
            s.state = PlaybackState::Paused;
            s.speed = 1.5;
            s.position_secs = 19.25;
        }
        core.seek_restart_in_flight = Instant::now() - std::time::Duration::from_secs(1);
        core.request_switch(old.replace("original", "480p").into(), SwitchMode::Manual);
        assert_eq!(core.remote.restore, Some((true, 1.5)));
        assert_eq!(core.snapshot.read().active_quality, "480p");
        let url = core
            .active_path
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        for p in ["aid=1", "sid=2", "t=19.25"] {
            assert!(url.contains(p));
        }
        core.seek_restart_in_flight = Instant::now() - std::time::Duration::from_secs(1);
        core.handle_load_failure(-13, "decoder failed");
        assert_eq!(core.snapshot.read().active_quality, "original");
        assert_eq!(core.pending_seek_secs, 19.25);
        assert!(core.remote.fallback.is_none());
        assert!(player.events().try_iter().any(|e| matches!(e, PlayerEvent::Toast(_))));
    }

    #[test]
    fn back_stops_decoder_after_ui_snapshot_is_cleared() {
        use super::*;
        let player = PlayerService::spawn(None);
        let mut core = player.core.lock();
        core.token = 7;
        core.active_path = Some("peer.mp4".into());
        core.handle_command(PlayerCommand::Stop { token: 6 }).unwrap();
        assert!(core.active_path.is_some());
        core.handle_command(PlayerCommand::Stop { token: 7 }).unwrap();
        assert!(core.active_path.is_none());
        assert_eq!(display_name_from_url("http://peer/api/valor/stream/abc?st=x"), "Shared video");
    }

    #[test]
    fn format_errors_are_not_auto_retried() {
        assert!(!is_retryable_load_error(-17));
        assert!(!friendly_load_error(-17, "").contains("13"));
        assert!(friendly_load_error(-17, "").contains("format"));
    }
}

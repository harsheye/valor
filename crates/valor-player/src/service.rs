
use crate::{
    queue::{PlaybackQueue, QueueItem},
    PlaybackState, PlayerAudioDevice, PlayerCommand, PlayerEvent, PlayerQueueEntry,
    PlayerSnapshot, SharedSnapshot,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use libmpv2::{events::Event, Format, Mpv};
use libmpv2_sys as mpv_sys;
use parking_lot::{Mutex, RwLock};
use std::{
    ffi::{c_void, CString},
    path::PathBuf,
    ptr::NonNull,
    sync::{Arc, Condvar, Mutex as StdMutex, OnceLock},
    time::Instant,
};

#[derive(Clone, Copy)]
enum PendingSeekTarget {
    Absolute { seconds: f64, exact: bool },
    #[allow(dead_code)]
    Relative { seconds: f64 },
    /// A clicky skip (button / skip-intro / arrow key) rather than a scrub:
    /// runs through the pause→seek→cache→resume transition.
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
    pending: Option<(u64, PendingSeekTarget)>,
    shutdown: bool,
}

pub struct PlayerService {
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

struct PlayerCore {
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
    /// Newest seek target dropped by the 350ms restart gate; the pump
    /// tail restarts at it once the gate opens.
    pending_restart_secs: Option<f64>,
    last_snapshot: Instant,
    last_tracks: Instant,
    last_picture: (i32, i32, i32, i32, i32, i32, bool, i32),
    dovi_filter_applied: bool,
    preferred_audio_lang: String,
    preferred_sub_lang: String,
    subtitles_enabled: bool,
    preferred_audio_device: String,
    last_audio_devices: Instant,
    auto_sub_resolved_path: Option<PathBuf>,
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
    /// Live ABR state (Valor Share Auto quality): EWMA of mpv
    /// `cache-speed` (bytes/sec), the height currently being delivered,
    /// and the last instant an Auto switch was committed (cooldown so
    /// a jittery LAN link does not thrash transcode sessions).
    bw_ewma_kbps: f64,
    auto_current_height: u32,
    auto_last_switch: Instant,
    /// Source height hint for the ladder (from snapshot video height,
    /// refreshed in pump). 0 = unknown yet.
    auto_src_height: u32,
    /// Netflix-style skip transition (see `SkipTransition`). `None` when
    /// the player is not skipping.
    skip: Option<SkipTransition>,
}

/// A user skip in flight: what Netflix does invisibly in its player we do
/// explicitly around mpv. The order of operations is the whole point:
///
/// 1. **Pause** the media where it is (the old frame stays on screen while
///    the UI fades to black),
/// 2. **Seek** the pipeline to the target,
/// 3. **Cache** it: mpv demuxes/decodes around the target while paused; the
///    seek is complete only once it is no longer `seeking` and
///    `paused-for-cache` has cleared (i.e. the target is decodable now),
/// 4. **Resume** playback, and only then does the UI fade the black out.
///
/// Because the target is already cached before the first frame after the
/// seek is shown, the jump feels instant instead of showing a stutter.
struct SkipTransition {
    token: u64,
    target_secs: f64,
    exact: bool,
    /// When the pipeline was told to seek (post pause settle).
    seek_issued_at: Option<Instant>,
    /// When the whole transition started (fade budget / safety).
    started_at: Instant,
    /// True once the target was committed and playback resumed.
    done: bool,
}

impl SkipTransition {
    fn new(token: u64, target_secs: f64, exact: bool) -> Self {
        Self {
            token,
            target_secs: target_secs.max(0.0),
            exact,
            seek_issued_at: None,
            started_at: Instant::now(),
            done: false,
        }
    }
}

/// How long the media stays paused before the seek is issued. Netflix
/// seeks under the fade; 60 ms is long enough for the pause to land in
/// mpv (so the old frame is not torn mid-seek) and short enough that a
/// user with the fade disabled barely notices.
const SKIP_PAUSE_SETTLE: std::time::Duration = std::time::Duration::from_millis(60);
/// Hard ceiling for the "cache the target" phase: a dead stream must not
/// leave the player black forever; the normal retry/watchdog paths take
/// over after this.
const SKIP_CACHE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);

unsafe impl Send for PlayerCore {}

impl PlayerService {
    pub fn spawn(_repaint: Option<Sender<()>>) -> Self {
        let (event_tx, events) = unbounded();
        let snapshot = Arc::new(RwLock::new(PlayerSnapshot::default()));
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("volume-max", crate::MAX_VOLUME as i64)?;
            init.set_option("vo", "libmpv")?;
            init.set_option("terminal", false)?;
            init.set_option("keep-open", "yes")?;
            let _ = init.set_option("hwdec", "auto-safe");
            let _ = init.set_option("hwdec-codecs", "all");
            let _ = init.set_option("vd-lavc-film-grain", "yes");
            let _ = init.set_option("vd-lavc-dr", "yes");
            let _ = init.set_option("fbo-format", "rgba16f");
            // One cache profile (applied again per-load in load_path for
            // remote vs local). Init assumes the REMOTE profile; local
            // files get the smaller window in load_path.
            let _ = init.set_option("demuxer-max-bytes", "300MiB");
            let _ = init.set_option("demuxer-max-back-bytes", "100MiB");
            let _ = init.set_option("scale", "spline36");
            let _ = init.set_option("dscale", "mitchell");
            let _ = init.set_option("scale-antiring", 0.7_f64);
            let _ = init.set_option("cscale-antiring", 0.7_f64);
            let _ = init.set_option("deband", "yes");
            let _ = init.set_option("dither-depth", "auto");
            let _ = init.set_option("dither", "fruit");
            let _ = init.set_option("tone-mapping", "bt.2446a");
            let _ = init.set_option("hdr-compute-peak", "yes");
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
            let _ = init.set_option("embeddedfonts", "yes");
            let _ = init.set_option("sub-font-provider", "auto");
            let _ = init.set_option("sub-ass-force-margins", "yes");
            let _ = init.set_option("sub-use-margins", "yes");
            let _ = init.set_option("sub-margin-y", 106_i64);
            let _ = init.set_option("sub-pos", 100_i64);
            let _ = init.set_option("stop-screensaver", "yes");
            let _ = init.set_option("video-sync", "audio");
            let _ = init.set_option("cache", "yes");
            let _ = init.set_option("cache-secs", 120.0_f64);
            let _ = init.set_option("cache-pause", "yes");
            let _ = init.set_option("cache-pause-initial", "yes");
            let _ = init.set_option("cache-pause-wait", 8.0_f64);
            let _ = init.set_option("cache-on-disk", "yes");
            let _ = init.set_option("demuxer-readahead-secs", 30.0_f64);
            // Cold Valor Share transcodes can take several seconds before
            // the first byte arrives (ffmpeg startup + first segment).
            // 20s aborted those opens with mpv error -13
            // (MPV_ERROR_LOADING_FAILED) — "raw 13". 60s covers cold starts
            // while still failing genuinely dead servers in good time.
            let _ = init.set_option("network-timeout", 60.0_f64);
            let _ = init.set_option("demuxer-seekable-cache", "yes");
            let _ = init.set_option("audio-buffer", 0.2_f64);
            let _ = init.set_option("hr-seek", "no");
            let _ = init.set_option("hr-seek-framedrop", "yes");
            Ok(())
        });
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
        let core = PlayerCore {
            mpv,
            render_context: None,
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
            last_picture: (0, 0, 0, 0, 0, 0, true, 0),
            dovi_filter_applied: false,
            preferred_audio_lang: "eng".to_string(),
            preferred_sub_lang: "eng".to_string(),
            subtitles_enabled: true,
            preferred_audio_device: "auto".to_string(),
            last_audio_devices: Instant::now(),
            auto_sub_resolved_path: None,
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
            bw_ewma_kbps: 0.0,
            auto_current_height: 0,
            auto_last_switch: Instant::now() - std::time::Duration::from_secs(60),
            auto_src_height: 0,
            skip: None,
        };
        let core = Arc::new(Mutex::new(core));
        let seek_slot = Arc::new((StdMutex::new(SeekCoalesceSlot::default()), Condvar::new()));
        let worker_core = Arc::clone(&core);
        let worker_slot = Arc::clone(&seek_slot);
        let _ = std::thread::Builder::new()
            .name("valor-seek-coalescer".into())
            .spawn(move || {
                loop {
                    let next = {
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
                        // Debounce scrub bursts: wait briefly for a newer
                        // target to replace this one so a random-click
                        // drag fires one restart, not one per pixel.
                        // The target is taken before sleeping: once it is
                        // out of the slot, a newer seek can fill it again
                        // and wake us, while an idle player never blocks
                        // the dispatch below (the old loop kept waiting
                        // forever because `pending` was only cleared by
                        // the take() it never reached).
                        let mut target = guard.pending.take();
                        loop {
                            match cv.wait_timeout(guard, std::time::Duration::from_millis(90)) {
                                Ok((g, _)) => {
                                    guard = g;
                                    if guard.shutdown {
                                        target = None;
                                        break;
                                    }
                                    if let Some(newer) = guard.pending.take() {
                                        target = Some(newer);
                                    } else {
                                        break;
                                    }
                                }
                                Err(_) => {
                                    // Poisoned lock: the guard is dropped
                                    // with the loop; dispatch what we have.
                                    break;
                                }
                            }
                        }
                        target
                    };
                    if let Some((token, target)) = next {
                        let cmd = match target {
                            PendingSeekTarget::Absolute { seconds, exact } => {
                                PlayerCommand::Seek { token, seconds, exact }
                            }
                            PendingSeekTarget::Relative { seconds } => {
                                PlayerCommand::SeekRel { token, seconds }
                            }
                            PendingSeekTarget::SkipAbsolute { seconds, exact } => {
                                PlayerCommand::Skip { token, seconds, exact }
                            }
                        };
                        let _ = worker_core.lock().handle_command(cmd);
                    }
                }
            });
        Self {
            core,
            events,
            snapshot,
            seek_slot,
            seek_guard,
        }
    }

    pub fn send(&self, command: PlayerCommand) -> Result<(), String> {
        match command {
            PlayerCommand::Open {
                paths,
                start_index,
                start_position_secs,
                origin,
                server_started,
            } => {
                if let Some(path) = paths.get(start_index).cloned() {
                    let title = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut snap = self.snapshot.write();
                    snap.state = PlaybackState::Loading;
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
                        let _ = core.lock().handle_command(PlayerCommand::Open {
                            paths,
                            start_index,
                            start_position_secs,
                            origin,
                            server_started,
                        });
                    })
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            PlayerCommand::Seek { token, seconds, exact } => {
                let target = {
                    let mut snap = self.snapshot.write();
                    if snap.token == token {
                        let dur = snap.duration_secs.max(0.0);
                        let clamped = seconds.max(0.0);
                        let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
                        snap.position_secs = target;
                        target
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.pending = Some((token, PendingSeekTarget::Absolute { seconds: target, exact }));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::SeekRel { token, seconds } => {
                let target = {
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
                        snap.position_secs = target;
                        target
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.pending = Some((token, PendingSeekTarget::Absolute { seconds: target, exact: false }));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::Skip { token, seconds, exact } => {
                let target = {
                    let mut snap = self.snapshot.write();
                    if snap.token == token {
                        let dur = snap.duration_secs.max(0.0);
                        let clamped = seconds.max(0.0);
                        let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
                        snap.position_secs = target;
                        // The UI holds the target position and shows the
                        // transition (black fade) until the core clears it
                        // after the target is cached and playback resumes.
                        snap.seek_in_progress = true;
                        target
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.pending = Some((token, PendingSeekTarget::SkipAbsolute { seconds: target, exact }));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::SkipRel { token, seconds } => {
                let target = {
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
                        snap.position_secs = target;
                        snap.seek_in_progress = true;
                        target
                    } else {
                        return Ok(());
                    }
                };
                *self.seek_guard.lock() = Some((token, target, Instant::now()));
                let (lock, cv) = &*self.seek_slot;
                if let Ok(mut guard) = lock.lock() {
                    guard.pending = Some((token, PendingSeekTarget::SkipAbsolute { seconds: target, exact: false }));
                    cv.notify_one();
                }
                Ok(())
            }
            PlayerCommand::Stop { .. } | PlayerCommand::Shutdown => {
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
                self.core.lock().handle_command(command)
            }
            other => self.core.lock().handle_command(other),
        }
    }

    pub fn pump(&self) {
        self.core.lock().pump();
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
                snap.audio_devices = devs.clone();
            }
            snap.audio_device = cur.clone();
            return (snap.audio_devices.clone(), cur);
        }
        let snap = core.snapshot.read();
        (snap.audio_devices.clone(), snap.audio_device.clone())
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
    pub fn render_frame(&self, fbo: i32, width: i32, height: i32) -> Result<(), String> {
        if width <= 0 || height <= 0 {
            return Ok(());
        }
        self.core.lock().render_frame(fbo, width, height)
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
                let _ = self.ensure_render_context();
                let queue_items = paths
                    .into_iter()
                    .enumerate()
                    .map(|(index, path)| {
                        let title = if is_remote_stream_path(&path) {
                            display_name_from_url(&path.to_string_lossy())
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
                self.queue.replace(queue_items, start_index);
                if !is_remote_stream_path(&path) && !path.is_file() {
                    self.active_path = Some(path.clone());
                    self.retry_count = 0;
                    self.retry_path = None;
                    self.next_retry_at = None;
                    let title = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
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
                    self.start_offset_secs = if server_started { start_position_secs.max(0.0) } else { 0.0 };
                    self.server_started_stream = server_started;
                    self.bw_ewma_kbps = 0.0;
                    self.auto_current_height = 0;
                    self.auto_src_height = 0;
                    self.auto_last_switch = Instant::now();
                    // Original/direct streams ignore `t` server-side, so the
                    // client must apply the resume seek after FileLoaded;
                    // transcoded sessions start at the offset themselves.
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
                        snapshot,
                        event_tx,
                        ..
                    } = self;
                    let load_result = match mpv.as_mut() {
                        Some(mpv) => load_path(
                            mpv,
                            active_path,
                            snapshot,
                            event_tx,
                            self.token,
                            path.clone(),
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
                        self.active_path = Some(path.clone());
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
                self.snapshot.write().state = PlaybackState::Playing;
                let _ = self.event_tx.send(PlayerEvent::StateChanged {
                    token,
                    state: PlaybackState::Playing,
                });
            }
            PlayerCommand::Pause { token } if token == active_token => {
                let mpv = self.mpv()?;
                mpv.set_property("pause", true).map_err(|e| e.to_string())?;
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
                self.snapshot.write().state = new_state;
                let _ = self.event_tx.send(PlayerEvent::StateChanged {
                    token,
                    state: new_state,
                });
            }
            PlayerCommand::Stop { token } if token == active_token => {
                self.mpv()?
                    .command("stop", &[])
                    .map_err(|e| e.to_string())?;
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
                    self.restart_at_media_time(seconds.max(0.0));
                    return Ok(());
                }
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
                    self.restart_at_media_time((cur + seconds).max(0.0));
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
                self.begin_skip((cur + seconds).max(0.0), false);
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
                let v = volume.clamp(0.0, crate::MAX_VOLUME);
                self.mpv()?
                    .set_property("volume", v)
                    .map_err(|e| e.to_string())?;
                self.snapshot.write().volume = v;
            }
            PlayerCommand::SetMute { token, muted } if token == active_token => {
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
                // Server-transcoded (HLS) streams only carry the tracks the
                // server muxed: switching audio mid-playback must restart
                // the session with the new aid (server-side -ss at the
                // playhead) or nothing changes. Subtitle switches are
                // client-side (renditions are already in the playlist).
                if property == "aid" && self.server_started_stream {
                    let pos = self.snapshot.read().position_secs.max(0.0);
                    if let Some(cur) = self.active_path.clone() {
                        let url = cur.to_string_lossy().to_string();
                        if url.contains("/api/valor/stream/") {
                            let q = quality_token_of(&url);
                            let base = url.split('?').next().unwrap_or(&url).to_string();
                            let mut new_url = valor_stream_url_with_bw(
                                &base,
                                pos,
                                q.as_deref(),
                                if q.as_deref() == Some("auto") {
                                    self.bw_ewma_kbps.round() as u32
                                } else {
                                    0
                                },
                            );
                            new_url.push_str(&stream_track_params(
                                id.max(0) as usize,
                                self.user_sub_track_id.map(|sid| sid.max(0) as usize),
                            ));
                            self.start_offset_secs = pos;
                            self.pending_seek_secs = 0.0;
                            self.retry_resume_secs = pos;
                            self.active_path = Some(std::path::PathBuf::from(new_url.clone()));
                            {
                                let mut snap = self.snapshot.write();
                                snap.state = PlaybackState::Buffering;
                                snap.position_secs = pos;
                                snap.start_offset_secs = pos;
                                snap.server_started_stream = true;
                            }
                            let _ = self.event_tx.send(PlayerEvent::StateChanged {
                                token: self.token,
                                state: PlaybackState::Buffering,
                            });
                            self.load_started_at = Instant::now();
                            self.ever_loaded = false;
                            let mpv2 = self.mpv()?;
                            let _ = mpv2.command("loadfile", &[&new_url, "replace"]);
                            let _ = mpv2.set_property("pause", false);
                            return Ok(());
                        }
                    }
                }
                let mpv = self.mpv()?;
                if property == "sid" {
                    let _ = mpv.set_property("sub-visibility", true);
                }
                let _ = mpv
                    .set_property(property, id as i64)
                    .or_else(|_| mpv.set_property(property, id.to_string()));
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
            PlayerCommand::LoadSubtitle { token, path } if token == active_token => self
                .mpv()?
                .command("sub-add", &[&path.to_string_lossy(), "select"])
                .map_err(|e| e.to_string())?,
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
                        let _ = mpv.set_property("deband", if next.6 { "yes" } else { "no" });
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
                    .map(|(_, chain)| chain)
                    .unwrap_or_default();
                self.mpv()?
                    .command("af", &["set", &chain])
                    .map_err(|e| e.to_string())?;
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
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("sub-scale", scale.clamp(0.4, 2.5));
                    let _ = mpv.set_property("sub-pos", pos.clamp(0, 100));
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
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.command("af", &["remove", "@eq"]);
                    const FREQS: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
                    let parts: Vec<String> = FREQS
                        .iter()
                        .zip(bands_db.iter())
                        .filter(|(_, g)| g.abs() > 0.1)
                        .map(|(f, g)| format!("equalizer=f={f}:t=q:w=1.4:g={:.1}", g.clamp(-12.0, 12.0)))
                        .collect();
                    if !parts.is_empty() {
                        let chain = format!("@eq:lavfi=[{}]", parts.join(","));
                        let _ = mpv.command("af", &["add", &chain]);
                    }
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
                        "16:9" => Some(16.0_f64 / 9.0),
                        "21:9" => Some(21.0_f64 / 9.0),
                        "2.39:1" => Some(2.39_f64),
                        "4:3" => Some(4.0_f64 / 3.0),
                        "1:1" => Some(1.0_f64),
                        _ => None,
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
                        _ => "auto-safe",
                    };
                    let _ = mpv.set_property("audio-channels", ch);
                }
            }
            PlayerCommand::SetKeepAspect { token, keep } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("keepaspect", if keep { "yes" } else { "no" });
                }
            }
            PlayerCommand::SetSubMarginY { token, margin_y } if token == active_token => {
                if let Ok(mpv) = self.mpv() {
                    let _ = mpv.set_property("sub-margin-y", margin_y.clamp(0, 300));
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
                        display_name_from_url(&path.to_string_lossy())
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
                self.retry_now();
            }
            PlayerCommand::Retry { .. } => {}
            PlayerCommand::Shutdown => {}
        }
        if queue_changed {
            self.publish_queue();
        }
        Ok(())
    }

    /// Netflix-style skip, phase 1: commit the target and pause the media.
    /// The seek itself is issued ~60 ms later from `advance_skip` so the
    /// pause has landed in mpv (the old frame stays up while the UI fades
    /// to black) and the seek is not torn mid-flight. A second skip while
    /// one is in flight simply retargets: the transition keeps running on
    /// its original fade budget and the newest target wins.
    fn begin_skip(&mut self, target_secs: f64, exact: bool) {
        let target = {
            let mut snap = self.snapshot.write();
            let dur = snap.duration_secs.max(0.0);
            let clamped = target_secs.max(0.0);
            let target = if dur > 0.0 { clamped.min(dur) } else { clamped };
            snap.position_secs = target;
            snap.seek_in_progress = true;
            target
        };
        if let Some(skip) = self.skip.as_mut() {
            skip.target_secs = target;
            skip.exact = exact;
            skip.done = false;
            if skip.seek_issued_at.is_some() {
                // Already seeking for a previous target: re-issue now so
                // the newest target is the one that gets cached.
                skip.seek_issued_at = Some(Instant::now());
                self.issue_skip_seek(target, exact);
            }
            return;
        }
        self.skip = Some(SkipTransition::new(self.token, target, exact));
        if let Ok(mpv) = self.mpv() {
            let _ = mpv.set_property("pause", true);
        }
    }

    /// Netflix-style skip, phases 2-4, called from the pump every frame:
    /// issue the seek once the pause settled, then wait for the target to be
    /// cached (seek complete + cache buffer healthy) before resuming.
    fn advance_skip(&mut self) {
        let Some(skip) = self.skip.as_ref() else {
            return;
        };
        let token = skip.token;
        if token != self.token {
            self.skip = None;
            self.snapshot.write().seek_in_progress = false;
            return;
        }
        let target = skip.target_secs;
        let exact = skip.exact;
        let started = skip.started_at;
        let seek_at = skip.seek_issued_at;

        // Phase 2: pause → seek.
        if seek_at.is_none() {
            if started.elapsed() >= SKIP_PAUSE_SETTLE {
                if self.server_started_stream {
                    // Transcoded stream: a seek is a server restart at the
                    // target; it already caches server-side before the first
                    // frame, so it runs its own buffering state.
                    self.skip = None;
                    self.snapshot.write().seek_in_progress = false;
                    self.restart_at_media_time(target);
                    return;
                }
                if let Some(skip) = self.skip.as_mut() {
                    skip.seek_issued_at = Some(Instant::now());
                }
                self.issue_skip_seek(target, exact);
            }
            return;
        }

        // Phase 3: cache the target. mpv reports a seek as done once the
        // demuxer is positioned; `paused-for-cache` then tells whether the
        // decoder still lacks data. Resuming only when both are clear is
        // what makes the jump feel instant: the first frame after the fade
        // is already there.
        let (seeking, cache_paused) = match self.mpv() {
            Ok(mpv) => (
                mpv.get_property::<bool>("seeking").unwrap_or(false),
                mpv.get_property::<bool>("paused-for-cache").unwrap_or(false),
            ),
            Err(_) => (false, false),
        };
        let ready = !seeking && !cache_paused;
        let timed_out = started.elapsed() >= SKIP_CACHE_TIMEOUT;
        if ready || timed_out {
            // Phase 4: resume. The UI lifts the black fade when it sees
            // seek_in_progress clear (or the state return to Playing).
            if let Ok(mpv) = self.mpv() {
                let _ = mpv.set_property("pause", false);
            }
            self.skip = None;
            let mut snap = self.snapshot.write();
            snap.seek_in_progress = false;
            snap.state = PlaybackState::Playing;
            let _ = self.event_tx.send(PlayerEvent::StateChanged {
                token,
                state: PlaybackState::Playing,
            });
            let _ = self.event_tx.send(PlayerEvent::Position {
                token,
                position_secs: snap.position_secs,
                duration_secs: snap.duration_secs,
            });
        }
    }

    fn issue_skip_seek(&mut self, target: f64, exact: bool) {
        if let Ok(mpv) = self.mpv() {
            let _ = mpv.command(
                "seek",
                &[
                    &target.to_string(),
                    if exact { "absolute+exact" } else { "absolute+keyframes" },
                ],
            );
        }
    }

    /// Seek on an unseekable server-transcoded stream = reopen the URL
    /// at the target media time. The server answers with ffmpeg `-ss`
    /// before input (instant start); mpv must not seek afterwards.
    /// Debounced: rapid scrubbing coalesces to the last target.
    fn restart_at_media_time(&mut self, target_secs: f64) {
        if self.seek_restart_in_flight.elapsed() < std::time::Duration::from_millis(350) {
            // Record the newest target: snapshot shows it immediately and
            // the pump tail re-fires restart once the 350ms gate opens,
            // so the burst's final target always wins (previously dropped).
            self.snapshot.write().position_secs = target_secs;
            self.pending_restart_secs = Some(target_secs.max(0.0));
            return;
        }
        self.seek_restart_in_flight = Instant::now();
        self.pending_restart_secs = None;
        let Some(current) = self.active_path.clone() else { return };
        let url = current.to_string_lossy().to_string();
        let last_q = url
            .split("quality=")
            .nth(1)
            .map(|v| v.split('&').next().unwrap_or(""))
            .filter(|v| !v.is_empty())
            .map(|v| v.to_string());
        let q_for_url: Option<String> = match last_q.as_deref() {
            Some("auto") => {
                // Keep Auto semantics across a seek: send the live EWMA so
                // the server starts the rung we are actually sustaining.
                None
            }
            other => other.map(|v| v.to_string()),
        };
        let bw_hint = if last_q.as_deref() == Some("auto") {
            self.bw_ewma_kbps.round() as u32
        } else { 0 };
        let mut new_url = if last_q.as_deref() == Some("auto") {
            valor_stream_url_with_bw(&url, target_secs, Some("auto"), bw_hint)
        } else {
            valor_stream_url_with(&url, target_secs, q_for_url.as_deref())
        };
        // Same-item restarts must not silently reset the user's audio /
        // subtitle picks back to server defaults.
        let carry_audio = self
            .user_audio_track_id
            .map(|id| id.max(0) as usize)
            .or_else(|| stream_track_index_of(&url, "aid"));
        let carry_sub = if self.user_subs_off {
            None
        } else {
            self.user_sub_track_id
                .map(|id| id.max(0) as usize)
                .or_else(|| stream_track_index_of(&url, "sid"))
        };
        if let Some(aid) = carry_audio {
            new_url.push_str(&stream_track_params(aid, carry_sub));
        }
        self.start_offset_secs = target_secs;
        self.server_started_stream = true;
        self.pending_seek_secs = 0.0;
        {
            let mut snap = self.snapshot.write();
            snap.position_secs = target_secs;
            snap.start_offset_secs = target_secs;
            snap.server_started_stream = true;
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
            let _ = mpv.command("loadfile", &[&path.to_string_lossy(), "replace"]);
            let _ = mpv.set_property("pause", false);
        }
    }

    /// Reload the current path immediately (used by automatic retries and
    /// the manual Retry command). For server-started streams the resume
    /// media time is encoded back into the URL; for seekable streams the
    /// pending-seek restores the position after FileLoaded.
    fn retry_now(&mut self) {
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
            let last_q = url
                .split("quality=")
                .nth(1)
                .map(|v| v.split('&').next().unwrap_or(""))
                .filter(|v| !v.is_empty())
                .map(|v| v.to_string());
            let bw_hint = if last_q.as_deref() == Some("auto") {
                self.bw_ewma_kbps.round() as u32
            } else { 0 };
            let mut new_url = if last_q.as_deref() == Some("auto") {
                valor_stream_url_with_bw(&url, resume, Some("auto"), bw_hint)
            } else {
                valor_stream_url_with(&url, resume, last_q.as_deref())
            };
            let carry_audio = self
                .user_audio_track_id
                .map(|id| id.max(0) as usize)
                .or_else(|| stream_track_index_of(&url, "aid"));
            let carry_sub = if self.user_subs_off {
                None
            } else {
                self.user_sub_track_id
                    .map(|id| id.max(0) as usize)
                    .or_else(|| stream_track_index_of(&url, "sid"))
            };
            if let Some(aid) = carry_audio {
                new_url.push_str(&stream_track_params(aid, carry_sub));
            }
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
                let _ = mpv.command("loadfile", &[&path.to_string_lossy(), "replace"]);
                let _ = mpv.set_property("pause", false);
            }
        } else {
            self.pending_seek_secs = self.snapshot.read().position_secs.max(0.0);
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
            let PlayerCore {
                mpv,
                active_path,
                snapshot,
                event_tx,
                ..
            } = self;
            let _ = load_path(
                match mpv.as_mut() {
                    Some(m) => m,
                    None => return,
                },
                active_path,
                snapshot,
                event_tx,
                retry_token,
                current,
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

    /// Handle a failed load / failed restart (mpv EndFile with a non-EOF
    /// reason, or a loadfile command error). Schedules automatic retries
    /// with backoff for transient stream failures, then surfaces a
    /// friendly, recoverable error. Already-loaded playback that ends in
    /// an error mid-stream is treated as a failure too (the stream died).
    fn handle_load_failure(&mut self, mpv_code: i32, detail: &str) {
        let Some(path) = self.active_path.clone() else { return };
        // A retry is already scheduled: further EndFile(ERROR) events
        // for the dead load must not consume more of the budget or
        // reset the backoff timer (mpv can emit duplicates).
        if self.next_retry_at.is_some() {
            return;
        }
        let friendly = friendly_load_error(mpv_code, detail);
        let is_remote = is_remote_stream_path(&path);
        // Format/codec problems won't fix themselves; surface them at
        // once instead of burning retries (manual Retry still works).
        let retryable = is_retryable_load_error(mpv_code);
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
                snap.error_message = Some(friendly.clone());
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

    /// Netflix-style Auto quality: while a Valor Share stream requested
    /// with `quality=auto` is playing, watch the EWMA throughput and
    /// re-open at a concrete rung when the sustainable height changes
    /// (one rung up at a time, any distance down, 8s cooldown). Manual
    /// qualities and local files are never touched. Switching goes
    /// through `restart_at_media_time`, so position is preserved and
    /// the server starts the new transcode at the right media time.
    fn pump_auto_quality(&mut self) {
        let Some(current) = self.active_path.clone() else { return };
        let url = current.to_string_lossy().to_string();
        if quality_token_of(&url).as_deref() != Some("auto") {
            return;
        }
        let state = self.snapshot.read().state;
        if !matches!(state, PlaybackState::Playing | PlaybackState::Buffering) {
            return;
        }
        // Source height from the live video params (updated in pump).
        let src_h = {
            let snap = self.snapshot.read();
            snap.video_height.max(0) as u32
        };
        if src_h > 0 {
            self.auto_src_height = src_h;
        }
        let src = if self.auto_src_height > 0 { self.auto_src_height } else { 1080 };
        let bw = self.bw_ewma_kbps.round() as u32;
        if bw == 0 {
            return;
        }
        if self.auto_current_height == 0 {
            self.auto_current_height = auto_height_for_bw(bw, src);
            self.snapshot.write().auto_quality_height = self.auto_current_height;
            return;
        }
        if self.auto_last_switch.elapsed() < std::time::Duration::from_secs(8) {
            return;
        }
        let want = auto_next_height(self.auto_current_height, bw, src);
        if want == self.auto_current_height || want == 0 {
            return;
        }
        // Ignore micro-flaps: only cross rungs on a clear margin.
        let cur_kbps_needed = match self.auto_current_height {
            0..=360 => 1_400u32,
            361..=480 => 3_000,
            481..=720 => 8_000,
            _ => 16_000,
        };
        if want > self.auto_current_height && bw < cur_kbps_needed + 800 {
            return;
        }
        self.auto_current_height = want;
        self.auto_last_switch = Instant::now();
        let pos = self.snapshot.read().position_secs.max(0.0);
        let token = format!("{want}p");
        // Publish before restarting so the UI shows where Auto landed.
        {
            let mut snap = self.snapshot.write();
            snap.auto_quality_height = want;
            snap.active_quality = "auto".to_string();
        }
        let _ = self.event_tx.send(PlayerEvent::Toast(format!(
            "Auto quality → {token} ({bw} kbps)"
        )));
        // Concrete rung replaces `auto` in the URL from here on; Auto
        // re-arms only when the user picks it again (Netflix model:
        // the player, not the manifest, owns rendition switching).
        let mut new_url = valor_stream_url_with(&url, pos, Some(&token));
        let carry_audio = self
            .user_audio_track_id
            .map(|id| id.max(0) as usize)
            .or_else(|| stream_track_index_of(&url, "aid"));
        let carry_sub = if self.user_subs_off {
            None
        } else {
            self.user_sub_track_id
                .map(|id| id.max(0) as usize)
                .or_else(|| stream_track_index_of(&url, "sid"))
        };
        if let Some(aid) = carry_audio {
            new_url.push_str(&stream_track_params(aid, carry_sub));
        }
        self.active_path = Some(PathBuf::from(new_url));
        self.snapshot.write().active_quality = token;
        self.restart_at_media_time(pos);
    }

    fn pump_retries(&mut self) {
        if let Some(at) = self.next_retry_at {
            if Instant::now() >= at {
                self.retry_now();
            }
        }
    }

    fn play_queue_path(&mut self, path: Option<PathBuf>, token: u64) -> Result<(), String> {
        if let Some(path) = path {
            let _ = self.ensure_render_context();
            self.pending_seek_secs = 0.0;
            self.start_offset_secs = 0.0;
            self.server_started_stream = false;
            self.user_audio_track_id = None;
            self.user_sub_track_id = None;
            self.user_subs_off = false;
            self.auto_sub_resolved_path = None;
            self.load_started_at = Instant::now();
            self.ever_loaded = false;
            self.retry_count = 0;
            self.retry_path = None;
            self.next_retry_at = None;
            self.bw_ewma_kbps = 0.0;
            self.auto_current_height = 0;
            self.auto_src_height = 0;
            self.auto_last_switch = Instant::now();
            let audio_lang = self.preferred_audio_lang.clone();
            let sub_lang = self.preferred_sub_lang.clone();
            let subs_on = self.subtitles_enabled;
            let audio_dev = self.preferred_audio_device.clone();
            let PlayerCore {
                mpv,
                active_path,
                snapshot,
                event_tx,
                ..
            } = self;
            load_path(
                mpv.as_mut()
                    .ok_or_else(|| "libmpv is unavailable".to_owned())?,
                active_path,
                snapshot,
                event_tx,
                token,
                path,
                &audio_lang,
                &sub_lang,
                subs_on,
                &audio_dev,
            )?;
        } else {
            *self.snapshot.write() = PlayerSnapshot {
                state: PlaybackState::Finished,
                token,
                ..PlayerSnapshot::default()
            };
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
        // Detailed mpv error code for the most recent EndFile(ERROR,..),
        // filled from the raw event struct in `handle_load_failure`
        // paths via `mpv_error_from_end_file` fallback when the typed
        // event only carries the reason. Kept as a slot so a future
        // raw-event reader can populate it without touching call sites.
        let mut last_end_file_error: Option<i32> = None;
        let _ = &mut last_end_file_error;
        loop {
            let event = match self.mpv.as_mut().and_then(|mpv| mpv.wait_event(0.0)) {
                Some(Ok(event)) => event,
                Some(Err(error)) => {
                    let _ = self.event_tx.send(PlayerEvent::Fatal(error.to_string()));
                    break;
                }
                None => break,
            };
            match event {
                Event::FileLoaded => {
                    self.ever_loaded = true;
                    self.retry_count = 0;
                    self.retry_path = None;
                    self.next_retry_at = None;
                    // A (re)load supersedes any skip transition: the new
                    // file/URL already starts at the requested time.
                    self.skip = None;
                    self.snapshot.write().seek_in_progress = false;
                    if let Some(mpv) = self.mpv.as_mut() {
                        let _ = mpv.set_property("vo", "libmpv");
                        let _ = mpv.set_property("vid", "auto");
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
                    if self.pending_seek_secs > 0.0 {
                        if let Some(mpv) = self.mpv.as_mut() {
                            let _ = mpv.command(
                                "seek",
                                &[&self.pending_seek_secs.to_string(), "absolute+exact"],
                            );
                        }
                        self.pending_seek_secs = 0.0;
                    }
                    if let Some(mpv) = self.mpv.as_mut() {
                        if let Err(error) = mpv.set_property("pause", false) {
                            let _ = self.event_tx.send(PlayerEvent::Fatal(format!(
                                "Could not start playback: {error}"
                            )));
                        }
                    }
                    let chapters = self
                        .mpv
                        .as_ref()
                        .map(read_chapters)
                        .unwrap_or_default();
                    let file_size_bytes = self
                        .active_path
                        .as_ref()
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| m.len())
                        .unwrap_or(0);
                    let mut snapshot = self.snapshot.write();
                    snapshot.state = PlaybackState::Playing;
                    snapshot.token = self.token;
                    snapshot.start_offset_secs = self.start_offset_secs;
                    snapshot.server_started_stream = self.server_started_stream;
                    snapshot.chapters = chapters;
                    snapshot.file_size_bytes = file_size_bytes;
                    snapshot.is_dolby_vision = false;
                    snapshot.error_message = None;
                    snapshot.retry_count = 0;
                    snapshot.retry_in_progress = false;
                    snapshot.next_retry_at_ms = 0;
                    let _ = self.event_tx.send(PlayerEvent::StateChanged {
                        token: self.token,
                        state: PlaybackState::Playing,
                    });
                }
                Event::PlaybackRestart => {
                    self.snapshot.write().state = PlaybackState::Playing;
                    let _ = self.event_tx.send(PlayerEvent::StateChanged {
                        token: self.token,
                        state: PlaybackState::Playing,
                    });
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
                    let next = self.queue.advance_next();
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
                        let code = last_end_file_error
                            .take()
                            .unwrap_or_else(|| mpv_error_from_end_file(reason));
                        self.handle_load_failure(code, "");
                    }
                }
                Event::StartFile => {
                    self.dovi_filter_applied = false;
                    self.load_started_at = Instant::now();
                    self.ever_loaded = false;
                    if let Some(mpv) = self.mpv.as_mut() {
                        let _ = mpv.command("vf", &["remove", "@dovi"]);
                        let _ = mpv.set_property("hwdec", "auto-safe");
                    }
                    let mut snap = self.snapshot.write();
                    snap.state = PlaybackState::Loading;
                    snap.is_dolby_vision = false;
                }
                _ => {}
            }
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
        if self.last_snapshot.elapsed().as_millis() >= 34 {
            // While a skip transition runs, the snapshot position is the
            // committed target held by the UI; mpv's time-pos still reports
            // the pre-seek frame, so do not overwrite it mid-transition.
            let skip_running = self.skip.is_some();
            if let Some(mpv) = self.mpv.as_mut() {
                if !skip_running {
                    if let Ok(value) = mpv.get_property::<f64>("time-pos") {
                        let is_seeking_prop = mpv.get_property::<bool>("seeking").unwrap_or(false);
                        let hold_guard = {
                            let mut guard = self.seek_guard.lock();
                            if let Some((gtok, gpos, gt)) = *guard {
                                if gtok == self.token && gt.elapsed().as_millis() < 900 {
                                    if is_seeking_prop || (value - gpos).abs() > 1.75 {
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
                        if !hold_guard {
                            self.snapshot.write().position_secs = value + self.start_offset_secs;
                        }
                    }
                }
                if let Ok(value) = mpv.get_property::<f64>("duration") {
                    let (measured, fsize) = {
                        let snap = self.snapshot.read();
                        (snap.measured_bw_kbps, snap.file_size_bytes)
                    };
                    // Live throughput for Auto ABR: mpv `cache-speed` is
                    // the demuxer's current read rate (bytes/sec) — the
                    // real network number, unlike file size / duration
                    // (which only describes the source bitrate). EWMA so
                    // one slow segment does not thrash the ladder.
                    let sample_kbps: f64 = match mpv.get_property::<f64>("cache-speed") {
                        Ok(bytes_per_sec) if bytes_per_sec > 0.0 => bytes_per_sec * 8.0 / 1000.0,
                        _ if measured == 0 && fsize > 0 && value > 0.0 => {
                            estimate_bw_kbps(fsize, value + self.start_offset_secs) as f64
                        }
                        _ => 0.0,
                    };
                    if sample_kbps > 0.0 {
                        self.bw_ewma_kbps = if self.bw_ewma_kbps <= 0.0 {
                            sample_kbps
                        } else {
                            self.bw_ewma_kbps * 0.7 + sample_kbps * 0.3
                        };
                    }
                    let mut snap = self.snapshot.write();
                    snap.duration_secs = value + self.start_offset_secs;
                    if self.bw_ewma_kbps > 0.0 {
                        snap.measured_bw_kbps = self.bw_ewma_kbps.round() as u32;
                    }
                    drop(snap);
                }
                if self.last_tracks.elapsed().as_millis() >= 250 {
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
                // Live loudness for UI meters (Netflix-style dancing equalizer):
                // mpv exposes per-second buckets under `audio-1024/<i>/peak`.
                {
                    let mut peak = 0.0f32;
                    for i in 0..16 {
                        let key = format!("audio-1024/{i}/peak");
                        if let Ok(v) = mpv.get_property::<f64>(&key) {
                            peak = peak.max(v as f32);
                        }
                    }
                    let mut snap = self.snapshot.write();
                    snap.audio_peak = peak.clamp(0.0, 1.0);
                }
                if let Ok(paused) = mpv.get_property::<bool>("pause") {
                    // Resume gate: while mpv pre-buffers into cache-pause
                    // (initial fill or after a seek/quality restart) the
                    // UI must stay Buffering and the previous frame stays
                    // frozen on screen; flipping to Playing here made the
                    // player flash the old frame then stutter in. User
                    // presses Play (pause=false) only after the buffer
                    // window is satisfied (cache-pause-wait), at which
                    // point paused-for-cache clears and we go Playing.
                    let cache_paused = mpv.get_property::<bool>("paused-for-cache").unwrap_or(false);
                    let buffering = cache_paused || matches!(self.snapshot.read().state, PlaybackState::Buffering);
                    let mut snap = self.snapshot.write();
                    if snap.state == PlaybackState::Playing && paused {
                        snap.state = if cache_paused { PlaybackState::Buffering } else { PlaybackState::Paused };
                    } else if snap.state == PlaybackState::Paused && !paused && !cache_paused {
                        snap.state = PlaybackState::Playing;
                    } else if matches!(snap.state, PlaybackState::Buffering | PlaybackState::Loading)
                        && self.ever_loaded
                        && !paused
                        && !cache_paused
                    {
                        snap.state = PlaybackState::Playing;
                    }
                    let _ = buffering;
                }
                if self.last_tracks.elapsed().as_millis() >= 250 {
                    let mut tracks = read_tracks(mpv);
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
            self.pump_auto_quality();
            // Netflix-style skip transition (pause → seek → cache →
            // resume). Runs every frame while a skip is in flight.
            self.advance_skip();
            if let Some(target) = self.pending_restart_secs {
                if self.seek_restart_in_flight.elapsed() >= std::time::Duration::from_millis(350) {
                    self.pending_restart_secs = None;
                    self.restart_at_media_time(target);
                }
            }
            let state = self.snapshot.read().clone();
            let _ = self.event_tx.send(PlayerEvent::Position {
                token: state.token,
                position_secs: state.position_secs,
                duration_secs: state.duration_secs,
            });
            self.last_snapshot = Instant::now();
        }
    }

    fn ensure_render_context(&mut self) -> Result<(), String> {
        if self.render_context.is_some() {
            return Ok(());
        }
        let mpv = self
            .mpv
            .as_ref()
            .ok_or_else(|| "libmpv is unavailable".to_owned())?;
        let api_type = mpv_sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void;
        let mut init_params = mpv_sys::mpv_opengl_init_params {
            get_proc_address: Some(mpv_get_gl_proc),
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        let mut advanced_control: std::os::raw::c_int = 1;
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
                std::ptr::null_mut(),
            );
        }
        let _ = mpv.set_property("vo", "libmpv");
        let _ = mpv.set_property("vid", "auto");
        let _ = mpv.set_property("hr-seek", "no");
        let _ = mpv.set_property("hr-seek-framedrop", "yes");
        let _ = mpv.set_property("cache", "yes");
        let _ = mpv.set_property("cache-pause", "yes");
        let _ = mpv.set_property("cache-pause-initial", "yes");
        let _ = mpv.set_property("cache-pause-wait", 8.0_f64);
        let _ = mpv.set_property("cache-secs", 120.0_f64);
        let _ = mpv.set_property("network-timeout", 60.0_f64);
        let _ = mpv.set_property("demuxer-readahead-secs", 30.0_f64);
        let _ = mpv.set_property("demuxer-seekable-cache", "yes");
        let _ = mpv.set_property("demuxer-max-bytes", "300MiB");
        let _ = mpv.set_property("demuxer-max-back-bytes", "100MiB");
        self.render_context = NonNull::new(context);
        Ok(())
    }

    fn render_frame(&mut self, fbo: i32, width: i32, height: i32) -> Result<(), String> {
        if self.mpv.is_none() {
            return Ok(());
        }
        self.ensure_render_context()?;
        let context = self
            .render_context
            .as_ref()
            .ok_or_else(|| "video render context unavailable".to_owned())?;
        unsafe {
            mpv_sys::mpv_render_context_update(context.as_ptr());
        }
        let mut target = mpv_sys::mpv_opengl_fbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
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
        Ok(())
    }

    fn shutdown(&mut self) {
        if let Some(context) = self.render_context.take() {
            unsafe { mpv_sys::mpv_render_context_free(context.as_ptr()) };
        }
        if let Some(mpv) = self.mpv.take() {
            let _ = mpv.command("quit", &[]);
        }
        self.snapshot.write().state = PlaybackState::Idle;
    }
}

fn read_tracks(mpv: &Mpv) -> Vec<crate::PlayerTrack> {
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
                        matches!(track.kind.as_str(), "audio" | "sub").then_some(track)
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

unsafe extern "C" fn on_mpv_update(_context: *mut c_void) {}

unsafe extern "C" fn mpv_get_gl_proc(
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
        return std::ptr::null_mut();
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

/// Map measured throughput (kbps) to the Auto transcode height. Mirrors
/// the server `auto_quality_height` thresholds exactly so client and
/// server agree on the first session; the client then stays in charge
/// (it re-opens with a concrete `quality=<h>p` on switches, like
/// Netflix abandoning a rendition).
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

/// `&aid=N[&sid=M]` query suffix for Valor Share stream URLs. The server
/// reads these as per-kind *indexes* (`valor_share` `want_audio` /
/// `want_sub`), and the mpv track ids the UI hands us are unique across
/// kinds but ordered by demuxer appearance — for homogeneous layouts
/// (video, then all audio, then all subs) id == index, which is how the
/// old code got away with passing the raw id. Keeping the params in one
/// place means every restart path (audio switch, seek restart, retry,
/// Auto-quality) carries the user's picks identically instead of each
/// builder dropping whichever param it forgot.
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

/// Translate a libmpv2 `Event::EndFile(reason)` payload into an mpv
/// error code for `friendly_load_error`. libmpv2 exposes the
/// `mpv_end_file_reason`; reason 4 (ERROR) is where mpv reports the
/// detailed error, and the detailed code is read from the raw event in
/// `pump` when available — otherwise reason 4 maps to the generic
/// loading-failed code (-13), which is by far the most common cause
/// (server not ready / unreachable / transcode cold start).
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

/// Display name for a remote URL, mirroring VLC's item naming in
/// `src/input/item.c`: strip the scheme+authority, take the last path
/// segment, percent-decode it (strictly: '+' stays '+', invalid escapes
/// stay literal), then turn '/' into ' '. Falls back to the host when
/// the path is empty ("http://host:9472/" -> "host").
fn display_name_from_url(url: &str) -> String {
    let url = url.trim();
    let after_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let (authority, path_and_query) = match after_scheme.find('/') {
        Some(pos) => (&after_scheme[..pos], &after_scheme[pos..]),
        None => (after_scheme, ""),
    };
    let path = path_and_query
        .split(['?', '#'])
        .next()
        .unwrap_or(path_and_query)
        .trim_end_matches('/');
    let last_segment = path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("");
    let decoded = percent_decode_uri_component(last_segment);
    let name = decoded.trim().replace('/', " ");
    if name.is_empty() {
        authority.to_string()
    } else {
        name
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

#[allow(clippy::too_many_arguments)]
fn load_path(
    mpv: &mut Mpv,
    active_path: &mut Option<PathBuf>,
    snapshot: &SharedSnapshot,
    events: &Sender<PlayerEvent>,
    token: u64,
    path: PathBuf,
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
        display_name_from_url(&path.to_string_lossy())
    } else {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    *active_path = Some(path.clone());
    let is_remote = is_remote_stream_path(&path);
    // Single cache profile: remote streams get the deep window (seeking
    // to an unbuffered spot has a network+ffmpeg round trip), local files
    // the smaller one (disk is fast; RAM is better spent elsewhere).
    if is_remote {
        // Deep, smooth profile: 120s cache window + 60s readahead keeps
        // LAN/WAN jitter invisible. cache-pause (-initial) ON means the
        // first play pre-buffers ~10s before the first frame instead of
        // stalling on segment 1 (the old cache-pause=off profile).
        let _ = mpv.set_property("cache-secs", 120.0_f64);
        let _ = mpv.set_property("cache-pause-wait", 10.0_f64);
        let _ = mpv.set_property("network-timeout", 60.0_f64);
        let _ = mpv.set_property("demuxer-readahead-secs", 60.0_f64);
        let _ = mpv.set_property("demuxer-max-bytes", "600MiB");
        let _ = mpv.set_property("demuxer-max-back-bytes", "200MiB");
        let _ = mpv.set_property("cache-on-disk", "yes");
        let _ = mpv.set_property("hr-seek", "no");
    } else {
        let _ = mpv.set_property("cache-secs", 30.0_f64);
        let _ = mpv.set_property("demuxer-readahead-secs", 20.0_f64);
        let _ = mpv.set_property("demuxer-max-bytes", "150MiB");
        let _ = mpv.set_property("demuxer-max-back-bytes", "64MiB");
        let _ = mpv.set_property("cache-on-disk", "no");
    }
    let _ = mpv.set_property("vo", "libmpv");
    let _ = mpv.set_property("vid", "auto");
    let _ = mpv.set_property("sub-auto", if is_remote { "no" } else { "fuzzy" });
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
    mpv.command("loadfile", &[&path.to_string_lossy(), "replace"])
        .map_err(|error| error.to_string())?;
    let devices = read_audio_devices(mpv);
    let mut state = snapshot.write();
    state.token = token;
    state.state = PlaybackState::Loading;
    state.path = Some(path.clone());
    state.title = Some(title.clone());
    state.position_secs = 0.0;
    state.duration_secs = 0.0;
    state.error_message = None;
    state.next_retry_at_ms = 0;
    state.active_quality = quality_token_of(&path.to_string_lossy()).unwrap_or_default();
    state.auto_quality_height = 0;
    state.measured_bw_kbps = 0;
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
        state: PlaybackState::Loading,
    });
    let _ = events.send(PlayerEvent::ItemChanged { token, path, title });
    Ok(())
}

#[cfg(windows)]
#[allow(dead_code)]
fn native_gl_proc(_: &(), _name: &str) -> *mut c_void {
    std::ptr::null_mut()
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
    #[cfg(not(target_os = "linux"))]
    {
        // macOS: return null — libmpv's macOS GL loader resolves framework
        // entry points itself (NSOpenGL/CGL). This was the previous
        // behaviour too; keeping it null-safe avoids unsafe dlsym hacks
        // that can crash under SIP-hardened runtimes.
        let _ = name.as_bytes();
        std::ptr::null_mut()
    }
}

#[cfg(not(any(windows, unix)))]
fn native_gl_proc(_: &(), _: &str) -> *mut c_void {
    std::ptr::null_mut()
}

#[cfg(test)]
mod tests {
    use super::{
        auto_height_for_bw, auto_next_height, quality_token_of, valor_stream_url_with_bw,
        display_name_from_url, friendly_load_error, is_remote_stream_path,
        is_retryable_load_error, mpv_error_from_end_file, percent_decode_uri_component,
    };
    use std::path::Path;

    #[test]
    fn remote_display_name_follows_vlc_item_naming() {
        // Last path segment, query stripped, percent-decoded, '/' -> ' '.
        assert_eq!(
            display_name_from_url("http://192.168.31.10:9472/api/valor/stream/abc123?st=42&quality=auto"),
            "abc123"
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
    fn format_errors_are_not_auto_retried() {
        assert!(!is_retryable_load_error(-17));
        assert!(!friendly_load_error(-17, "").contains("13"));
        assert!(friendly_load_error(-17, "").contains("format"));
    }
}

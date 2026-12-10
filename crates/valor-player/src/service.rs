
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
    Relative { seconds: f64 },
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
    seek_guard: Arc<Mutex<Option<(u64, f64, Instant)>>>,
}

unsafe impl Send for PlayerCore {}

impl PlayerService {
    pub fn spawn(_repaint: Option<Sender<()>>) -> Self {
        let (event_tx, events) = unbounded();
        let snapshot = Arc::new(RwLock::new(PlayerSnapshot::default()));
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("terminal", false)?;
            init.set_option("keep-open", "yes")?;
            let _ = init.set_option("hwdec", "auto-safe");
            let _ = init.set_option("hwdec-codecs", "all");
            let _ = init.set_option("vd-lavc-film-grain", "yes");
            let _ = init.set_option("vd-lavc-dr", "yes");
            let _ = init.set_option("fbo-format", "rgba16f");
            let _ = init.set_option("demuxer-max-bytes", "128MiB");
            let _ = init.set_option("demuxer-max-back-bytes", "64MiB");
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
            let _ = init.set_option("target-colorspace-hint", "no");
            let _ = init.set_option("target-prim", "bt.709");
            if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
                let cache_root = std::path::PathBuf::from(local_app).join("valor").join("Valor").join("cache");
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
            let _ = init.set_option("cache-secs", 30.0_f64);
            let _ = init.set_option("cache-pause", "no");
            let _ = init.set_option("cache-pause-initial", "no");
            let _ = init.set_option("demuxer-readahead-secs", 20.0_f64);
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
            seek_guard: Arc::clone(&seek_guard),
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
                        guard.pending.take()
                    };
                    if let Some((token, target)) = next {
                        let cmd = match target {
                            PendingSeekTarget::Absolute { seconds, exact } => {
                                PlayerCommand::Seek { token, seconds, exact }
                            }
                            PendingSeekTarget::Relative { seconds } => {
                                PlayerCommand::SeekRel { token, seconds }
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
            PlayerCommand::Stop { .. } | PlayerCommand::Shutdown => {
                *self.seek_guard.lock() = None;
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
        let mut core = self.core.lock();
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
            } => {
                let Some(path) = paths.get(start_index).cloned() else {
                    return Err("Open request contains no playable path".into());
                };
                self.token = self.token.saturating_add(1);
                let _ = self.ensure_render_context();
                let queue_items = paths
                    .into_iter()
                    .enumerate()
                    .map(|(index, path)| {
                        let title = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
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
                    let title = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    *self.snapshot.write() = PlayerSnapshot {
                        token: self.token,
                        state: PlaybackState::Error,
                        path: Some(path.clone()),
                        title: Some(title),
                        ..PlayerSnapshot::default()
                    };
                    let _ = self.event_tx.send(PlayerEvent::LoadFailed {
                        token: self.token,
                        path,
                        reason: "File not found".into(),
                        recoverable: true,
                    });
                } else {
                    self.pending_seek_secs = start_position_secs.max(0.0);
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
                    if let Err(reason) = load_result {
                        let title = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.active_path = Some(path.clone());
                        *self.snapshot.write() = PlayerSnapshot {
                            token: self.token,
                            state: PlaybackState::Error,
                            path: Some(path.clone()),
                            title: Some(title),
                            ..PlayerSnapshot::default()
                        };
                        let _ = self.event_tx.send(PlayerEvent::LoadFailed {
                            token: self.token,
                            path,
                            reason,
                            recoverable: true,
                        });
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
                *self.snapshot.write() = PlayerSnapshot::default();
                self.active_path = None;
            }
            PlayerCommand::Seek {
                token,
                seconds,
                exact,
            } if token == active_token => {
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
                let v = volume.clamp(0.0, 100.0);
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
            PlayerCommand::SelectTrack { token, id } if token == active_token => {
                let kind = self
                    .snapshot
                    .read()
                    .tracks
                    .iter()
                    .find(|track| track.id == id)
                    .map(|track| track.kind.clone())
                    .unwrap_or_default();
                let property = match kind.as_str() {
                    "audio" => "aid",
                    "sub" => "sid",
                    _ => return Ok(()),
                };
                if property == "sid" {
                    self.auto_sub_resolved_path = self.active_path.clone();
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
                self.mpv()?
                    .set_property("sid", "no")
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
                    let title = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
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
            PlayerCommand::Shutdown => {}
        }
        if queue_changed {
            self.publish_queue();
        }
        Ok(())
    }

    fn play_queue_path(&mut self, path: Option<PathBuf>, token: u64) -> Result<(), String> {
        if let Some(path) = path {
            let _ = self.ensure_render_context();
            self.pending_seek_secs = 0.0;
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
                    if let Some(mpv) = self.mpv.as_mut() {
                        let _ = mpv.set_property("vo", "libmpv");
                        let _ = mpv.set_property("vid", "auto");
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
                    snapshot.chapters = chapters;
                    snapshot.file_size_bytes = file_size_bytes;
                    snapshot.is_dolby_vision = false;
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
                Event::EndFile(_) => {}
                Event::StartFile => {
                    self.dovi_filter_applied = false;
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
        if self.last_snapshot.elapsed().as_millis() >= 34 {
            if let Some(mpv) = self.mpv.as_mut() {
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
                        self.snapshot.write().position_secs = value;
                    }
                }
                if let Ok(value) = mpv.get_property::<f64>("duration") {
                    self.snapshot.write().duration_secs = value;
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
                if let Ok(paused) = mpv.get_property::<bool>("pause") {
                    let mut snap = self.snapshot.write();
                    if snap.state == PlaybackState::Playing && paused {
                        snap.state = PlaybackState::Paused;
                    } else if snap.state == PlaybackState::Paused && !paused {
                        snap.state = PlaybackState::Playing;
                    }
                }
                if self.last_tracks.elapsed().as_millis() >= 250 {
                    let mut tracks = read_tracks(mpv);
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
        let _ = mpv.set_property("cache-pause", "no");
        let _ = mpv.set_property("cache-pause-initial", "no");
        let _ = mpv.set_property("demuxer-readahead-secs", 20.0_f64);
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

fn is_remote_stream_path(path: &std::path::Path) -> bool {
    let s = path.to_string_lossy();
    let lower = s.trim_start().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("rtmp://")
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
    let title = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    *active_path = Some(path.clone());
    let is_remote = is_remote_stream_path(&path);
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
    use super::is_remote_stream_path;
    use std::path::Path;

    #[test]
    fn remote_stream_urls_bypass_local_is_file_check() {
        assert!(is_remote_stream_path(Path::new("http://192.168.31.10:9472/api/valor/stream/abc?st=123")));
        assert!(is_remote_stream_path(Path::new("https://plex.example.com:32400/library/parts/1/file.mkv")));
        assert!(is_remote_stream_path(Path::new("rtsp://10.0.0.5:554/stream")));
        assert!(!is_remote_stream_path(Path::new(r"F:\Movies\Heat.mkv")));
    }
}

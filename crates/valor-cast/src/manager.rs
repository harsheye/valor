
use crate::{
    discovery::{discover_lan_devices, local_ipv4_for_lan, manual_device},
    probe::{probe_media, SourceProbe},
    protocols::{chromecast::ChromecastClient, dlna, roku},
    server::{LocalVideoServer, SubtitleServeSpec},
    transcode::{
        plan_cast_route, probe_available_encoders, AvailableEncoders, HlsTranscodeSession,
    },
    CastDevice, CastPrepStage, CastProtocol, CastRouteMode, CastSnapshot, CastTrackInfo,
};
use parking_lot::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    fs,
    path::PathBuf,
    sync::{
        mpsc::{self, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use valor_core::settings::CastPreferences;

enum WorkerCmd {
    Rescan(Sender<WorkerCmd>),
    Discovered(Vec<CastDevice>),
    AddManual {
        ip: String,
        name: Option<String>,
        protocol: CastProtocol,
    },
    StartCast {
        cancelled: Arc<AtomicBool>,
        device_id: String,
        path: PathBuf,
        start_secs: f64,
        prefs: CastPreferences,
        preferred_audio_lang: String,
        preferred_sub_lang: String,
    },
    SwitchDevice {
        cancelled: Arc<AtomicBool>,
        device_id: String,
        prefs: CastPreferences,
    },
    TogglePlayPause,
    Seek(f64),
    SetVolume(f64),
    ToggleMute,
    ToggleLoop,
    SelectAudio {
        idx: usize,
        prefs: CastPreferences,
    },
    SelectSubtitle {
        idx: Option<usize>,
        prefs: CastPreferences,
    },
    Disconnect,
}

#[derive(Clone)]
pub struct CastManager {
    current: Arc<parking_lot::Mutex<Arc<AtomicBool>>>,
    tx: Sender<WorkerCmd>,
    snapshot: Arc<RwLock<CastSnapshot>>,
    devices: Arc<RwLock<Vec<CastDevice>>>,
    encoders: Arc<std::sync::OnceLock<AvailableEncoders>>,
    server_port: Arc<std::sync::atomic::AtomicU16>,
}

impl CastManager {
    pub fn spawn() -> Self {
        let server_port = Arc::new(std::sync::atomic::AtomicU16::new(0));
        let published_port = server_port.clone();
        let encoders = Arc::new(std::sync::OnceLock::new());
        let snapshot = Arc::new(RwLock::new(CastSnapshot::default()));

        let mut cached = load_device_cache();
        retain_receivers(&mut cached);
        let devices = Arc::new(RwLock::new(cached));

        let (tx, rx) = mpsc::channel();
        let snap_w = Arc::clone(&snapshot);
        let devs_w = Arc::clone(&devices);
        let enc_w = encoders.clone();

        // Discovery and CPU-only casts can proceed during driver probing.
        let _ = std::thread::Builder::new().name("valor-encoder-probe".into())
            .spawn(move || { enc_w.get_or_init(probe_available_encoders); });
        std::thread::Builder::new()
            .name("valor-cast-worker".into())
            .spawn(move || {
                let mut rt = CastRuntime {
                    cancelled: Arc::new(AtomicBool::new(false)),
                    airplay_sent: false,
                    _server: None,
                    server_state: None,
                    server_port: 0,
                    snapshot: snap_w,
                    devices: devs_w,
                    hls: None,
                    hls_prev: None,
                    chromecast: None,
                    active_device: None,
                    active_probe: None,
                    active_prefs: CastPreferences::default(),
                    active_audio_idx: 0,
                    active_sub_idx: None,
                    active_offset_secs: 0.0,
                    generation: 0,
                    last_poll: Instant::now(),
                    airplay_last_status: Instant::now(),
                };

                let mut next_tick = Instant::now() + Duration::from_secs(1);
                loop {
                    let message = if rt.active_device.is_none() && rt.hls.is_none() {
                        rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                    } else {
                        rx.recv_timeout(next_tick.saturating_duration_since(Instant::now()))
                    };
                    // Delay the inbound listener until casting is explicitly used.
                    if rt._server.is_none() && matches!(&message, Ok(WorkerCmd::Rescan(_) | WorkerCmd::StartCast { .. })) {
                        match LocalVideoServer::start() {
                            Ok(server) => {
                                rt.server_port=server.port;
                                published_port.store(server.port, Ordering::Release);
                                rt.server_state=Some(Arc::clone(&server.state));
                                rt._server=Some(server);
                            }
                            Err(error) => rt.snapshot.write().error=Some(format!("Cast listener unavailable: {error}. Check Settings → Permissions.")),
                        }
                    }
                    match message {
                        Ok(WorkerCmd::Rescan(tx)) if !rt.snapshot.read().scanning => {
                            rt.snapshot.write().scanning = true;
                            std::thread::spawn(move || {
                                let devices = discover_lan_devices(Duration::from_millis(1600));
                                let _ = tx.send(WorkerCmd::Discovered(devices));
                            });
                        }
                        Ok(cmd) => rt.handle(cmd),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    if Instant::now() >= next_tick {
                        rt.tick();
                        next_tick = Instant::now() + Duration::from_secs(1);
                    }
                }
            })
            .ok();

        Self {
            current: Arc::new(parking_lot::Mutex::new(Arc::new(AtomicBool::new(false)))),
            tx,
            snapshot,
            devices,
            encoders,
            server_port,
        }
    }

    pub fn rescan(&self) {
        let _ = self.tx.send(WorkerCmd::Rescan(self.tx.clone()));
    }

    pub fn add_manual_device(&self, ip: &str, name: Option<String>, protocol: CastProtocol) {
        let _ = self.tx.send(WorkerCmd::AddManual {
            ip: ip.to_string(),
            name,
            protocol,
        });
    }

    fn new_attempt(&self) -> Arc<AtomicBool> {
        let mut current = self.current.lock();
        current.store(true, Ordering::Release);
        *current = Arc::new(AtomicBool::new(false));
        current.clone()
    }

    pub fn start_cast(
        &self,
        device_id: String,
        path: PathBuf,
        start_secs: f64,
        prefs: CastPreferences,
        preferred_audio_lang: String,
        preferred_sub_lang: String,
    ) {
        let _ = self.tx.send(WorkerCmd::StartCast {
            cancelled: self.new_attempt(),
            device_id,
            path,
            start_secs,
            prefs,
            preferred_audio_lang,
            preferred_sub_lang,
        });
    }

    pub fn switch_device(&self, device_id: String, prefs: CastPreferences) {
        let _ = self.tx.send(WorkerCmd::SwitchDevice { device_id, prefs, cancelled: self.new_attempt() });
    }

    pub fn toggle_play_pause(&self) {
        let _ = self.tx.send(WorkerCmd::TogglePlayPause);
    }

    pub fn seek(&self, secs: f64) {
        let _ = self.tx.send(WorkerCmd::Seek(secs));
    }

    pub fn set_volume(&self, vol_0_100: f64) {
        let _ = self.tx.send(WorkerCmd::SetVolume(vol_0_100));
    }

    pub fn toggle_mute(&self) {
        let _ = self.tx.send(WorkerCmd::ToggleMute);
    }

    pub fn toggle_loop(&self) {
        let _ = self.tx.send(WorkerCmd::ToggleLoop);
    }

    pub fn select_audio(&self, idx: usize, prefs: CastPreferences) {
        let _ = self.tx.send(WorkerCmd::SelectAudio { idx, prefs });
    }

    pub fn select_subtitle(&self, idx: Option<usize>, prefs: CastPreferences) {
        let _ = self.tx.send(WorkerCmd::SelectSubtitle { idx, prefs });
    }

    pub fn disconnect(&self) -> Option<(PathBuf, f64)> {
        self.current.lock().store(true, Ordering::Release);
        let resume = self.snapshot.try_read().and_then(|snap|
            snap.media_path.clone().map(|p| (p, snap.position_secs.max(0.0))));
        let _ = self.tx.send(WorkerCmd::Disconnect);
        resume
    }

    pub fn snapshot(&self) -> CastSnapshot {
        self.try_snapshot().unwrap_or_else(|| self.snapshot.read().clone())
    }

    pub fn try_snapshot(&self) -> Option<CastSnapshot> {
        if self.current.lock().load(Ordering::Acquire) {
            return Some(CastSnapshot { scanning: self.snapshot.try_read().is_some_and(|s| s.scanning), ..Default::default() });
        }
        self.snapshot.try_read().map(|snap| snap.clone())
    }

    pub fn devices(&self) -> Vec<CastDevice> {
        self.devices.read().clone()
    }

    pub fn try_devices(&self) -> Option<Vec<CastDevice>> {
        self.devices.try_read().map(|list| list.clone())
    }

    pub fn detected_encoders(&self) -> Option<&AvailableEncoders> {
        self.encoders.get()
    }

    pub fn encoders(&self) -> &AvailableEncoders {
        self.encoders.get_or_init(probe_available_encoders)
    }

    pub fn server_port(&self) -> u16 {
        self.server_port.load(Ordering::Acquire)
    }
}

fn status_interval(stage: CastPrepStage) -> Option<Duration> {
    let seconds = match stage {
        CastPrepStage::Buffering => 1,
        CastPrepStage::Playing => 2,
        CastPrepStage::Paused => 6,
        _ => return None,
    };
    Some(Duration::from_secs(seconds))
}

struct CastRuntime {
    cancelled: Arc<AtomicBool>,
    airplay_sent: bool,
    _server: Option<LocalVideoServer>,
    server_state: Option<Arc<RwLock<crate::server::ServerSharedState>>>,
    server_port: u16,
    snapshot: Arc<RwLock<CastSnapshot>>,
    devices: Arc<RwLock<Vec<CastDevice>>>,
    hls: Option<Arc<HlsTranscodeSession>>,
    /// Previous encode kept for seek/replay reuse (cast cache): if the new
    /// start is inside the old session's encoded frontier, resume checking
    /// is skipped and a fresh session is only launched when needed. The old
    /// Arc is dropped (child killed, dir removed) when replaced.
    hls_prev: Option<Arc<HlsTranscodeSession>>,
    chromecast: Option<ChromecastClient>,
    active_device: Option<CastDevice>,
    active_probe: Option<SourceProbe>,
    active_prefs: CastPreferences,
    active_audio_idx: usize,
    active_sub_idx: Option<usize>,
    active_offset_secs: f64,
    generation: u64,
    last_poll: Instant,
    airplay_last_status: Instant,
}

impl CastRuntime {
    fn handle(&mut self, cmd: WorkerCmd) {
        match cmd {
            WorkerCmd::Rescan(_) => {}
            WorkerCmd::Discovered(discovered) => {
                let mut guard = self.devices.write();
                let manual_or_active: Vec<CastDevice> = guard
                    .iter()
                    .filter(|d| {
                        d.manual
                            || self
                                .active_device
                                .as_ref()
                                .is_some_and(|a| a.id == d.id)
                    })
                    .cloned()
                    .collect();
                let mut merged = discovered;
                for keep in manual_or_active {
                    if !merged.iter().any(|d| d.id == keep.id) {
                        merged.push(keep);
                    }
                }
                retain_receivers(&mut merged);
                *guard = merged.clone();
                drop(guard);
                save_device_cache(&merged);
                let mut snap = self.snapshot.write();
                snap.scanning = false;
            }
            WorkerCmd::AddManual { ip, name, protocol } => {
                if protocol == CastProtocol::WebReceiver || ip.trim().is_empty() {
                    return;
                }
                let dev = manual_device(&ip, name.as_deref(), protocol);
                let mut guard = self.devices.write();
                guard.retain(|d| d.id != dev.id);
                guard.insert(0, dev);
                retain_receivers(&mut guard);
                let cloned = guard.clone();
                drop(guard);
                save_device_cache(&cloned);
            }
            WorkerCmd::StartCast {
                cancelled,
                device_id,
                path,
                start_secs,
                prefs,
                preferred_audio_lang,
                preferred_sub_lang,
            } => {
                if cancelled.load(Ordering::Acquire) { return; }
                self.cancelled = cancelled;
                let Some(device) = self.devices.read().iter().find(|d| d.id == device_id).cloned()
                else {
                    self.set_error("Selected cast device not found.");
                    return;
                };
                self.stop_active_transport();
                self.hls = None;
                self.hls_prev = None;
                self.active_probe = None;
                self.active_device = Some(device.clone());
                self.active_prefs = prefs;
                {
                    let mut snap = self.snapshot.write();
                    snap.stage = CastPrepStage::Probing;
                    snap.device = Some(device);
                    snap.media_path = Some(path.clone());
                    snap.media_title = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Media".into());
                    snap.position_secs = start_secs.max(0.0);
                    snap.error = None;
                    snap.notice = Some("Inspecting media streams…".into());
                }

                if !self.check_airplay() {return;}
                self.snapshot.write().stage = CastPrepStage::Probing;
                let probe = probe_media(&path, 0.0, &[]);
                if self.cancelled.load(Ordering::Acquire) {return;}
                self.active_audio_idx =
                    pick_track_index(&probe.audio_tracks, &preferred_audio_lang).unwrap_or(0);
                self.active_sub_idx = if self.active_prefs.start_subtitle
                    && !preferred_sub_lang.eq_ignore_ascii_case("off")
                {
                    pick_track_index(&probe.subtitle_tracks, &preferred_sub_lang)
                } else {
                    None
                };
                self.active_probe = Some(probe);
                self.launch_current_pipeline(start_secs.max(0.0));
            }
            WorkerCmd::SwitchDevice { device_id, prefs, cancelled } => {
                if cancelled.load(Ordering::Acquire) {return;}
                self.cancelled = cancelled;
                let Some(device) = self.devices.read().iter().find(|d| d.id == device_id).cloned()
                else {
                    return;
                };
                let pos = self.snapshot.read().position_secs.max(0.0);
                self.stop_active_transport();
                self.hls = None;
                self.hls_prev = None;
                self.active_device = Some(device.clone());
                self.active_prefs = prefs;
                self.snapshot.write().device = Some(device);
                if !self.check_airplay() {return;}
                self.launch_current_pipeline(pos);
            }
            WorkerCmd::TogglePlayPause => {
                let paused = {
                    let s = self.snapshot.read();
                    s.stage == CastPrepStage::Paused
                };
                let target_paused = !paused;
                self.snapshot.write().stage = if target_paused {
                    CastPrepStage::Paused
                } else {
                    CastPrepStage::Playing
                };
                match self.active_device.as_ref().map(|d| d.protocol) {
                    Some(CastProtocol::Dlna) => {
                        if let Some(ctrl) = self.active_device.as_ref().and_then(|d| d.av_transport_url.as_deref()) {
                            let _ = if target_paused { dlna::pause(ctrl) } else { dlna::play(ctrl) };
                        }
                    }
                    Some(CastProtocol::Chromecast) => {
                        if let Some(ref mut cc) = self.chromecast {
                            let _ = if target_paused { cc.pause() } else { cc.play() };
                        }
                    }
                    Some(CastProtocol::Roku) => {
                        if let Some(dev) = self.active_device.as_ref() {
                            let _ = roku::roku_keypress(&dev.ip, dev.port, if target_paused { "Pause" } else { "Play" });
                        }
                    }
                    Some(CastProtocol::AirPlay) => {
                        if let Some(dev) = self.active_device.as_ref() {
                            let _ = roku::airplay_rate(&dev.ip, dev.port, if target_paused { 0.0 } else { 1.0 });
                        }
                    }
                    _ => {}
                }
            }
            WorkerCmd::Seek(secs) => {
                let target = secs.max(0.0);
                let mode = self.snapshot.read().route_mode;
                if matches!(mode, CastRouteMode::HlsTranscode | CastRouteMode::RemuxAudio) {
                    self.launch_current_pipeline(target);
                    return;
                }
                self.snapshot.write().position_secs = target;
                match self.active_device.as_ref().map(|d| d.protocol) {
                    Some(CastProtocol::Dlna) => {
                        if let Some(ctrl) = self.active_device.as_ref().and_then(|d| d.av_transport_url.as_deref()) {
                            let _ = dlna::seek(ctrl, target);
                        }
                    }
                    Some(CastProtocol::Chromecast) => {
                        if let Some(ref mut cc) = self.chromecast {
                            let _ = cc.seek(target);
                        }
                    }
                    Some(CastProtocol::AirPlay) => {
                        if let Some(dev) = self.active_device.as_ref() {
                            let _ = roku::airplay_scrub(&dev.ip, dev.port, target);
                        }
                    }
                    _ => {}
                }
            }
            WorkerCmd::SetVolume(vol) => {
                let v = vol.clamp(0.0, 100.0);
                let muted = self.snapshot.read().muted;
                self.snapshot.write().volume = v;
                match self.active_device.as_ref().map(|d| d.protocol) {
                    Some(CastProtocol::Dlna) => {
                        if let Some(rc) = self.active_device.as_ref().and_then(|d| d.rendering_control_url.as_deref()) {
                            let _ = dlna::set_volume(rc, v.round() as u8);
                        }
                    }
                    Some(CastProtocol::Chromecast) => {
                        if let Some(ref mut cc) = self.chromecast {
                            let _ = cc.set_volume(v / 100.0, muted);
                        }
                    }
                    _ => {}
                }
            }
            WorkerCmd::ToggleMute => {
                let (v, new_muted) = {
                    let mut snap = self.snapshot.write();
                    snap.muted = !snap.muted;
                    (snap.volume, snap.muted)
                };
                match self.active_device.as_ref().map(|d| d.protocol) {
                    Some(CastProtocol::Dlna) => {
                        if let Some(rc) = self.active_device.as_ref().and_then(|d| d.rendering_control_url.as_deref()) {
                            let _ = dlna::set_mute(rc, new_muted);
                        }
                    }
                    Some(CastProtocol::Chromecast) => {
                        if let Some(ref mut cc) = self.chromecast {
                            let _ = cc.set_volume(v / 100.0, new_muted);
                        }
                    }
                    _ => {}
                }
            }
            WorkerCmd::ToggleLoop => {
                let mut snap = self.snapshot.write();
                snap.loop_enabled = !snap.loop_enabled;
            }
            WorkerCmd::SelectAudio { idx, prefs } => {
                self.hls = None;
                self.hls_prev = None;
                self.active_audio_idx = idx;
                self.active_prefs = prefs;
                let pos = self.snapshot.read().position_secs.max(0.0);
                self.launch_current_pipeline(pos);
            }
            WorkerCmd::SelectSubtitle { idx, prefs } => {
                self.hls = None;
                self.hls_prev = None;
                self.active_sub_idx = idx;
                self.active_prefs = prefs;
                let pos = self.snapshot.read().position_secs.max(0.0);
                self.launch_current_pipeline(pos);
            }
            WorkerCmd::Disconnect => {
                self.stop_active_transport();
                self.hls = None;
                self.hls_prev = None;
                self.active_device = None;
                self.active_probe = None;
                let mut snap = self.snapshot.write();
                *snap = CastSnapshot::default();
            }
        }
    }

    fn check_airplay(&self) -> bool {
        if let Some(dev) = self.active_device.as_ref().filter(|d| d.protocol == CastProtocol::AirPlay) {
            self.snapshot.write().stage = CastPrepStage::Connecting;
            if let Err(error) = roku::check_airplay_access(&dev.ip, dev.port) {
                self.set_error(&error);
                return false;
            }
        }
        !self.cancelled.load(Ordering::Acquire)
    }

    fn launch_current_pipeline(&mut self, start_secs: f64) {
        if self.cancelled.load(Ordering::Acquire) {return;}
        let (Some(device), Some(probe)) = (self.active_device.clone(), self.active_probe.clone())
        else {
            return;
        };
        let route = std::net::UdpSocket::bind("0.0.0.0:0").ok().and_then(|socket| {
            socket.connect((device.ip.parse::<std::net::Ipv4Addr>().ok()?,device.port)).ok()?;
            match socket.local_addr().ok()?.ip() {
                std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
                _ => None,
            }
        });
        let Some(lan_ip) = route.or_else(local_ipv4_for_lan) else {
            self.set_error("No active local network IPv4 address found.");
            return;
        };
        if self.server_port == 0 {
            self.set_error("Local cast HTTP server could not bind a port.");
            return;
        }

        self.generation += 1;
        let session_id = uuid::Uuid::new_v4().simple().to_string();
        let output = self.active_prefs.output.unwrap_or_default();
        if let Some(st) = &self.server_state {
            *st.write() = Default::default();
        }
        if !output.audio && !output.video {
            self.set_error("Choose audio or video before casting.");
            return;
        }
        if !output.video && probe.audio_tracks.is_empty() {
            self.set_error("This source has no audio to cast.");
            return;
        }
        let caps = crate::transcode::encoders_for(&self.active_prefs);
        let mut plan = plan_cast_route(
            &probe,
            device.protocol,
            self.active_audio_idx,
            self.active_sub_idx,
            &self.active_prefs,
            &caps,
        );
        // Loopback proxy streams (/valor-torrent/, /valor-zip/) cannot be opened as
        // local files or reached directly by a TV, so always transcode/relay via HLS.
        let path_str = probe.path.to_string_lossy();
        if path_str.starts_with("http://127.0.0.1:")
            && (path_str.contains("/valor-torrent/") || path_str.contains("/valor-zip/"))
        {
            plan.mode = CastRouteMode::HlsTranscode;
            plan.reason = "Relaying stream via HLS".into();
        }

        let sub_spec = if output.video && !plan.burn_subtitles {
            self.active_sub_idx
                .and_then(|idx| probe.subtitle_tracks.get(idx))
                .map(|sub| {
                    if let Some(ref ext) = sub.external_path {
                        SubtitleServeSpec::External(ext.clone())
                    } else {
                        SubtitleServeSpec::Embedded {
                            media_path: probe.path.clone(),
                            track_idx: sub.index,
                        }
                    }
                })
        } else {
            None
        };

        let subtitle_url = sub_spec.as_ref().map(|_| {
            let fmt = if device.protocol == CastProtocol::Dlna {
                "srt"
            } else {
                "vtt"
            };
            format!("http://{lan_ip}:{}/subtitle?gen={session_id}&fmt={fmt}", self.server_port)
        });

        // NOTE: self.hls is NOT cleared up-front any more — the HLS branch
        // below first checks whether the live session already covers the
        // seek target (reuse without an ffmpeg restart). DirectPlay drops
        // it inside its arm.
        self.active_offset_secs = 0.0;

        let (stream_url, mime) = match plan.mode {
            CastRouteMode::DirectPlay => {
                if let Some(ref st) = self.server_state {
                    let mut g = st.write();
                    g.session_token.clone_from(&session_id);
                    g.media_path = Some(probe.path.clone());
                    g.hls_dir = None;
                    g.hls_session = None;
                    g.subtitle_source = sub_spec;
                }
                self.hls = None;
                self.hls_prev = None;
                let url = format!("http://{lan_ip}:{}/file?gen={session_id}", self.server_port);
                let mime = match probe.container.as_str() {
                    "mkv" => "video/x-matroska",
                    "webm" => "video/webm",
                    "mov" => "video/quicktime",
                    _ => "video/mp4",
                };
                (url, mime.to_string())
            }
            CastRouteMode::RemuxAudio | CastRouteMode::HlsTranscode => {
                {
                    let mut snap = self.snapshot.write();
                    snap.stage = CastPrepStage::Transcoding;
                    snap.route_mode = plan.mode;
                    snap.encoder_label = plan.encoder_label.clone();
                    snap.burned_subtitles = plan.burn_subtitles;
                    snap.notice = Some(format!("Preparing cast ({})…", plan.reason));
                }
                // Align to a 2s bucket: the device plays from segment 0,
                // so reported position = begin + device position, and the
                // receiver starts at the requested offset within the segment.
                let begin = (start_secs / 2.0).floor().max(0.0) * 2.0;
                // Small seek INSIDE already-encoded segments: reuse the live
                // session (no ffmpeg restart). The device/receiver jumps
                // within its existing playlist. Only relaunch when the target
                // is beyond the encoded frontier.
                let prev_arc = match (&self.hls, &self.hls_prev) {
                    (Some(cur), _) if start_secs >= cur.begin_secs
                        && (cur.is_alive() || cur.progress.lock().finished)
                        && cur.encoded_upto_secs() >= start_secs + 4.0 => {
                        Some(Arc::clone(cur))
                    }
                    (_, Some(prev)) if start_secs >= prev.begin_secs
                        && (prev.is_alive() || prev.progress.lock().finished)
                        && prev.encoded_upto_secs() >= start_secs + 4.0 => {
                        Some(Arc::clone(prev))
                    }
                    _ => None,
                };
                if let Some(prev) = prev_arc {
                    self.active_offset_secs = prev.begin_secs;
                    if !self.hls.as_ref().is_some_and(|h| Arc::ptr_eq(h, &prev)) {
                        self.hls_prev = self.hls.take();
                        self.hls = Some(Arc::clone(&prev));
                    }
                    if let Some(ref st) = self.server_state {
                        let mut g = st.write();
                        g.session_token.clone_from(&session_id);
                        g.subtitle_source = sub_spec;
                        g.hls_dir = Some(prev.output_dir.clone());
                        g.hls_session = Some(Arc::clone(&prev));
                    }
                    let url = format!(
                        "http://{lan_ip}:{}/hls/{}/master.m3u8",
                        self.server_port, session_id
                    );
                    (url, "application/vnd.apple.mpegurl".to_string())
                } else {
                if output.video && plan.ffmpeg_encoder == "libx264" && !caps.x264 {
                    self.set_error("CPU encoding requires FFmpeg with libx264.");
                    return;
                }
                let start = |plan: &crate::CastPlan| {
                    if self.cancelled.load(Ordering::Acquire) {return Err("Cancelled".to_owned());}
                    let hls = HlsTranscodeSession::start_with_cache(
                        &probe.path, &session_id, begin, probe.duration_secs, plan,
                        &crate::transcode::HlsCacheOptions::default(),
                    )?;
                    hls.set_playhead_secs(begin.max(0.001));
                    let master = hls.output_dir.join("master.m3u8");
                    let timeout = if plan.ffmpeg_encoder == "libx264" { 25 } else { 12 };
                    let deadline = Instant::now() + Duration::from_secs(timeout);
                    while !cast_ready(&master) && Instant::now() < deadline && hls.is_alive() {
                        if self.cancelled.load(Ordering::Acquire) {return Err("Cancelled".to_owned());}
                        hls.wait_for_next_segment(Duration::from_millis(50));
                    }
                    if cast_ready(&master) { Ok(hls) } else {
                        Err(if hls.is_alive() {
                            "Video preparation timed out. Try a lower resolution.".into()
                        } else {
                            "Couldn’t encode this video. Check the file and subtitle track.".into()
                        })
                    }
                };
                let mut result = start(&plan);
                if self.cancelled.load(Ordering::Acquire) {return;}
                if result.is_err() && (plan.mode == CastRouteMode::RemuxAudio || plan.ffmpeg_encoder != "libx264") && caps.x264 {
                    plan.mode = CastRouteMode::HlsTranscode;
                    plan.ffmpeg_encoder = "libx264";
                    plan.encoder_label = "CPU (x264 fallback)".into();
                    plan.nvdec = false;
                    plan.hevc_hw = false;
                    result = start(&plan);
                }
                match result {
                    Ok(hls) => {
                        self.active_offset_secs = begin;
                        let hls_dir = hls.output_dir.clone();
                        // A superseded CPU job must not keep encoding after a seek.
                        self.hls_prev = self.hls.take().filter(|old| old.progress.lock().finished);
                        self.hls = Some(Arc::clone(&hls));
                        if let Some(ref st) = self.server_state {
                            let mut g = st.write();
                            g.session_token.clone_from(&session_id);
                            g.hls_dir = Some(hls_dir);
                            g.hls_session = Some(Arc::clone(&hls));
                            g.subtitle_source = sub_spec;
                        }
                        let url = format!(
                            "http://{lan_ip}:{}/hls/{}/master.m3u8",
                            self.server_port, session_id
                        );
                        (url, "application/vnd.apple.mpegurl".to_string())
                    }
                    Err(err) => {
                        self.set_error(&err);
                        return;
                    }
                }
                }
            }
        };

        let title = probe
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Valor Video".into());

        {
            let mut snap = self.snapshot.write();
            snap.stage = CastPrepStage::Connecting;
            snap.stream_url = None; // Keep receiver access tokens out of UI snapshots.
            snap.route_mode = plan.mode;
            snap.encoder_label = plan.encoder_label.clone();
            snap.duration_secs = probe.duration_secs;
            snap.position_secs = start_secs;
            snap.audio_tracks = probe.audio_tracks.clone();
            snap.subtitle_tracks = probe.subtitle_tracks.clone();
            snap.selected_audio = self.active_audio_idx;
            snap.selected_subtitle = self.active_sub_idx;
            snap.burned_subtitles = plan.burn_subtitles;
            snap.notice = Some(plan.reason.clone());
            snap.error = None;
            let src_codec = probe
                .video
                .as_ref()
                .map(|v| v.codec.to_ascii_uppercase())
                .unwrap_or_default();
            let src_hdr = probe.video.as_ref().is_some_and(|v| v.is_hdr);
            let src_h = probe.video.as_ref().map(|v| v.height).unwrap_or(0);
            snap.source_codec = src_codec.clone();
            snap.source_is_hdr = src_hdr;
            snap.output_height = plan.scale_height.unwrap_or(src_h);
            snap.output_codec = if plan.mode == CastRouteMode::HlsTranscode {
                "H.264".to_string()
            } else {
                src_codec
            };
            snap.tone_mapped_sdr = plan.force_sdr && src_hdr;
            snap.output_is_hdr = src_hdr && !plan.force_sdr;
            snap.output_bitrate_mbps = plan.max_bitrate_mbps;
        }

        if self.cancelled.load(Ordering::Acquire) {return;}
        let res = match device.protocol {
            CastProtocol::Dlna => {
                if let Some(ref ctrl) = device.av_transport_url {
                    dlna::set_av_transport_uri(
                        ctrl,
                        &stream_url,
                        &title,
                        &mime,
                        subtitle_url.as_deref(),
                    )
                    .and_then(|_| dlna::play(ctrl))
                    .map(|_| {
                        if plan.mode == CastRouteMode::DirectPlay && start_secs > 1.0 {
                            let _ = dlna::seek(ctrl, start_secs);
                        }
                    })
                } else {
                    Err("DLNA device has no AVTransport control URL.".into())
                }
            }
            CastProtocol::Chromecast => ChromecastClient::connect(&device.ip, device.port)
                .and_then(|mut cc| {
                    cc.load_media(
                        &stream_url,
                        &mime,
                        &title,
                        if plan.mode == CastRouteMode::DirectPlay {
                            start_secs
                        } else {
                            0.0
                        },
                        subtitle_url.as_deref(),
                    )?;
                    self.chromecast = Some(cc);
                    Ok(())
                }),
            CastProtocol::Roku => {
                let fmt = if plan.mode == CastRouteMode::DirectPlay {
                    probe.container.as_str()
                } else {
                    "hls"
                };
                roku::roku_play_media(
                    &device.ip,
                    device.port,
                    &stream_url,
                    &title,
                    fmt,
                    subtitle_url.as_deref(),
                )
            }
            CastProtocol::AirPlay => {
                let frac = if probe.duration_secs > 0.0 && plan.mode == CastRouteMode::DirectPlay {
                    start_secs / probe.duration_secs
                } else {
                    0.0
                };
                let result = roku::airplay_play(&device.ip, device.port, &stream_url, frac);
                self.airplay_sent = result.is_ok();
                result
            }
            CastProtocol::WebReceiver => Err("Choose a supported cast device.".into()),
        };

        match res {
            Ok(()) => {
                let mut snap = self.snapshot.write();
                if device.protocol == CastProtocol::AirPlay {
                    self.airplay_last_status = Instant::now();
                    snap.stage = CastPrepStage::Buffering;
                } else {
                    snap.stage = CastPrepStage::Playing;
                }
            }
            Err(err) => {
                self.set_error(&err);
            }
        }
    }

    fn tick(&mut self) {
        if self.cancelled.load(Ordering::Acquire) {return;}
        // Feed the throttle: playhead (absolute) vs encoded frontier.
        // Suspends ffmpeg while >60s ahead; resumes below 30s ahead.
        if let Some(ref hls) = self.hls {
            let pos = self.snapshot.read().position_secs;
            if pos > 0.0 {
                hls.set_playhead_secs(pos);
            }
            hls.apply_throttle();
        }
        if let Some(ref hls) = self.hls {
            let percent = hls.progress.lock().percent;
            let previous = self.snapshot.read().transcode_percent;
            if (previous - percent).abs() >= 0.5 || (percent == 100.0 && previous != percent) {
                self.snapshot.write().transcode_percent = percent;
            }
        }
        if let Some(ref hls) = self.hls {
            if !hls.is_alive() {
                if let Some(err) = hls.error_text() {
                    let stage = self.snapshot.read().stage;
                    if matches!(stage, CastPrepStage::Transcoding | CastPrepStage::Buffering | CastPrepStage::Connecting) {
                        self.set_error(&format!("Transcoding failed: {err}"));
                    }
                }
            }
        }
        let Some(ref dev) = self.active_device else { return };
        let stage = self.snapshot.read().stage;
        let Some(interval) = status_interval(stage) else { return };
        if self.last_poll.elapsed() < interval { return; }
        self.last_poll = Instant::now();
        match dev.protocol {
            CastProtocol::AirPlay => {
                if let Some((position,duration)) = roku::airplay_position(&dev.ip,dev.port) {
                    let mut snap = self.snapshot.write();
                    let pos = self.active_offset_secs + position;
                    if stage != CastPrepStage::Buffering || (pos-snap.position_secs).abs()>0.05 {
                        self.airplay_last_status = Instant::now();
                        snap.position_secs = pos;
                        if snap.duration_secs <= 0. {snap.duration_secs = self.active_offset_secs + duration;}
                        if stage != CastPrepStage::Paused {snap.stage = CastPrepStage::Playing;}
                    }
                }
                if self.airplay_last_status.elapsed() > Duration::from_secs(18) {
                    self.set_error("AirPlay did not confirm playback. Check the Mac’s AirPlay permissions.");
                }
            }
            CastProtocol::Dlna => {
                if let Some(ref ctrl) = dev.av_transport_url {
                    if let Some((pos, dur)) = dlna::get_position_info(ctrl) {
                        let mut snap = self.snapshot.write();
                        snap.position_secs = self.active_offset_secs + pos;
                        if dur > 0.0 && snap.duration_secs <= 0.0 {
                            snap.duration_secs = dur;
                        }
                    }
                    if let Some(tstate) = dlna::get_transport_state(ctrl) {
                        let mut snap = self.snapshot.write();
                        match tstate.as_str() {
                            "PLAYING" => snap.stage = CastPrepStage::Playing,
                            "PAUSED_PLAYBACK" => snap.stage = CastPrepStage::Paused,
                            "TRANSITIONING" => snap.stage = CastPrepStage::Buffering,
                            _ => {}
                        }
                    }
                }
            }
            CastProtocol::Chromecast => {
                if let Some(ref mut cc) = self.chromecast {
                    if let Some((pos, dur, pstate)) = cc.poll_status() {
                        let mut snap = self.snapshot.write();
                        snap.position_secs = self.active_offset_secs + pos;
                        if dur > 0.0 && snap.duration_secs <= 0.0 {
                            snap.duration_secs = dur;
                        }
                        match pstate.as_str() {
                            "PLAYING" => snap.stage = CastPrepStage::Playing,
                            "PAUSED" => snap.stage = CastPrepStage::Paused,
                            "BUFFERING" => snap.stage = CastPrepStage::Buffering,
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn stop_active_transport(&mut self) {
        if let Some(ref st) = self.server_state {
            let mut g = st.write();
            g.session_token.clear();
            g.subtitle_source = None;
            g.media_path = None;
            g.hls_dir = None;
            g.hls_session = None;
        }
        if let Some(ref mut cc) = self.chromecast.take() {
            let _ = cc.stop();
        }
        if let Some(ref dev) = self.active_device {
            match dev.protocol {
                CastProtocol::Dlna => {
                    if let Some(ref ctrl) = dev.av_transport_url {
                        let _ = dlna::stop(ctrl);
                    }
                }
                CastProtocol::AirPlay if self.airplay_sent => {
                    self.airplay_sent = false;
                    let _ = roku::airplay_stop(&dev.ip, dev.port);
                }
                CastProtocol::Roku => {
                    let _ = roku::roku_keypress(&dev.ip, dev.port, "Home");
                }
                _ => {}
            }
        }
    }

    fn set_error(&self, msg: &str) {
        let mut snap = self.snapshot.write();
        snap.stage = CastPrepStage::Error;
        snap.error = Some(msg.to_string());
    }
}

fn pick_track_index(tracks: &[CastTrackInfo], pref_lang: &str) -> Option<usize> {
    if tracks.is_empty() {
        return None;
    }
    let p = pref_lang.trim().to_ascii_lowercase();
    if p.is_empty() || p == "auto" {
        return Some(0);
    }
    tracks
        .iter()
        .position(|t| {
            let l = t.language.to_ascii_lowercase();
            l == p || l.starts_with(&p) || p.starts_with(&l)
        })
        .or(Some(0))
}

pub(crate) fn cast_ready(master: &std::path::Path) -> bool {
    let Ok(list) = fs::read_to_string(master) else {
        return false;
    };
    let Some(segment) = list
        .lines()
        .find(|line| !line.starts_with('#') && !line.is_empty())
    else {
        return false;
    };
    segment.starts_with("seg_")
        && (segment.ends_with(".ts") || (segment.ends_with(".m4s")
            && list.contains("#EXT-X-MAP:URI=\"init.mp4\"")
            && master.with_file_name("init.mp4").metadata().is_ok_and(|m| m.len() > 0)))
        && !segment.contains(['/', '\\'])
        && master
            .with_file_name(segment)
            .metadata()
            .is_ok_and(|m| m.len() > 0)
}

fn retain_receivers(devices: &mut Vec<CastDevice>) {
    devices.retain(|d| d.protocol != CastProtocol::WebReceiver && d.id != "web-receiver");
}

fn cache_file_path() -> PathBuf {
    valor_data_root()
        .join("cast_devices.json")
}

/// Cross-platform app data root (was %LOCALAPPDATA%-only, so on macOS this
/// fell back to /tmp and lost the device cache every reboot).
pub fn valor_data_root() -> PathBuf {
    if let Ok(x) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(x).join("valor").join("Valor");
    }
    if cfg!(target_os = "macos") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("com.valor.Valor");
        }
    }
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(x).join("valor");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local").join("share").join("valor");
    }
    std::env::temp_dir().join("valor-data")
}

fn load_device_cache() -> Vec<CastDevice> {
    let p = cache_file_path();
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<CastDevice>>(&s).ok())
        .unwrap_or_default()
}

fn save_device_cache(devices: &[CastDevice]) {
    let p = cache_file_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let cacheable: Vec<&CastDevice> = devices
        .iter()
        .filter(|d| d.id != "web-receiver")
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&cacheable) {
        let _ = fs::write(p, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Set VALOR_CAST_TEST_FILE to a multitrack video with two audio and two text tracks"]
    fn cast_multitrack_playlist() {
        let file = PathBuf::from(std::env::var_os("VALOR_CAST_TEST_FILE").unwrap());
        let probe = probe_media(&file, 0., &[]);
        assert!(probe.audio_tracks.len() >= 2 && probe.subtitle_tracks.len() >= 2);
        let server = LocalVideoServer::start().unwrap();
        let get = |path: &str| {
            use std::io::{Read, Write};
            let mut s = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\n").unwrap();
            std::thread::sleep(Duration::from_millis(10));
            s.write_all(b"Host: localhost\r\nConnection: close\r\n\r\n")
                .unwrap();
            let mut bytes = vec![];
            s.read_to_end(&mut bytes).unwrap();
            bytes
        };
        for path in ["/", "/receiver", "/receiver/report", "/receiver/status"] {
            assert!(get(path).starts_with(b"HTTP/1.1 404"));
        }
        for enc in ["software", "auto"] {
            let prefs = CastPreferences {
                preferred_encoder: enc.into(),
                max_height: 480,
                ..Default::default()
            };
            let plan = plan_cast_route(
                &probe,
                CastProtocol::Chromecast,
                1,
                Some(0),
                &prefs,
                &crate::transcode::encoders_for(&prefs),
            );
            let id = format!("qa-{}-{enc}", std::process::id());
            let hls = HlsTranscodeSession::start_with_cache(
                &file,
                &id,
                2.,
                probe.duration_secs,
                &plan,
                &Default::default(),
            )
            .unwrap();
            let master = hls.output_dir.join("master.m3u8");
            let started = Instant::now();
            while !cast_ready(&master) && started.elapsed() < Duration::from_secs(15) && hls.is_alive()
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(cast_ready(&master), "{:?}", hls.error_text());
            eprintln!("{} ready in {:?}", plan.ffmpeg_encoder, started.elapsed());
            {
                let mut s = server.state.write();
                s.hls_dir = Some(hls.output_dir.clone());
                s.hls_session = Some(hls.clone());
            }
            let playlist = String::from_utf8(get(&format!("/hls/{id}/master.m3u8"))).unwrap();
            assert!(playlist.contains("#EXTINF"));
            let segment = playlist.lines().find(|l| l.ends_with(".ts")).unwrap();
            let data = get(&format!("/hls/{id}/{segment}"));
            assert!(data.starts_with(b"HTTP/1.1 200") && data.len() > 1024);
            let output = std::process::Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "stream=codec_type,channels",
                    "-of",
                    "json",
                ])
                .arg(hls.output_dir.join(segment))
                .output()
                .unwrap();
            let tracks = serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap();
            let audio = tracks["streams"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|t| t["codec_type"] == "audio")
                .collect::<Vec<_>>();
            assert_eq!(audio.len(), 1);
            assert_eq!(audio[0]["channels"], 2);
        }
    }

    #[test]
    fn stale_browser_devices_are_removed() {
        let mut list = vec![
            manual_device("192.0.2.1", None, CastProtocol::WebReceiver),
            manual_device("192.0.2.2", None, CastProtocol::AirPlay),
        ];
        retain_receivers(&mut list);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].protocol, CastProtocol::AirPlay);
    }

    #[test]
    fn cancel_hides_late_worker_updates_and_invalidates_preparation() {
        let (tx,rx) = mpsc::channel();
        let manager = CastManager {
            tx, current: Arc::new(parking_lot::Mutex::new(Arc::new(AtomicBool::new(false)))),
            snapshot: Arc::new(RwLock::new(CastSnapshot::default())),
            devices: Default::default(), encoders: Default::default(), server_port:Default::default(),
        };
        let attempt = manager.new_attempt();
        let mut busy = manager.snapshot.write();
        busy.stage = CastPrepStage::Transcoding;
        assert!(manager.try_snapshot().is_none());
        manager.disconnect();
        assert_eq!(manager.try_snapshot().unwrap().stage, CastPrepStage::Idle);
        drop(busy);
        assert!(attempt.load(Ordering::Acquire));
        assert!(matches!(rx.try_recv(),Ok(WorkerCmd::Disconnect)));
        manager.snapshot.write().stage = CastPrepStage::Playing;
        assert_eq!(manager.snapshot().stage,CastPrepStage::Idle);
        assert!(!manager.new_attempt().load(Ordering::Acquire));
    }

    #[test]
    fn status_polling_tracks_playback_activity() {
        assert_eq!(status_interval(CastPrepStage::Buffering), Some(Duration::from_secs(1)));
        assert_eq!(status_interval(CastPrepStage::Playing), Some(Duration::from_secs(2)));
        assert_eq!(status_interval(CastPrepStage::Paused), Some(Duration::from_secs(6)));
        assert_eq!(status_interval(CastPrepStage::Connecting), None);
    }

    #[test]
    fn picks_preferred_track_language() {
        let tracks = vec![
            CastTrackInfo {
                index: 0,
                kind: "audio".into(),
                language: "jpn".into(),
                title: "Japanese".into(),
                codec: "aac".into(),
                is_image: false,
                external_path: None,
            },
            CastTrackInfo {
                index: 1,
                kind: "audio".into(),
                language: "eng".into(),
                title: "English".into(),
                codec: "aac".into(),
                is_image: false,
                external_path: None,
            },
        ];
        assert_eq!(pick_track_index(&tracks, "eng"), Some(1));
        assert_eq!(pick_track_index(&tracks, "auto"), Some(0));
    }
}

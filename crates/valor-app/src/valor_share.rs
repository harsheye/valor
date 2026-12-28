#[path = "share_compat.rs"]
mod compat;
#[path = "share_companion.rs"]
mod companion;
#[path = "share_progress.rs"]
mod progress;
#[path = "share_runtime.rs"]
mod runtime;
#[path = "share_changes.rs"]
pub(crate) mod changes;

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use base64::Engine as _;
use ring::{
    aead, agreement, hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use valor_core::models::{MediaCategory, MediaItem, PeerMetadata, PlaybackPosition};
use valor_core::settings::{ValorShareRule, ValorShareSettings};

pub const VALOR_DISCOVERY_PORT: u16 = 9473;
const VALOR_DISCOVER_MAGIC: &[u8] = b"VALOR_DISCOVER_V1";
const DISCOVERY_GROUP: std::net::Ipv4Addr = std::net::Ipv4Addr::new(239, 255, 94, 73);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValorRemoteItemDto {
    pub fingerprint: String,
    pub title: String,
    pub kind: String,
    #[serde(default)]
    pub media_kind: Option<String>,
    #[serde(default)]
    pub episode_title: Option<String>,
    pub folder: String,
    pub series_name: Option<String>,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    pub year: Option<u32>,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub rule_label: String,
    pub stream_path: String,
    pub thumb_path: String,
    pub position_secs: f64,
    pub completed: bool,
    // Nerdy/file-info fields (first thing the client asks for before
    // resolving any stream). defaulted for wire compat.
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub tmdb_id: Option<u64>,
    #[serde(default)]
    pub imdb_id: Option<String>,
    #[serde(default)]
    pub tvdb_id: Option<u64>,
    #[serde(default)]
    pub is_hdr: Option<bool>,
    #[serde(default)]
    pub bit_depth: Option<u8>,
    #[serde(default)]
    pub audio_languages: Vec<String>,
    #[serde(default)]
    pub subtitle_languages: Vec<String>,
    #[serde(default)]
    pub bitrate_kbps: Option<u64>,
    #[serde(default)]
    pub container: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub tmdb_rating: Option<f32>,
    #[serde(default)]
    pub direct_stream_path: Option<String>,
    #[serde(default)]
    pub hls_stream_path: Option<String>,
    #[serde(default)]
    pub quality_ladder: Vec<String>,
    #[serde(default)]
    pub detail_path: Option<String>,
    #[serde(default)]
    pub updated_age_seconds: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValorDiscoveryReply {
    #[serde(default)]
    pub instance_id: String,
    pub name: String,
    pub port: u16,
    pub open_count: usize,
    pub protected_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPlayRoom {
    pub room_code: String,
    pub host_name: String,
    pub title: String,
    pub media_fp: String,
    pub stream_path: String,
    pub position_secs: f64,
    pub is_playing: bool,
    pub updated_at_ms: i64,
    pub participants: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPlayInviteDto {
    pub from_name: String,
    pub host_base_url: String,
    pub room_code: String,
    pub title: String,
    pub stream_path: String,
    pub position_secs: f64,
}

#[derive(Clone)]
pub struct ValorSession {
    pub authorized_rule_ids: Vec<String>,
    pub aead_key: [u8; 32],
    pub expires_at: i64,
    catalog: Arc<Mutex<PeerCatalog>>,
    companion_nonces: Arc<Mutex<std::collections::HashSet<String>>>,
}

#[derive(Default)]
struct PeerCatalog {
    revision: String,
    versions: HashMap<String, (u64, String)>,
    last_poll: Option<std::time::Instant>,
}

pub struct ShareHlsSession {
    pub title: String,
    pub encoder_label: String,
    pub dir: PathBuf,
    pub fingerprint: String,
    pub height: u32,
    pub begin_secs: f64,
    pub handle: Arc<valor_cast::transcode::HlsTranscodeSession>,
    pub started: std::time::Instant,
    /// True when this session is the multi-rendition ABR ladder (fMP4).
    pub abr: bool,
    pub last_access: std::time::Instant,
    pub profile: String,
    rule: ValorShareRule,
    access_until: i64,
    prepared_until:Option<f64>,
    _temporary: Option<tempfile::TempDir>,
    viewers: Viewers,
    cpu: bool,
    encoder: &'static str,
    contexts: usize,
    pace: runtime::Pace,
}

// A desktop sends its random viewer id on every stream open. Keep the
// normal idle timeout for browsers and older peers that cannot signal a
// switch. A viewer id is never used to authorize a media request.
#[derive(Default)]
struct Viewers {
    desktop: std::collections::HashSet<u128>,
    anonymous: bool,
}

impl Viewers {
    fn join(&mut self, viewer: Option<u128>) {
        if let Some(id) = viewer { self.desktop.insert(id); }
        else { self.anonymous = true; }
    }

    fn abandoned(&self) -> bool {
        !self.anonymous && self.desktop.is_empty()
    }
}

const MAX_HLS_ENCODERS: usize = 6;
const SHARE_WORKERS: usize = 12;

fn detach_viewer(map: &mut HashMap<String, ShareHlsSession>, viewer: u128) {
    for session in map.values_mut() {
        session.viewers.desktop.remove(&viewer);
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct LibraryMatch {
    pub details: SharedDetails,
    pub metadata: PeerMetadata,
    pub title: String,
    pub series: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_title: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct SharedDetails {
    pub overview: String,
    pub episode_overview: String,
    pub certification: String,
    pub imdb: Option<String>,
    pub directors: Vec<String>,
    pub cast: Vec<(String,String)>,
    pub genres: Vec<String>,
    pub rating: f32,
}

impl LibraryMatch {
    fn wire_kind(&self) -> &'static str {
        match self.metadata.category {
            MediaCategory::Series => "Episode",
            MediaCategory::Movie => "Movie",
            MediaCategory::OtherMedia => "Video",
        }
    }

    fn media_kind(&self) -> &'static str {
        if self.metadata.category == MediaCategory::Series { "Series" } else { self.wire_kind() }
    }
}

pub type ActiveStreamDetail = (String, String, u32, String, std::time::Instant);

pub struct ValorShareSnapshot {
    bridge: companion::Bridge,
    library_roots: Vec<PathBuf>,
    matches: HashMap<String, LibraryMatch>,
    pub settings: ValorShareSettings,
    pub items: Vec<MediaItem>,
    index: HashMap<String, usize>,
    file_rules: HashMap<String, usize>,
    revision: u64,
    item_versions: HashMap<String, u64>,
    counts: Mutex<Option<(String, usize, usize)>>,
    pub positions: HashMap<String, PlaybackPosition>,
    pub telemetry: HashMap<String, valor_core::models::MediaTelemetry>,
    pub thumb_dir: Option<PathBuf>,
    compat: Mutex<compat::State>,
    pub sessions: HashMap<String, ValorSession>,
    pub hmac_secret: [u8; 32],
    pub sync_rooms: HashMap<String, SyncPlayRoom>,
    pub pending_invites: Vec<SyncPlayInviteDto>,
    stream_opens: Arc<AtomicUsize>,
    cpu_pipes: Arc<AtomicUsize>,
    archives: Arc<runtime::Archives>,
    pub active_streams: Arc<AtomicUsize>,
    pub bytes_sent: Arc<AtomicU64>,
    pub recent_clients: Arc<Mutex<HashMap<String, i64>>>,
    pub rate_window: Arc<Mutex<std::collections::VecDeque<(std::time::Instant, u64)>>>,
    pub active_stream_detail: Arc<Mutex<Option<ActiveStreamDetail>>>,
    /// Live Valor Share HLS transcode sessions by session id. Guest
    /// players get `.../stream/<fp>?t&quality` → redirect to
    /// `/api/valor/hls/<id>/master.m3u8`; segments are disk-cached.
    pub hls_sessions: Arc<Mutex<HashMap<String, ShareHlsSession>>>,
    #[cfg(test)]
    segment_dir: tempfile::TempDir,
}

#[derive(Debug, Clone, Default)]
pub struct ValorShareStats {
    pub clients_connected: usize,
    pub active_streams: usize,
    pub bytes_sent: u64,
    pub outgoing_mbps: f32,
    pub active_stream_detail: Option<(String, String, u32, String)>,
}

impl Default for ValorShareSnapshot {
    fn default() -> Self {
        let mut hmac_secret = [0u8; 32];
        let _ = SystemRandom::new().fill(&mut hmac_secret);
        Self {
            bridge: Default::default(),
            settings: ValorShareSettings::default(),
            items: Vec::new(),
            index: HashMap::new(),
            file_rules: HashMap::new(),
            revision: 0,
            library_roots: Vec::new(),
            matches: HashMap::new(),
            item_versions: HashMap::new(),
            counts: Default::default(),
            positions: HashMap::new(),
            telemetry: HashMap::new(),
            thumb_dir: None,
            compat: Mutex::default(),
            sessions: HashMap::new(),
            hmac_secret,
            sync_rooms: HashMap::new(),
            pending_invites: Vec::new(),
            stream_opens: Default::default(),
            cpu_pipes: Default::default(),
            archives: Default::default(),
            active_streams: Arc::new(AtomicUsize::new(0)),
            bytes_sent: Arc::new(AtomicU64::new(0)),
            recent_clients: Arc::new(Mutex::new(HashMap::new())),
            rate_window: Arc::new(Mutex::new(std::collections::VecDeque::new())),
            active_stream_detail: Arc::new(Mutex::new(None)),
            hls_sessions: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(test)]
            segment_dir: tempfile::tempdir().unwrap(),
        }
    }
}

pub type HandshakeStore = Arc<Mutex<HashMap<String, (agreement::EphemeralPrivateKey, i64)>>>;

pub struct ValorShareManager {
    snapshot: Arc<RwLock<ValorShareSnapshot>>,
    handshakes: HandshakeStore,
    running_port: Option<u16>,
    shutdown: Option<Arc<AtomicBool>>,
    pub listen_url: Option<String>,
    pub listen_urls: Vec<String>,
    pub last_error: Option<String>,
}

impl ValorShareManager {
    pub fn new() -> Self {
        let thumb_dir = directories::ProjectDirs::from("com", "valor", "Valor")
            .map(|d| d.cache_dir().join("thumbnails"));
        Self {
            snapshot: Arc::new(RwLock::new(ValorShareSnapshot {
                thumb_dir,
                ..Default::default()
            })),
            handshakes: Arc::new(Mutex::new(HashMap::new())),
            running_port: None,
            shutdown: None,
            listen_url: None,
            listen_urls: Vec::new(),
            last_error: None,
        }
    }

    pub fn set_library_roots(&self, roots: Vec<PathBuf>) {
        let mut snap = self.snapshot.write();
        if snap.library_roots != roots {
            snap.library_roots = roots;
            snap.revision = snap.revision.wrapping_add(1);
            let revision = snap.revision;
            for version in snap.item_versions.values_mut() {
                *version = revision;
            }
        }
    }

    pub fn update_data(
        &mut self,
        settings: &ValorShareSettings,
        items: &[MediaItem],
        positions: &HashMap<String, PlaybackPosition>,
    ) {
        self.update_data_with_telemetry(settings, items, positions, &std::collections::HashMap::new());
    }

    pub fn update_data_with_telemetry(
        &mut self,
        settings: &ValorShareSettings,
        items: &[MediaItem],
        positions: &HashMap<String, PlaybackPosition>,
        telemetry: &HashMap<String, valor_core::models::MediaTelemetry>,
    ) {
        self.update_catalog(settings, items, positions, telemetry, HashMap::new());
    }

    pub(crate) fn update_catalog(
        &mut self,
        settings: &ValorShareSettings,
        items: &[MediaItem],
        positions: &HashMap<String, PlaybackPosition>,
        telemetry: &HashMap<String, valor_core::models::MediaTelemetry>,
        matches: HashMap<String, LibraryMatch>,
    ) {
        if !settings.enabled {
            self.stop();
            let mut snap = self.snapshot.write();
            if snap.settings.enabled {
                *snap.compat.lock() = Default::default();
                snap.items.clear();
                snap.index.clear();
                snap.file_rules.clear();
                snap.item_versions.clear();
                snap.matches.clear();
                snap.positions.clear();
                snap.telemetry.clear();
                snap.sessions.clear();
                snap.revision = snap.revision.wrapping_add(1);
            }
            snap.settings = settings.clone();
            return;
        }
        let local = items.iter().filter(|it| !it.is_missing
            && !it.file_path.starts_with("http://") && !it.file_path.starts_with("https://"));
        // A change to playback history should not clone every title, path
        // and thumbnail in the library. Only local items affect the feed.
        let same_catalog = {
            let snap = self.snapshot.read();
            snap.settings == *settings && snap.items.iter().eq(local.clone())
        };
        if same_catalog {
            let changed = {
                let snap = self.snapshot.read();
                snap.index.keys().filter(|fp|
                    snap.positions.get(*fp) != positions.get(*fp) ||
                    snap.telemetry.get(*fp) != telemetry.get(*fp) || snap.matches.get(*fp) != matches.get(*fp)
                ).cloned().collect::<Vec<_>>()
            };
            if !changed.is_empty() {
                let mut snap = self.snapshot.write();
                let revision = snap.revision.wrapping_add(1);
                for fp in changed {
                    if let Some(value) = positions.get(&fp) {
                        snap.positions.insert(fp.clone(), value.clone());
                    } else {
                        snap.positions.remove(&fp);
                    }
                    if let Some(value) = telemetry.get(&fp) {
                        snap.telemetry.insert(fp.clone(), value.clone());
                    } else {
                        snap.telemetry.remove(&fp);
                    }
                    snap.item_versions.insert(fp, revision);
                }
                snap.matches = matches;
                snap.revision = revision;
            }
        } else {
            let items: Vec<_> = local.cloned().collect();
            let index: HashMap<_, _> = items.iter().enumerate().map(|(i, item)| (item.fingerprint.clone(), i)).collect();
            let positions: HashMap<_, _> = positions.iter().filter(|(fp, _)| index.contains_key(*fp))
                .map(|(fp, v)| (fp.clone(), v.clone())).collect();
            let telemetry: HashMap<_, _> = telemetry.iter().filter(|(fp, _)| index.contains_key(*fp))
                .map(|(fp, v)| (fp.clone(), v.clone())).collect();
            let snap = self.snapshot.read();
            let revision = snap.revision.wrapping_add(1);
            let config_changed = snap.settings != *settings;
            let versions = items.iter().map(|it| {
                let fp = &it.fingerprint;
                let same = !config_changed && snap.index.get(fp).and_then(|&i| snap.items.get(i)) == Some(it)
                    && snap.positions.get(fp) == positions.get(fp) && snap.telemetry.get(fp) == telemetry.get(fp) && snap.matches.get(fp) == matches.get(fp);
                let version = if same { snap.item_versions.get(fp).copied().unwrap_or(revision) } else { revision };
                (fp.clone(), version)
            }).collect();
            drop(snap);
            let mut snap = self.snapshot.write();
            if snap.settings.rules != settings.rules || !settings.client_compatibility {
                *snap.compat.lock() = Default::default();
            }
            if snap.settings.rules != settings.rules {
                snap.sessions.clear();
                // Retire old capability URLs immediately, even if a rule is later restored.
                let retired=std::mem::take(&mut *snap.hls_sessions.lock());
                if !retired.is_empty(){
                    std::thread::spawn(move||drop(retired));
                }
                // Revoke previously signed media URLs when the access policy changes.
                ring::rand::SecureRandom::fill(&SystemRandom::new(), &mut snap.hmac_secret)
                    .expect("system random source unavailable");
            }
            snap.settings = settings.clone();
            snap.revision = revision;
            snap.file_rules = file_rule_index(settings, &items);
            snap.index = index;
            snap.item_versions = versions;
            snap.items = items;
            snap.positions = positions;
            snap.telemetry = telemetry;
            snap.matches = matches;
        }

        let now_unix = chrono::Utc::now().timestamp();
        let has_active_rule = settings.rules.iter().any(|r| r.is_active_at(now_unix));
        let has_sync_room = !self.snapshot.read().sync_rooms.is_empty();
        if settings.private_sharing && !has_active_rule && !has_sync_room {
            self.stop();
            return;
        }

        // Loopback tests can ask the OS for a free port without a probe/rebind race.
        let desired_port = if cfg!(test) && settings.port == 0 { 0 } else { settings.port.max(1024) };
        if self.running_port != Some(desired_port) {
            self.stop();
            match start_share_server(
                desired_port,
                Arc::clone(&self.snapshot),
                Arc::clone(&self.handshakes),
            ) {
                Ok((stop_flag, desired_port)) => {
                    self.shutdown = Some(stop_flag);
                    self.running_port = Some(desired_port);
                    // Populate the same process-wide cache used by stream opens.
                    // Explicit CPU preferences skip hardware initialization.
                    if has_active_rule && settings.allow_transcoding {
                        let prefs = share_prefs(settings, settings.max_stream_height);
                        let _ = std::thread::Builder::new()
                            .name("share-encoder-probe".into())
                            .spawn(move || {
                                valor_cast::transcode::encoders_for(&prefs);
                            });
                    }
                    changes::announce(settings);
                    let urls = detect_local_lan_urls(desired_port);
                    self.listen_url = urls.first().cloned().or_else(|| {
                        let lan = detect_local_lan_ip();
                        Some(format!("http://{lan}:{desired_port}"))
                    });
                    self.listen_urls = urls;
                    self.last_error = None;
                }
                Err(err) => {
                    self.listen_url = None;
                    self.listen_urls.clear();
                    self.last_error = Some(err);
                }
            }
        }
    }

    pub fn refresh_lan_urls(&mut self, interfaces: &[(std::net::Ipv4Addr, std::net::Ipv4Addr)]) {
        if let Some(port) = self.running_port {
            self.listen_urls = interfaces.iter().map(|(ip, _)| format!("http://{ip}:{port}")).collect();
            self.listen_url = self.listen_urls.first().cloned();
        }
    }

    pub fn stop(&mut self) {
        if self.running_port.is_some() { changes::announce(&self.snapshot.read().settings); }
        if let Some(flag) = self.shutdown.take() {
            flag.store(true, Ordering::SeqCst);
            if let Some(port) = self.running_port {
                let _ = TcpStream::connect_timeout(
                    &SocketAddr::from(([127, 0, 0, 1], port)),
                    Duration::from_millis(80),
                );
            }
        }
        if self.running_port.is_some() {
            let mut snap = self.snapshot.write();
            *snap.compat.lock() = Default::default();
            snap.bridge = Default::default();
            snap.archives = Default::default();
            let old = std::mem::take(&mut *snap.hls_sessions.lock());
            drop(snap);
            drop(old);
        }
        self.running_port = None;
        self.listen_url = None;
        self.listen_urls.clear();
    }

    pub fn upsert_sync_room(&self, room: SyncPlayRoom) {
        let mut snap = self.snapshot.write();
        snap.sync_rooms.insert(room.room_code.clone(), room);
    }

    pub fn get_sync_room(&self, room_code: &str) -> Option<SyncPlayRoom> {
        self.snapshot.read().sync_rooms.get(room_code).cloned()
    }

    pub fn take_pending_invites(&self) -> Vec<SyncPlayInviteDto> {
        let mut snap = self.snapshot.write();
        std::mem::take(&mut snap.pending_invites)
    }

    pub fn stats(&self) -> ValorShareStats {
        let now_unix = chrono::Utc::now().timestamp();
        let snap = self.snapshot.read();
        let recent_count = {
            let mut rc = snap.recent_clients.lock();
            rc.retain(|_, ts| now_unix - *ts <= 15);
            rc.len()
        };
        let detail = {
            let mut d = snap.active_stream_detail.lock();
            if let Some((ref title, ref client, h, ref enc, ts)) = *d {
                if snap.active_streams.load(Ordering::Relaxed) > 0 || ts.elapsed() <= Duration::from_secs(15) {
                    Some((title.clone(), client.clone(), h, enc.clone()))
                } else {
                    *d = None;
                    None
                }
            } else {
                None
            }
        };
        let raw_active = snap.active_streams.load(Ordering::Relaxed);
        let viewers = snap.hls_sessions.lock().values()
            .filter(|s| s.last_access.elapsed() < Duration::from_secs(15))
            .map(|s| s.viewers.desktop.len() + usize::from(s.viewers.anonymous))
            .sum::<usize>();
        let active_streams = raw_active.max(viewers).max(usize::from(detail.is_some()));
        let bytes_now = snap.bytes_sent.load(Ordering::Relaxed);
        let mbps = {
            let mut w = snap.rate_window.lock();
            let now = std::time::Instant::now();
            let cutoff = now.checked_sub(Duration::from_secs(3)).unwrap_or(now);
            while let Some(front) = w.front() {
                if front.0 < cutoff {
                    w.pop_front();
                } else {
                    break;
                }
            }
            w.push_back((now, bytes_now));
            let (t0, b0) = *w.front().unwrap_or(&(now, bytes_now));
            let secs = now.duration_since(t0).as_secs_f64();
            if secs > 0.2 && bytes_now >= b0 {
                ((bytes_now - b0) as f64 * 8.0 / secs / 1_000_000.0) as f32
            } else {
                0.0
            }
        };
        ValorShareStats {
            clients_connected: recent_count,
            active_streams,
            bytes_sent: bytes_now,
            outgoing_mbps: mbps,
            active_stream_detail: detail,
        }
    }
}

impl Default for ValorShareManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ValorShareManager {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn detect_local_lan_ip() -> String {
    valor_core::net::detect_primary_lan_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

pub fn detect_local_lan_urls(port: u16) -> Vec<String> {
    valor_core::net::detect_all_local_lan_interfaces()
        .into_iter()
        .map(|(ip, _)| format!("http://{ip}:{port}"))
        .collect()
}

pub fn discover_valor_peers(
    timeout: Duration,
    self_instance_id: &str,
    self_port: u16,
) -> Vec<ValorDiscoveryReplyWithAddr> {
    let ifaces = valor_core::net::detect_all_local_lan_interfaces();
    discover_on_interfaces(timeout, self_instance_id, self_port, &ifaces).0
}

// Binding a source address alone does not select the multicast adapter on Windows.
fn multicast_probe(socket: &UdpSocket, ip: std::net::Ipv4Addr) {
    let bytes = ip.octets();
    #[cfg(windows)]
    let result = {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{setsockopt, IPPROTO_IP, IP_MULTICAST_IF};
        // SAFETY: the socket and the four network-order address bytes live through the call.
        unsafe { setsockopt(socket.as_raw_socket() as _, IPPROTO_IP, IP_MULTICAST_IF, bytes.as_ptr(), 4) }
    };
    #[cfg(unix)]
    let result = {
        use std::os::fd::AsRawFd;
        // SAFETY: IP_MULTICAST_IF accepts a four-byte in_addr in network order.
        unsafe { libc::setsockopt(socket.as_raw_fd(), libc::IPPROTO_IP, libc::IP_MULTICAST_IF,
            bytes.as_ptr().cast(), 4) }
    };
    if result == 0 && socket.set_multicast_ttl_v4(1).is_ok() {
        let _ = socket.send_to(VALOR_DISCOVER_MAGIC, (DISCOVERY_GROUP, VALOR_DISCOVERY_PORT));
    }
}

pub(crate) fn discover_on_interfaces(
    timeout: Duration, self_instance_id: &str, self_port: u16,
    ifaces: &[(std::net::Ipv4Addr, std::net::Ipv4Addr)],
) -> (Vec<ValorDiscoveryReplyWithAddr>, Option<String>) {
    let mut denied = false;
    let mut broadcast_ok = false;
    let mut found = Vec::new();
    let local_ips: std::collections::HashSet<std::net::IpAddr> = ifaces
        .iter()
        .map(|(ip, _)| std::net::IpAddr::V4(*ip))
        .collect();

    let mut sockets: Vec<UdpSocket> = Vec::new();
    let mut sent = std::collections::HashSet::new();
    for (ip, mask) in ifaces {
        let Some(bcast) = valor_core::net::directed_broadcast(*ip, *mask) else { continue };
        if sent.contains(&(*ip, bcast)) { continue; }
        if let Ok(sock) = UdpSocket::bind(SocketAddr::from((*ip, 0))) {
            let _ = sock.set_broadcast(true);
            let _ = sock.set_nonblocking(true);
            multicast_probe(&sock, *ip);
            match sock.send_to(VALOR_DISCOVER_MAGIC, (bcast, VALOR_DISCOVERY_PORT)) {
                Ok(_) => {sent.insert((*ip,bcast)); broadcast_ok=true;}
                Err(e) => denied |= e.kind()==std::io::ErrorKind::PermissionDenied,
            }
            sockets.push(sock);
        }
    }

    // Local send success does not mean a directed broadcast was forwarded.
    {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            let _ = sock.set_broadcast(true);
            let _ = sock.set_nonblocking(true);
            match sock.send_to(VALOR_DISCOVER_MAGIC, SocketAddr::from(([255,255,255,255], VALOR_DISCOVERY_PORT))) {
                Ok(_) => broadcast_ok=true,
                Err(e) => denied |= e.kind()==std::io::ErrorKind::PermissionDenied,
            }
            if sent.is_empty() {
                multicast_probe(&sock, std::net::Ipv4Addr::UNSPECIFIED);
            }
            sockets.push(sock);
        }
    }

    if sockets.is_empty() {
        return (found,Some("Cannot open discovery sockets. Check network access.".into()));
    }

    let mut buf = [0u8; 2048];
    let mut seen_urls = std::collections::HashSet::new();
    let mut seen_ids = std::collections::HashSet::new();
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        let mut any_received = false;
        for sock in &sockets {
            for _ in 0..32 {
                let Ok((n, src)) = sock.recv_from(&mut buf) else { break };
                any_received = true;
                if let Ok(reply) = serde_json::from_slice::<ValorDiscoveryReply>(&buf[..n]) {
                    let is_self_id = !self_instance_id.is_empty()
                        && !reply.instance_id.is_empty()
                        && reply.instance_id == self_instance_id;
                    let is_self_addr = reply.port == self_port
                        && (src.ip().is_loopback() || local_ips.contains(&src.ip()));
                    if is_self_id || is_self_addr {
                        continue;
                    }
                    if !reply.instance_id.is_empty() && !seen_ids.insert(reply.instance_id.clone()) {
                        continue;
                    }
                    let base_url = format!("http://{}:{}", src.ip(), reply.port);
                    if seen_urls.insert(base_url.clone()) {
                        found.push(ValorDiscoveryReplyWithAddr {
                            device_id: reply.instance_id,
                            base_url,
                            name: reply.name,
                            open_count: reply.open_count,
                            protected_count: reply.protected_count,
                        });
                    }
                }
            }
        }
        if !any_received {
            std::thread::sleep(Duration::from_millis(15).min(deadline.saturating_duration_since(std::time::Instant::now())));
        }
    }
    let error = if !found.is_empty() || broadcast_ok {None}
        else if denied {Some("Local network discovery was denied. Review network permissions and scan again.".into())}
        else {Some("Could not broadcast. Check your network connection and try again.".into())};
    (found,error)
}

#[derive(Debug, Clone)]
pub struct ValorDiscoveryReplyWithAddr {
    pub device_id: String,
    pub base_url: String,
    pub name: String,
    pub open_count: usize,
    pub protected_count: usize,
}

fn start_share_server(
    port: u16,
    snapshot: Arc<RwLock<ValorShareSnapshot>>,
    handshakes: HandshakeStore,
) -> Result<(Arc<AtomicBool>, u16), String> {
    let host = if cfg!(test) { "127.0.0.1" } else { "0.0.0.0" };
    let listener = TcpListener::bind((host, port))
        .map_err(|e| format!("Could not bind Valor Share Server on port {port}: {e}"))?;
    let bound_port = listener.local_addr().map_err(|e| e.to_string())?.port();
    if port == 0 {
        snapshot.write().settings.port = bound_port;
    }
    let shutdown = Arc::new(AtomicBool::new(false));

    let flag_http = Arc::clone(&shutdown);
    let snap_http = Arc::clone(&snapshot);
    let hs_http = Arc::clone(&handshakes);
    let changes_tx = changes::start(snapshot.clone(), shutdown.clone());
    std::thread::Builder::new()
        .name("valor-share-http".into())
        .spawn(move || {
            valor_core::net::serve_tcp(listener, flag_http, SHARE_WORKERS, move |stream| {
                handle_http_client(stream, snap_http.clone(), hs_http.clone(), &changes_tx, 7)
            });
        })
        .map_err(|e| format!("Failed to spawn HTTP server thread: {e}"))?;

    let stopping = shutdown.clone();
    let sessions = snapshot.read().hls_sessions.clone();
    let archives = snapshot.read().archives.clone();
    let cleanup = snapshot.clone();
    let root = share_segment_cache_root(&snapshot);
    std::thread::spawn(move || {
        let mut ticks = 0;
        while !stopping.load(Ordering::Acquire) {
            // Fast hosts can encode more than a minute between maintenance
            // ticks. Check the playback lead more often while serving HLS.
            let checks = if sessions.lock().is_empty() { 1 } else { 4 };
            for _ in 0..checks {
                std::thread::sleep(Duration::from_millis(1000 / checks));
                if stopping.load(Ordering::Acquire) { return; }
                for session in sessions.lock().values() {
                    session.handle.apply_throttle();
                }
            }
            ticks += 1;
            if ticks % 60 == 0 && !cleanup.read().sessions.is_empty() {
                expire_peer_catalogs(&mut cleanup.write(), chrono::Utc::now().timestamp());
            }
            let mut expired = Vec::new();
            let has_sessions = {
                let mut map = sessions.lock();
                let now = std::time::Instant::now();
                for session in map.values_mut() {
                    let p = session.handle.progress.lock();
                    session.pace.sample(now, p.encoded_upto_secs - session.begin_secs, p.finished || p.throttled);
                }
                let idle: Vec<_> = map.iter().filter(|(_, s)| {
                    let timeout = if s.handle.progress.lock().finished { 600 }
                        else if s.viewers.abandoned() { 5 }
                        else if !s.handle.is_alive() { 0 }
                        else { 180 };
                    s.last_access.elapsed() >= Duration::from_secs(timeout) && Arc::strong_count(&s.handle) == 1
                }).map(|(id, _)| id.clone()).collect();
                for id in idle { expired.push(map.remove(&id)); }
                !map.is_empty()
            };
            if ticks==1 {
                runtime::clear_interrupted(&root,|path|sessions.lock().values().any(|s|s.dir==path));
            }
            let prune = !expired.is_empty() || ticks == 1 || (ticks % 60 == 0 && has_sessions);
            for session in expired.iter().flatten() { archives.remember(session); }
            drop(expired);
            if prune {
                valor_cast::transcode::prune_segments_unless(&root, 4 * 1024 * 1024 * 1024, |dir| {
                    sessions.lock().values().any(|s| s.dir == dir)
                });
            }
        }
    });

    #[cfg(not(test))]
    {
        let flag_udp = Arc::clone(&shutdown);
        let snap_udp = Arc::clone(&snapshot);
        std::thread::Builder::new()
            .name("valor-share-discovery".into())
            .spawn(move || {
                // The previous listener may still be leaving recv_from after a restart.
                let udp = loop {
                    if flag_udp.load(Ordering::Relaxed) { return; }
                    match UdpSocket::bind(("0.0.0.0", VALOR_DISCOVERY_PORT)) {
                        Ok(socket) => break socket,
                        Err(e) => {
                            tracing::warn!("Valor discovery UDP {VALOR_DISCOVERY_PORT}: {e}");
                            std::thread::sleep(Duration::from_secs(2));
                        }
                    }
                };
                let _ = udp.set_read_timeout(Some(Duration::from_millis(250)));
                let mut joined = std::collections::HashSet::new();
                let mut refresh = std::time::Instant::now();
                let mut buf = [0u8; 256];
                while !flag_udp.load(Ordering::Relaxed) {
                    if std::time::Instant::now() >= refresh {
                        let mut addresses: std::collections::HashSet<_> = valor_core::net::detect_all_local_lan_interfaces()
                            .into_iter().map(|(ip,_)| ip).collect();
                        if addresses.is_empty() { addresses.insert(std::net::Ipv4Addr::UNSPECIFIED); }
                        joined.retain(|ip| {
                            if addresses.contains(ip) {return true;}
                            let _ = udp.leave_multicast_v4(&DISCOVERY_GROUP, ip);
                            false
                        });
                        for ip in addresses {
                            if !joined.contains(&ip) && udp.join_multicast_v4(&DISCOVERY_GROUP,&ip).is_ok() {
                                joined.insert(ip);
                            }
                        }
                        refresh = std::time::Instant::now() + Duration::from_secs(45);
                    }
                    if let Ok((n, src)) = udp.recv_from(&mut buf) {
                        if &buf[..n] == VALOR_DISCOVER_MAGIC {
                            let snap = snap_udp.read();
                            let now = chrono::Utc::now().timestamp();
                            if snap.settings.enabled && !snap.settings.private_sharing {
                                let (open_count, protected_count) = share_counts(&snap, now);
                                let reply = ValorDiscoveryReply {
                                    instance_id: snap.settings.instance_id.clone(),
                                    name: snap.settings.server_name.clone(),
                                    port: snap.settings.port,
                                    open_count,
                                    protected_count,
                                };
                                if let Ok(bytes) = serde_json::to_vec(&reply) {
                                    let _ = udp.send_to(&bytes, src);
                                }
                            }
                        }
                    }
                }
            })
            .ok();
        #[cfg(target_os = "macos")]
        {
            let flag_mdns = Arc::clone(&shutdown);
            let snap_mdns = Arc::clone(&snapshot);
            std::thread::Builder::new()
                .name("valor-share-bonjour".into())
                .spawn(move || {
                    let mut child: Option<std::process::Child> = None;
                    let mut active_key: Option<(String, String, u16)> = None;
                    while !flag_mdns.load(Ordering::Relaxed) {
                        let desired = {
                            let snap = snap_mdns.read();
                            if snap.settings.enabled && !snap.settings.private_sharing {
                                Some((
                                    snap.settings.server_name.clone(),
                                    snap.settings.instance_id.clone(),
                                    snap.settings.port,
                                ))
                            } else {
                                None
                            }
                        };
                        if desired != active_key {
                            if let Some(mut proc) = child.take() {
                                let _ = proc.kill();
                                let _ = proc.wait();
                            }
                            active_key = desired.clone();
                            if let Some((name, id, port)) = desired {
                                let args = bonjour_register_args(&name, &id, port);
                                child = std::process::Command::new("/usr/bin/dns-sd")
                                    .args(args)
                                    .stdin(std::process::Stdio::null())
                                    .stdout(std::process::Stdio::null())
                                    .stderr(std::process::Stdio::null())
                                    .spawn()
                                    .ok();
                            }
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                    if let Some(mut proc) = child.take() {
                        let _ = proc.kill();
                        let _ = proc.wait();
                    }
                })
                .ok();
        }
    }

    Ok((shutdown, bound_port))
}

fn norm_cmp_path(p: &str) -> String {
    valor_core::path_utils::normalize_path_string(p).to_ascii_lowercase()
}

struct KeyLen32;
impl hkdf::KeyType for KeyLen32 {
    fn len(&self) -> usize {
        32
    }
}

pub fn generate_random_hex(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    let _ = SystemRandom::new().fill(&mut buf);
    hex::encode(buf)
}

pub fn derive_x25519_chacha_key(
    priv_key: agreement::EphemeralPrivateKey,
    peer_pub_b64: &str,
) -> Result<[u8; 32], String> {
    let peer_bytes = base64::engine::general_purpose::STANDARD
        .decode(peer_pub_b64.trim())
        .map_err(|e| format!("Invalid peer public key encoding: {e}"))?;
    let peer_pub = agreement::UnparsedPublicKey::new(&agreement::X25519, &peer_bytes);
    agreement::agree_ephemeral(priv_key, &peer_pub, |shared| {
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"valor-lan-share-salt-v1");
        let prk = salt.extract(shared);
        let okm = prk
            .expand(&[b"valor-x25519-chacha20poly1305-v1"], KeyLen32)
            .map_err(|_| "HKDF expand failed".to_string())?;
        let mut out = [0u8; 32];
        okm.fill(&mut out)
            .map_err(|_| "HKDF fill failed".to_string())?;
        Ok(out)
    })
    .map_err(|_| "X25519 key agreement failed".to_string())?
}

pub fn aead_seal(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<(String, String), String> {
    let unbound = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key)
        .map_err(|_| "Invalid ChaCha20-Poly1305 key".to_string())?;
    let less_safe = aead::LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; 12];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| "RNG failed".to_string())?;
    let mut buf = plaintext.to_vec();
    less_safe
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce_bytes),
            aead::Aad::from(aad),
            &mut buf,
        )
        .map_err(|_| "AEAD seal failed".to_string())?;
    let eng = base64::engine::general_purpose::STANDARD;
    Ok((eng.encode(nonce_bytes), eng.encode(buf)))
}

pub fn aead_open(
    key: &[u8; 32],
    aad: &[u8],
    nonce_b64: &str,
    ciphertext_b64: &str,
) -> Result<Vec<u8>, String> {
    let eng = base64::engine::general_purpose::STANDARD;
    let nonce_vec = eng
        .decode(nonce_b64.trim())
        .map_err(|_| "Invalid nonce base64".to_string())?;
    if nonce_vec.len() != 12 {
        return Err("Invalid nonce length".to_string());
    }
    let mut nonce_arr = [0u8; 12];
    nonce_arr.copy_from_slice(&nonce_vec);
    let mut ct = eng
        .decode(ciphertext_b64.trim())
        .map_err(|_| "Invalid ciphertext base64".to_string())?;
    let unbound = aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key)
        .map_err(|_| "Invalid AEAD key".to_string())?;
    let less_safe = aead::LessSafeKey::new(unbound);
    let pt = less_safe
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce_arr),
            aead::Aad::from(aad),
            &mut ct,
        )
        .map_err(|_| "AEAD decryption or authentication failed".to_string())?;
    Ok(pt.to_vec())
}

pub fn sign_stream_url_token(hmac_secret: &[u8; 32], fp: &str, expires_unix: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, hmac_secret);
    let msg = format!("{fp}:{expires_unix}");
    let tag = hmac::sign(&key, msg.as_bytes());
    format!("{expires_unix}.{}", hex::encode(tag.as_ref()))
}

pub fn verify_stream_url_token(hmac_secret: &[u8; 32], fp: &str, token: &str, now_unix: i64) -> bool {
    let Some((exp_s, sig_hex)) = token.split_once('.') else {
        return false;
    };
    let Ok(exp) = exp_s.parse::<i64>() else {
        return false;
    };
    if now_unix >= exp {
        return false;
    }
    let Ok(sig) = hex::decode(sig_hex) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, hmac_secret);
    let msg = format!("{fp}:{exp}");
    hmac::verify(&key, msg.as_bytes(), &sig).is_ok()
}

// Send a virtual path only. Never include a drive, home path or ancestors
// above the explicitly shared folder or configured scan root.
fn shared_folder(file: &str, rule: &ValorShareRule, roots: &[PathBuf]) -> String {
    let Some(parent) = Path::new(file).parent() else { return String::new() };
    let root = match rule.scope_kind.as_str() {
        "folder" => Some(Path::new(&rule.target_path)),
        "all" => roots.iter().map(PathBuf::as_path)
            .filter(|p| parent.starts_with(p)).min_by_key(|p| p.components().count()),
        _ => return String::new(),
    };
    let Some((root, relative)) = root.filter(|p| !p.as_os_str().is_empty())
        .and_then(|p| parent.strip_prefix(p).ok().map(|rel| (p, rel))) else {
        return parent.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    };
    root.file_name().into_iter().chain(relative.components().filter_map(|c| match c {
        std::path::Component::Normal(name) => Some(name),
        _ => None,
    })).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join("/")
}

// Parse [imdb-tt...] / {imdb-tt...} and [tvdb-...] / {tvdb-...} tags from a filename or folder.
fn parse_external_ids(text: &str) -> (Option<String>, Option<u64>) {
    let mut imdb = None;
    let mut tvdb = None;
    for tag in text
        .split(['{', '['])
        .skip(1)
        .filter_map(|s| s.split_once(['}', ']']).map(|p| p.0))
    {
        let Some((kind, id)) = tag.split_once(['-', '=']) else {
            continue;
        };
        let id = id.trim();
        match kind.to_ascii_lowercase().as_str() {
            "imdb"
                if imdb.is_none()
                    && id
                        .strip_prefix("tt")
                        .is_some_and(|d| (7..=12).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit())) =>
            {
                imdb = Some(id.to_owned());
            }
            "tvdb" if tvdb.is_none() => {
                tvdb = id.parse::<u64>().ok().filter(|n| *n > 0);
            }
            _ => {}
        }
    }
    (imdb, tvdb)
}

/// Build `/usr/bin/dns-sd` registration arguments for `_valor._tcp` Bonjour discovery.
#[cfg(any(target_os = "macos", test))]
fn bonjour_register_args(server_name: &str, instance_id: &str, port: u16) -> Vec<String> {
    let clean_name: String = server_name
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(60)
        .collect();
    let name = if clean_name.is_empty() {
        "Valor Share".to_string()
    } else {
        clean_name
    };
    let clean_id: String = instance_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(64)
        .collect();
    vec![
        "-R".to_string(),
        name,
        "_valor._tcp".to_string(),
        "local".to_string(),
        port.to_string(),
        format!("instance_id={clean_id}"),
        "v=1".to_string(),
    ]
}

#[test]
fn bonjour_register_args_sanitizes_name_and_includes_instance_id() {
    let args = bonjour_register_args("Studio\nMac", "abc-123!@#", 9472);
    assert_eq!(
        args,
        vec!["-R", "StudioMac", "_valor._tcp", "local", "9472", "instance_id=abc-123", "v=1"]
    );
    let fallback = bonjour_register_args("   ", "id1", 9472);
    assert_eq!(fallback[1], "Valor Share");
}

#[test]
fn parse_external_ids_reads_imdb_and_tvdb_tags() {
    assert_eq!(
        parse_external_ids("/Shows/Breaking Bad [imdb-tt0903747] {tvdb-81189}/S01E01.mkv"),
        (Some("tt0903747".into()), Some(81189))
    );
    assert_eq!(parse_external_ids("/Movies/NoTags.mp4"), (None, None));
}

#[test]
fn shared_folders_keep_hierarchy_without_host_paths() {
    let mut rule = ValorShareRule { scope_kind: "all".into(), ..Default::default() };
    let file = "/private/Videos/Show/Season 1/e.mp4";
    assert_eq!(shared_folder(file, &rule, &["/private/Videos".into()]), "Videos/Show/Season 1");
    rule.scope_kind = "folder".into();
    rule.target_path = "/private/Videos/Show".into();
    assert_eq!(shared_folder(file, &rule, &[]), "Show/Season 1");
    rule.scope_kind = "item".into();
    assert_eq!(shared_folder(file, &rule, &[]), "");
}

// Resolve only indexed local files. Never accept a filesystem path from a client.
fn file_rule_index(settings: &ValorShareSettings, items: &[MediaItem]) -> HashMap<String, usize> {
    let mut rules = HashMap::new();
    for rule in settings.rules.iter().filter(|r| r.scope_kind == "item") {
        rules.entry(norm_cmp_path(&rule.target_path)).or_insert_with(Vec::new).push(&rule.id);
    }
    let mut index = HashMap::new();
    if !rules.is_empty() {
        for (i, item) in items.iter().enumerate() {
            if let Some(ids) = rules.get(&norm_cmp_path(&item.file_path)) {
                for id in ids { index.insert((*id).clone(), i); }
            }
        }
    }
    index
}

pub fn rule_matches_item(rule: &ValorShareRule, item: &MediaItem) -> bool {
    match rule.scope_kind.as_str() {
        "all" => true,
        kind @ ("movies" | "shows" | "videos") => !item.is_missing
            && !item.file_path.contains("://") && valor_ui::view_models::share_category(item)==kind,
        "folder" => {
            if rule.target_path.trim().is_empty() {
                return false;
            }
            valor_core::path_utils::path_is_within(
                Path::new(&item.file_path),
                Path::new(&rule.target_path),
            )
        }
        "item" => {
            if rule.target_path.trim().is_empty() {
                return false;
            }
            norm_cmp_path(&item.file_path) == norm_cmp_path(&rule.target_path)
        }
        _ => false,
    }
}

pub fn credentials_match_rule(rule: &ValorShareRule, creds: Option<&(String, String)>) -> bool {
    if rule.access_mode != "password" {
        return true;
    }
    let Some((user, pass)) = creds else {
        return false;
    };
    if !rule.verify_password(pass) {
        return false;
    }
    if rule.username.trim().is_empty() {
        true
    } else {
        user.trim().eq_ignore_ascii_case(rule.username.trim())
    }
}

fn expire_peer_catalogs(snap: &mut ValorShareSnapshot, now_unix: i64) {
    snap.sessions.retain(|_, s| {
        if s.expires_at <= now_unix { return false; }
        let mut history = s.catalog.lock();
        if history.last_poll.is_some_and(|last| last.elapsed() > Duration::from_secs(300)) {
            *history = PeerCatalog::default();
        }
        true
    });
}

fn shared_match(snap: &ValorShareSnapshot, item: &MediaItem) -> LibraryMatch {
    let parsed = valor_library::parser::parse_media_filename(&item.file_path);
    let mut result = snap.matches.get(&item.fingerprint).cloned().unwrap_or_else(|| {
        let category = valor_ui::view_models::classify_media_item(item);
        LibraryMatch {
            details: Default::default(),
            metadata: PeerMetadata { category, tmdb_id: None, year: None },
            title: item.title.clone(),
            series: item.series_id.clone(),
            season: item.season_number,
            episode: item.episode_number,
            episode_title: None,
        }
    });
    result.metadata.year = result.metadata.year.or(parsed.year);
    result.metadata.tmdb_id = result.metadata.tmdb_id
        .or_else(|| snap.telemetry.get(&item.fingerprint).and_then(|t| t.tmdb_id))
        .or_else(|| parsed.tmdb_id.map(u64::from)).filter(|id| *id > 0);
    // Older scan rows may have only the filename. Preserve the host match,
    // and fill in missing coordinates before the catalog and detail paths split.
    if !snap.matches.contains_key(&item.fingerprint) && parsed.episode.is_some() {
        result.metadata.category = MediaCategory::Series;
    }
    if valor_core::path_utils::audio_mime(Path::new(&item.file_path)).is_some() {
        result.metadata.category = MediaCategory::OtherMedia;
    }
    if result.metadata.category == MediaCategory::Series {
        result.season = result.season.or(parsed.season);
        result.episode = result.episode.or(parsed.episode);
        result.series = result.series.filter(|s| !s.trim().is_empty()).or_else(|| {
            Some(if parsed.episode.is_some() && !parsed.title.is_empty() {
                parsed.title
            } else { result.title.clone() })
        });
    } else {
        result.series = None;
        result.season = None;
        result.episode = None;
        result.episode_title = None;
    }
    result
}

fn catalog_revision(snap: &ValorShareSnapshot, now: i64) -> String {
    // Time-based rules can change visibility without a settings write.
    let active: String = snap.settings.rules.iter()
        .map(|r| if r.is_active_at(now) { '1' } else { '0' }).collect();
    format!("{}-{active}", snap.revision)
}

fn share_counts(snap: &ValorShareSnapshot, now: i64) -> (usize, usize) {
    let key = catalog_revision(snap, now);
    let mut counts = snap.counts.lock();
    if let Some((cached, open, protected)) = &*counts {
        if *cached == key { return (*open, *protected); }
    }
    let active: Vec<_> = snap.settings.rules.iter().filter(|r| r.is_active_at(now)).collect();
    let (mut open, mut protected) = (0, 0);
    for item in &snap.items {
        let rules = winning_rules(&active, item);
        if rules.iter().any(|r| r.access_mode == "password") {
            protected += 1;
        } else if !rules.is_empty() {
            open += 1;
        }
    }
    *counts = Some((key, open, protected));
    (open, protected)
}

fn winning_rules<'a>(active: &[&'a ValorShareRule], item: &MediaItem) -> Vec<&'a ValorShareRule> {
    let mut best = (0, 0);
    let mut winners = Vec::new();
    for &rule in active {
        if !rule_matches_item(rule, item) { continue; }
        let rank = rule_specificity(rule);
        if rank > best {
            best = rank;
            winners.clear();
        }
        if rank == best { winners.push(rule); }
    }
    winners
}
pub fn rule_specificity(rule: &ValorShareRule) -> (u8, usize) {
    match rule.scope_kind.as_str() {
        "item" => (3, norm_cmp_path(&rule.target_path).len()),
        "folder" => (2, norm_cmp_path(&rule.target_path).len()),
        "movies" | "shows" | "videos" => (1, 1),
        "all" => (1, 0),
        _ => (0, 0),
    }
}

pub fn authorized_items_for_session<'a>(
    snap: &'a ValorShareSnapshot,
    now_unix: i64,
    session_tok: Option<&str>,
    creds: Option<&(String, String)>,
    stream_auth: Option<(&str, &str)>,
) -> Vec<(&'a MediaItem, &'a ValorShareRule)> {
    authorized_matches(snap, now_unix, session_tok, creds, stream_auth, &snap.items)
}

fn authorized_item<'a>(snap: &'a ValorShareSnapshot, now: i64, auth: &ParsedAuth, fp: &str)
    -> Option<(&'a MediaItem, &'a ValorShareRule)> {
    let item = snap.items.get(*snap.index.get(fp)?)?;
    let stream_auth = auth.stream_st.as_deref().map(|st| (fp, st));
    authorized_matches(snap, now, auth.session_token.as_deref(), auth.creds.as_ref(),
        stream_auth, std::slice::from_ref(item)).into_iter().next()
}

fn authorized_matches<'a>(
    snap: &'a ValorShareSnapshot, now_unix: i64, session_tok: Option<&str>,
    creds: Option<&(String, String)>, stream_auth: Option<(&str, &str)>, items: &'a [MediaItem],
) -> Vec<(&'a MediaItem, &'a ValorShareRule)> {
    let sess_rule_ids: Vec<String> = session_tok
        .and_then(|t| snap.sessions.get(t))
        .filter(|s| now_unix < s.expires_at)
        .map(|s| s.authorized_rule_ids.clone())
        .unwrap_or_default();

    let stream_ok = stream_auth
        .is_some_and(|(fp, st)| verify_stream_url_token(&snap.hmac_secret, fp, st, now_unix));

    let active_rules: Vec<&ValorShareRule> = snap
        .settings
        .rules
        .iter()
        .filter(|r| r.is_active_at(now_unix))
        .collect();
    if active_rules.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for it in items {
        let winning = winning_rules(&active_rules, it);
        if winning.is_empty() {
            continue;
        }
        let pwd_rules: Vec<&ValorShareRule> = winning
            .iter()
            .copied()
            .filter(|r| r.access_mode == "password")
            .collect();
        if pwd_rules.is_empty() {
            out.push((it, winning[0]));
        } else if stream_ok {
            out.push((it, pwd_rules[0]));
        } else if let Some(authed) = pwd_rules.into_iter().find(|r| {
            sess_rule_ids.iter().any(|id| id == &r.id) || credentials_match_rule(r, creds)
        }) {
            out.push((it, authed));
        }
    }
    out
}

pub fn authorized_items_for<'a>(
    snap: &'a ValorShareSnapshot,
    now_unix: i64,
    creds: Option<&(String, String)>,
) -> Vec<(&'a MediaItem, &'a ValorShareRule)> {
    authorized_items_for_session(snap, now_unix, None, creds, None)
}

fn decode_base64_str(input: &str) -> Option<String> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::new();
    let mut acc: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let val = TABLE.iter().position(|&c| c == b)? as u32;
        acc = (acc << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    String::from_utf8(bytes).ok()
}

/// Strict percent-decoding for URI *path* segments (fingerprints and
/// route ids): `%XX` sequences decode, everything else — including `+`
/// — stays literal, as in RFC 3986 and VLC's URL parsing.
fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(hex) = s.get(i + 1..i + 3).and_then(|pair| u8::from_str_radix(pair, 16).ok()) {
                out.push(hex);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Form-style decoding for query values only (`application/x-www-form-
/// urlencoded`): `+` means space and `%XX` decodes. Path segments must
/// use `percent_decode` instead.
fn percent_decode_form(s: &str) -> String {
    let plus_as_space = s.replace('+', " ");
    percent_decode(&plus_as_space)
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode_form(k).to_ascii_lowercase(), percent_decode_form(v));
        }
    }
    map
}

struct ParsedAuth {
    creds: Option<(String, String)>,
    session_token: Option<String>,
    stream_st: Option<String>,
}

fn extract_request_credentials(
    headers: &HashMap<String, String>,
    query: &HashMap<String, String>,
    snap: &ValorShareSnapshot,
    now_unix: i64,
) -> ParsedAuth {
    let stream_st = query.get("st").cloned();
    if let Some(tok) = headers.get("x-valor-token").or_else(|| query.get("token")) {
        let t = tok.trim();
        if snap.sessions.get(t).is_some_and(|s| now_unix < s.expires_at) {
            return ParsedAuth {
                creds: None,
                session_token: Some(t.to_string()),
                stream_st,
            };
        }
    }
    if let Some(auth) = headers.get("authorization") {
        if let Some(b64) = auth.strip_prefix("Basic ").or_else(|| auth.strip_prefix("basic ")) {
            if let Some(decoded) = decode_base64_str(b64.trim()) {
                if let Some((u, p)) = decoded.split_once(':') {
                    return ParsedAuth {
                        creds: Some((u.to_string(), p.to_string())),
                        session_token: None,
                        stream_st,
                    };
                }
            }
        }
    }
    if let Some(val) = headers.get("x-valor-auth") {
        if let Some((u, p)) = val.split_once(':') {
            return ParsedAuth {
                creds: Some((u.to_string(), p.to_string())),
                session_token: None,
                stream_st,
            };
        }
    }
    ParsedAuth {
        creds: None,
        session_token: None,
        stream_st,
    }
}

fn handle_http_client(
    mut stream: TcpStream,
    snapshot: Arc<RwLock<ValorShareSnapshot>>,
    handshakes: HandshakeStore,
    changes_tx: &changes::Sender,
    reuse_left:u8,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    return;
                }
            }
            Err(_) => return,
        }
    }

    let req_hdrs_txt = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = req_hdrs_txt.lines();
    let Some(req_line) = lines.next() else {
        return;
    };
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let raw_target = parts[1];
    let (path_only, query_str) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let query = parse_query_params(query_str);

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let client_accepts_gzip = accepts_gzip(&headers);

    if method == "OPTIONS" {
        if !path_only.starts_with("/api/valor/") && compat::dav_options(&mut stream, &snapshot, path_only) {
            return;
        }
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Private-Network: true\r\nAccess-Control-Allow-Methods: GET, POST, HEAD, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, X-Emby-Authorization, X-Emby-Token, X-MediaBrowser-Token, X-Plex-Token, X-Plex-Client-Identifier, X-Plex-Product, X-Plex-Version, X-Valor-Auth, X-Valor-Token, X-Valor-Enc, Range, Content-Type, Accept-Encoding\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        .min(1024 * 1024);
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    body.truncate(content_len);
    // Sync peers gzip their JSON request bodies; decompress transparently.
    if headers
        .get("content-encoding")
        .map(|v| v.to_ascii_lowercase().contains("gzip"))
        .unwrap_or(false)
    {
        if let Some(decoded) = gunzip_body(&body) {
            body = decoded;
        }
    }

    let now_unix = chrono::Utc::now().timestamp();

    if matches!(method, "GET" | "HEAD") && path_only == valor_player::download::lan_link::EMBED_PATH {
        let _ = valor_player::download::lan_link::serve_embed(&mut stream, method == "HEAD");
        return;
    }
    let watch = path_only.strip_prefix("/watch/");
    if watch.is_none() && !path_only.starts_with("/api/valor/") {
        compat::handle(&mut stream, &snapshot, method, path_only, &query, &headers, &body, now_unix);
        return;
    }
    if method == "POST" && path_only == "/api/valor/companion" {
        companion::handle(&mut stream, &snapshot, &headers, &body, now_unix);
        return;
    }

    if method == "POST" && path_only == "/api/valor/progress" {
        progress::handle(&mut stream, &snapshot, &headers, &body, now_unix);
        return;
    }

    if method == "GET" && path_only == "/api/valor/changes" {
        changes::subscribe(stream, &snapshot, changes_tx, &headers, &query, now_unix);
        return;
    }

    if method == "GET" && path_only == "/api/valor/handshake" {
        let rng = SystemRandom::new();
        let Ok(priv_key) = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &rng) else {
            write_simple(&mut stream, "500 Internal Server Error", "application/json", b"{\"error\":\"Keygen failed\"}");
            return;
        };
        let Ok(pub_key) = priv_key.compute_public_key() else {
            write_simple(&mut stream, "500 Internal Server Error", "application/json", b"{\"error\":\"Pubkey failed\"}");
            return;
        };
        let server_pubkey = base64::engine::general_purpose::STANDARD.encode(pub_key.as_ref());
        let key_id = generate_random_hex(12);
        {
            let mut hs = handshakes.lock();
            hs.retain(|_, (_, exp)| *exp > now_unix);
            if hs.len() >= 64 {
                hs.clear();
            }
            hs.insert(key_id.clone(), (priv_key, now_unix + 120));
        }
        let (device_id, name) = {
            let snap = snapshot.read();
            (snap.settings.instance_id.clone(), snap.settings.server_name.clone())
        };
        write_json_gz(
            &mut stream,
            "200 OK",
            &serde_json::json!({
                "device_id": device_id,
                "name": name,
                "changes_v1": true,
                "key_id": key_id,
                "server_pubkey": server_pubkey,
                "cipher": "X25519+HKDF-SHA256+ChaCha20-Poly1305",
            }),
            client_accepts_gzip,
        );
        return;
    }

    if method == "GET" && path_only == "/api/valor/discover" {
        let is_loopback = stream.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false);
        if !is_loopback {
            write_simple(&mut stream, "403 Forbidden", "application/json", b"{\"error\":\"Loopback only\"}");
            return;
        }
        let (enabled, private_sharing, instance_id, server_name, port) = {
            let snap = snapshot.read();
            (
                snap.settings.enabled,
                snap.settings.private_sharing,
                snap.settings.instance_id.clone(),
                snap.settings.server_name.clone(),
                snap.settings.port,
            )
        };
        let mut servers = Vec::new();
        if enabled && !private_sharing {
            let lan_ip = detect_local_lan_ip();
            servers.push(serde_json::json!({
                "device_id": instance_id,
                "name": server_name,
                "origin": format!("http://{lan_ip}:{port}"),
                "port": port,
            }));
        }
        for peer in discover_valor_peers(Duration::from_millis(900), &instance_id, port) {
            servers.push(serde_json::json!({
                "device_id": peer.device_id,
                "name": peer.name,
                "origin": peer.base_url,
                "port": port,
            }));
        }
        write_json_gz(&mut stream, "200 OK", &serde_json::json!({ "servers": servers }), client_accepts_gzip);
        return;
    }

    if method == "GET" && path_only == "/api/valor/info" {
        let snap = snapshot.read();
        let (open_count, protected_count) = share_counts(&snap, now_unix);
        let info = serde_json::json!({
            "device_id": snap.settings.instance_id,
            "name": snap.settings.server_name,
            "version": "1.1.0",
            "cipher": "X25519+HKDF-SHA256+ChaCha20-Poly1305+PBKDF2",
            "port": snap.settings.port,
            "open_count": open_count,
            "protected_count": protected_count,
        });
        drop(snap);
        write_json_gz(&mut stream, "200 OK", &info, client_accepts_gzip);
        return;
    }

    if method == "POST" && path_only == "/api/valor/auth" {
        #[derive(Deserialize)]
        struct AuthReq {
            #[serde(default)]
            username: String,
            #[serde(default)]
            password: String,
            #[serde(default)]
            key_id: String,
            #[serde(default)]
            client_pubkey: String,
            #[serde(default)]
            nonce: String,
            #[serde(default)]
            ciphertext: String,
        }
        #[derive(Deserialize)]
        struct DecryptedCreds {
            #[serde(default)]
            username: String,
            #[serde(default)]
            password: String,
        }
        let Ok(req) = serde_json::from_slice::<AuthReq>(&body) else {
            write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Invalid JSON\"}");
            return;
        };

        let peer_ip = stream
            .peer_addr()
            .map(|a| a.ip().to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        static AUTH_FAILURES: std::sync::LazyLock<Mutex<HashMap<String, (u32, i64)>>> =
            std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
        {
            let mut fails = AUTH_FAILURES.lock();
            fails.retain(|_, (_, exp)| now_unix < *exp);
            if let Some((cnt, until)) = fails.get(&peer_ip) {
                if *cnt >= 5 && now_unix < *until {
                    write_simple(
                        &mut stream,
                        "429 Too Many Requests",
                        "application/json",
                        b"{\"error\":\"Too many failed login attempts. Try again in 60s.\"}",
                    );
                    return;
                }
            }
        }

        let mut derived_aead_key: Option<[u8; 32]> = None;
        let creds = if !req.key_id.is_empty()
            && !req.client_pubkey.is_empty()
            && !req.nonce.is_empty()
            && !req.ciphertext.is_empty()
        {
            let priv_opt = {
                let mut hs = handshakes.lock();
                hs.remove(&req.key_id)
                    .and_then(|(k, exp)| if exp > now_unix { Some(k) } else { None })
            };
            let Some(priv_key) = priv_opt else {
                write_simple(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"Expired or unknown handshake key\"}");
                return;
            };
            let Ok(shared_key) = derive_x25519_chacha_key(priv_key, &req.client_pubkey) else {
                write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Key exchange failed\"}");
                return;
            };
            let Ok(pt) = aead_open(&shared_key, req.key_id.as_bytes(), &req.nonce, &req.ciphertext) else {
                write_simple(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"AEAD auth verification failed\"}");
                return;
            };
            let Ok(dc) = serde_json::from_slice::<DecryptedCreds>(&pt) else {
                write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Malformed encrypted credentials\"}");
                return;
            };
            derived_aead_key = Some(shared_key);
            (dc.username, dc.password)
        } else {
            (req.username, req.password)
        };

        // Password verification can be slow. Allow concurrent segment reads.
        let rules = snapshot.read().settings.rules.clone();
        let has_pwd_rules = rules
            .iter()
            .any(|r| r.is_active_at(now_unix) && r.access_mode == "password");
        let matched_rule_ids: Vec<String> = rules
            .iter()
            .filter(|r| {
                r.is_active_at(now_unix)
                    && (r.access_mode == "open"
                        || (r.access_mode == "password" && credentials_match_rule(r, Some(&creds))))
            })
            .map(|r| r.id.clone())
            .collect();
        let pwd_matched = rules.iter().any(|r| {
            r.access_mode == "password" && matched_rule_ids.contains(&r.id)
        });

        if has_pwd_rules && !pwd_matched && (!creds.0.is_empty() || !creds.1.is_empty()) {
            {
                let mut fails = AUTH_FAILURES.lock();
                let entry = fails.entry(peer_ip).or_insert((0, now_unix + 60));
                if now_unix >= entry.1 {
                    *entry = (1, now_unix + 60);
                } else {
                    entry.0 = entry.0.saturating_add(1);
                    entry.1 = now_unix + 60;
                }
            }
            write_simple(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"Invalid username or password\"}");
            return;
        }
        if pwd_matched {
            AUTH_FAILURES.lock().remove(&peer_ip);
        }
        if has_pwd_rules && creds.0.is_empty() && creds.1.is_empty() {
            let open_cnt = share_counts(&snapshot.read(), now_unix).0;
            if open_cnt == 0 {
                write_simple(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"Password required\"}");
                return;
            }
        }
        let mut snap = snapshot.write();
        if snap.settings.rules != rules || !snap.settings.enabled {
            drop(snap);
            write_simple(&mut stream, "409 Conflict", "text/plain", b"Share changed, retry");
            return;
        }
        let raw_tok = generate_random_hex(24);
        let hmac_k = hmac::Key::new(hmac::HMAC_SHA256, &snap.hmac_secret);
        let sig = hmac::sign(&hmac_k, raw_tok.as_bytes());
        let token = format!("{}.{}", raw_tok, &hex::encode(sig.as_ref())[..16]);

        let session_aead = derived_aead_key.unwrap_or_else(|| {
            let mut k = [0u8; 32];
            let _ = SystemRandom::new().fill(&mut k);
            k
        });
        expire_peer_catalogs(&mut snap, now_unix);
        snap.recent_clients.lock().insert(peer_ip,now_unix);
        snap.sessions.insert(
            token.clone(),
            ValorSession {
                authorized_rule_ids: matched_rule_ids,
                aead_key: session_aead,
                expires_at: now_unix + 12 * 3600,
                catalog: Default::default(),
                companion_nonces: Default::default(),
            },
        );
        drop(snap);
        let snap = snapshot.read();
        let unlocked = authorized_items_for_session(
            &snap,
            now_unix,
            Some(&token),
            None,
            None,
        )
        .len();
        let server_name = snap.settings.server_name.clone();
        drop(snap);
        let plain_payload = serde_json::json!({
            "token": token,
            "server_name": server_name,
            "unlocked_count": unlocked,
            "cipher": "X25519+HKDF-SHA256+ChaCha20-Poly1305",
        });
        if let Some(aead_k) = derived_aead_key {
            if let Ok(pt_bytes) = serde_json::to_vec(&plain_payload) {
                if let Ok((nonce, ciphertext)) = aead_seal(&aead_k, token.as_bytes(), &pt_bytes) {
                    write_json_gz(
                        &mut stream,
                        "200 OK",
                        &serde_json::json!({
                            "encrypted": true,
                            "aad": token,
                            "nonce": nonce,
                            "ciphertext": ciphertext,
                        }),
                        client_accepts_gzip,
                    );
                    return;
                }
            }
        }
        write_json_gz(&mut stream, "200 OK", &plain_payload, client_accepts_gzip);
        return;
    }

    if method == "GET" && path_only == "/api/valor/items" {
        let snap = snapshot.read();
        let parsed_auth = extract_request_credentials(&headers, &query, &snap, now_unix);
        let session = parsed_auth.session_token.as_deref().and_then(|t| snap.sessions.get(t))
            .filter(|s| s.expires_at > now_unix).cloned();
        if session.is_none() && headers.contains_key("x-valor-delta") {
            drop(snap);
            write_simple(&mut stream, "401 Unauthorized", "application/json", br#"{"error":"Session expired"}"#);
            return;
        }
        let revision = catalog_revision(&snap, now_unix);
        let since = query.get("since").map(String::as_str);
        // Only incremental clients need a per-session list of visible files.
        let mut history = session.as_ref().filter(|_| headers.contains_key("x-valor-delta") || since.is_some())
            .map(|s| s.catalog.lock());
        if let Some(h) = history.as_mut() { h.last_poll = Some(std::time::Instant::now()); }
        let delta = history.as_ref().is_some_and(|h| !h.revision.is_empty() && Some(h.revision.as_str()) == since);
        let unchanged = delta && since == Some(revision.as_str());
        let mut removed = Vec::new();
        let mut authorized = if unchanged { Vec::new() } else {
            authorized_items_for_session(&snap, now_unix, parsed_auth.session_token.as_deref(),
                parsed_auth.creds.as_ref(), None)
        };
        if let Some(previous) = history.as_mut().filter(|_| !unchanged) {
            let mut versions = HashMap::with_capacity(authorized.len());
            authorized.retain(|(it, rule)| {
                let version = (snap.item_versions.get(&it.fingerprint).copied().unwrap_or(0), rule.id.clone());
                let changed = previous.versions.get(&it.fingerprint) != Some(&version);
                versions.insert(it.fingerprint.clone(), version);
                !delta || changed
            });
            if delta {
                removed.extend(previous.versions.keys().filter(|fp| !versions.contains_key(*fp)).cloned());
            }
            previous.versions = versions;
            previous.revision = revision.clone();
        }
        drop(history);
        let limit = transcode_limit(&snap.settings);

        let list: Vec<ValorRemoteItemDto> = authorized
            .into_iter()
            .map(|(it, rule)| {
                let info = shared_match(&snap, it);
                let pos = snap.positions.get(&it.fingerprint);
                let folder = shared_folder(&it.file_path, rule, &snap.library_roots);
                let st_tok = if rule.access_mode == "password" {
                    format!(
                        "?st={}",
                        sign_stream_url_token(&snap.hmac_secret, &it.fingerprint, now_unix + 12 * 3600)
                    )
                } else {
                    String::new()
                };
                let tele = snap.telemetry.get(&it.fingerprint);
                let tmdb_id = info.metadata.tmdb_id;
                let (imdb_id, tvdb_id) = parse_external_ids(&format!("{} {}", it.file_path, info.title));
                let bit_depth = if it.is_hdr
                    || it.video_codec.as_deref().is_some_and(|c| c.contains("10"))
                {
                    Some(10)
                } else {
                    Some(8)
                };
                let audio = valor_core::path_utils::audio_mime(Path::new(&it.file_path)).is_some();
                let ladder = if audio { audio_qualities(limit > 0) } else { share_quality_ladder(it.height, limit) };
                let limit = if audio { 0 } else { limit };
                let mut stream_path = share_stream_path(&it.fingerprint, &st_tok, it.height, limit);
                if !rule.one_play_only && snap.settings.stream_method!="pipe" && limit>0 {stream_path.push_str("&prep=1");}
                let hls_path = (limit > 0).then(|| format!("{stream_path}&quality=auto"));
                ValorRemoteItemDto {
                    fingerprint: it.fingerprint.clone(),
                    kind: if audio { "music" } else { info.wire_kind() }.into(),
                    media_kind: Some(if audio { "music" } else { info.media_kind() }.into()),
                    title: if audio { Path::new(&it.file_path).file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { info.title },
                    folder,
                    series_name: info.series,
                    season_number: info.season,
                    episode_number: info.episode,
                    episode_title: info.episode_title,
                    year: info.metadata.year,
                    duration_secs: it.duration,
                    size_bytes: it.size_bytes,
                    width: it.width,
                    height: it.height,
                    video_codec: it.video_codec.clone(),
                    audio_codec: it.audio_codec.clone(),
                    rule_label: rule.label.clone(),
                    stream_path: stream_path.clone(),
                    thumb_path: format!("/api/valor/thumb/{}{}", it.fingerprint, st_tok),
                    position_secs: pos.map(|p| p.position_secs).unwrap_or(0.0),
                    completed: pos.map(|p| p.completed).unwrap_or(false),
                    file_name: Path::new(&it.file_path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string()),
                    tmdb_id,
                    imdb_id: info.details.imdb.or(imdb_id),
                    tvdb_id,
                    is_hdr: Some(it.is_hdr),
                    bit_depth,
                    audio_languages: Vec::new(),
                    subtitle_languages: Vec::new(),
                    bitrate_kbps: if it.duration > 0.0 && it.size_bytes > 0 {
                        Some(((it.size_bytes as f64 * 8.0 / 1000.0) / it.duration) as u64)
                    } else {
                        None
                    },
                    container: Path::new(&it.file_path)
                        .extension()
                        .map(|e| e.to_string_lossy().to_ascii_lowercase()),
                    genres: tele.filter(|t| !t.genres.is_empty()).map(|t| t.genres.clone()).unwrap_or(info.details.genres),
                    tmdb_rating: tele.map(|t| t.vote_average).filter(|v| *v > 0.).or_else(|| (info.details.rating > 0.).then_some(info.details.rating)),
                    direct_stream_path: Some(stream_path.clone()),
                    hls_stream_path: hls_path,
                    quality_ladder: ladder,
                    detail_path: Some(format!("/api/valor/detail/{}{}", it.fingerprint, st_tok)),
                    updated_age_seconds: pos.map(|pp| (now_unix - pp.updated_at.timestamp()).max(0)),
                }
            })
            .collect();

        let name = snap.settings.server_name.clone();
        drop(snap);
        #[derive(Serialize)]
        struct Catalog {
            server_name: String,
            items: Vec<ValorRemoteItemDto>,
            revision: String,
            delta: bool,
            removed: Vec<String>,
            unchanged: bool,
        }
        let catalog = Catalog { server_name: name, items: list, revision, delta, removed, unchanged };
        let Ok(bytes) = serde_json::to_vec(&catalog) else {
            write_simple(&mut stream, "500 Internal Server Error", "text/plain", b"Catalog unavailable");
            return;
        };
        if headers.get("x-valor-enc").is_some_and(|v| v.contains("chacha20")) {
            if let Some(sess) = session {
                // Compress repetitive metadata before encryption. The negotiated
                // format is authenticated separately from the original v1 payload.
                let pack = headers.get("x-valor-pack").is_some_and(|v| v == "gzip") && bytes.len() >= 1024;
                let (payload, packed) = if pack { gzip_request_body(&bytes) } else { (bytes, false) };
                let aad: &[u8] = if packed { b"valor-items-gzip-v1" } else { b"valor-items-v1" };
                if let Ok((nonce, ciphertext)) = aead_seal(&sess.aead_key, aad, &payload) {
                    write_json_gz(&mut stream, "200 OK", &serde_json::json!({
                        "encrypted": true, "nonce": nonce, "ciphertext": ciphertext, "packed": packed,
                    }), client_accepts_gzip && !packed);
                } else {
                    write_simple(&mut stream, "500 Internal Server Error", "text/plain", b"Catalog unavailable");
                }
                return;
            }
        }
        write_simple_gz(&mut stream, "200 OK", "application/json", &bytes, client_accepts_gzip);
        return;
    }

    if method == "GET" && path_only.starts_with("/api/valor/detail/") {
        let fp = percent_decode(&path_only["/api/valor/detail/".len()..]);
        if fp.is_empty() || fp.contains("..") || fp.contains('/') || fp.contains('\\') {
            write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Invalid identifier\"}");
            return;
        }
        let found = {
            let snap = snapshot.read();
            let parsed_auth = extract_request_credentials(&headers, &query, &snap, now_unix);
            authorized_item(&snap, now_unix, &parsed_auth, &fp)
                .map(|(it, rule)| (snap.hmac_secret, snap.settings.clone(), it.clone(), rule.clone(),
                    snap.telemetry.get(&fp).cloned(), snap.positions.get(&fp).cloned(),
                        shared_folder(&it.file_path, rule, &snap.library_roots), shared_match(&snap, it)))
        };
        match found {
            Some((secret, settings, item, rule, tele, pos, folder, info)) => {
                // ffprobe can wait for a sleeping disk. Release the catalog
                // lock before any filesystem access or response writes.
                let payload = build_detail_json(
                    ItemDetails { info: &info, it: &item, tele: tele.as_ref(), pos: pos.as_ref() },
                    &folder,
                    &secret,
                    &settings,
                    &rule,
                    now_unix,
                );
                write_json_gz(&mut stream, "200 OK", &payload, client_accepts_gzip);
            }
            None => write_simple(&mut stream, "404 Not Found", "application/json", b"{\"error\":\"Not found or not authorized\"}"),
        }
        return;
    }

    let watch_rule = watch.and_then(|slug| {
        let cinema = slug.starts_with('v');
        let snap = snapshot.read();
        let mut ids = snap.file_rules.keys().filter(|id| {
            valor_player::download::lan_link::watch_path(id, cinema) == path_only
        });
        let id = ids.next()?;
        // Never pick an arbitrary file if two aliases collide.
        ids.next().is_none().then(|| (id.clone(), cinema))
    });
    if watch.is_some() && watch_rule.is_none() {
        write_simple(&mut stream, "404 Not Found", "text/plain", b"This file is no longer shared.");
        return;
    }
    let file_route = watch_rule.as_ref().map(|(id, _)| id.as_str())
        .or_else(|| path_only.strip_prefix("/api/valor/file/"));
    if matches!(method, "GET" | "HEAD") && (file_route.is_some() || path_only.starts_with("/api/valor/stream/")) {
        let auth_start=std::time::Instant::now();
        let fp;
        let target_info = {
            let snap = snapshot.read();
            let parsed_auth = extract_request_credentials(&headers, &query, &snap, now_unix);
            let rule_id = file_route;
            if let Some(id) = rule_id {
                let item = snap.file_rules.get(id).and_then(|i| snap.items.get(*i));
                let Some(item) = item.filter(|_| snap.settings.enabled && snap.settings.rules.iter()
                    .any(|r| r.id == id && r.is_active_at(now_unix))) else {
                    drop(snap);
                    write_simple(&mut stream, "404 Not Found", "text/plain", b"This file is no longer shared.");
                    return;
                };
                fp = item.fingerprint.clone();
            } else {
                fp = percent_decode(&path_only["/api/valor/stream/".len()..]);
            }
            if fp.is_empty() || fp.contains("..") || fp.contains('/') || fp.contains('\\') {
                write_simple(&mut stream, "400 Bad Request", "text/plain", b"Invalid stream identifier");
                return;
            }
            let authorized = authorized_item(&snap, now_unix, &parsed_auth, &fp);
            if rule_id.is_some() && authorized.is_none() {
                drop(snap);
                let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"VALOR file\"\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
                return;
            }
            if let (Some((id, cinema)), Some((_, rule))) = (&watch_rule, authorized) {
                let protected = rule.access_mode == "password";
                drop(snap);
                let _ = valor_player::download::lan_link::serve_watch(
                    &mut stream, &format!("/api/valor/file/{id}"), *cinema, protected, method == "HEAD",
                );
                return;
            }
            authorized
             .map(|(it, rule)| {
                let expiry = parsed_auth.stream_st.as_deref().and_then(|t|t.split_once('.')?.0.parse::<i64>().ok())
                    .or_else(||snap.sessions.get(parsed_auth.session_token.as_ref()?).map(|s|s.expires_at))
                    .unwrap_or(i64::MAX);
                (PathBuf::from(&it.file_path), it.title.clone(), it.height, it.size_bytes, it.duration, snap.settings.clone(), rule.clone(),expiry)
            })
        };
        let Some((file_path, media_title, src_height, src_bytes, src_duration, share_cfg, rule,access_until)) = target_info else {
            write_simple(&mut stream, "403 Forbidden", "text/plain", b"Unauthorized or expired share");
            return;
        };
        let preparing=query.get("prepare").is_some_and(|v|v=="1");
        if std::env::var_os("VALOR_REMOTE_TRACE").is_some() {
            eprintln!("remote access_us={} preparing={preparing}",auth_start.elapsed().as_micros());
        }
        // Leave workers available for playlist, segment and control requests,
        // even if multiple opens are waiting for the same cold encoder.
        let opens = snapshot.read().stream_opens.clone();
        let Some(_open) = StreamCounterGuard::try_enter(&opens, SHARE_WORKERS - 3) else {
            write_simple(&mut stream, "503 Service Unavailable", "text/plain", b"Stream capacity reached");
            return;
        };
        let viewer = query.get("viewer").filter(|s| s.len() == 32)
            .and_then(|s| u128::from_str_radix(s, 16).ok()).filter(|&id| id != 0);
        let peer_ip = stream
            .peer_addr()
            .map(|a| a.ip().to_string())
            .unwrap_or_else(|_| "LAN peer".to_string());
        let quality = query.get("quality").map(|s| s.as_str()).unwrap_or("original");
        let bw_kbps = query.get("bw_kbps").and_then(|s| s.parse::<u32>().ok());
        // Optional explicit track picks from the client player; -1/absent = default.
        let want_audio = query.get("aid").and_then(|s| s.parse::<usize>().ok());
        let want_sub = query.get("sid").and_then(|s| s.parse::<usize>().ok());
        let start_secs = query
            .get("t")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|t| *t > 0.0 && t.is_finite())
            .unwrap_or(0.0);
        let (active_streams, bytes_sent, recent_clients, stream_detail) = {
            let snap = snapshot.read();
            (
                snap.active_streams.clone(),
                snap.bytes_sent.clone(),
                snap.recent_clients.clone(),
                snap.active_stream_detail.clone(),
            )
        };
        recent_clients.lock().insert(peer_ip.clone(), now_unix);
        let audio = valor_core::path_utils::audio_mime(&file_path).is_some();
        if preparing && (audio || rule.one_play_only || share_cfg.stream_method=="pipe") {
            write_simple(&mut stream,"409 Conflict","text/plain",b"Cannot prepare");
            return;
        }
        if audio && method == "GET" && quality == "aac" && transcode_limit(&share_cfg) > 0 {
            if let Some(bin) = valor_cast::find_binary("ffmpeg") {
                let mut cmd = std::process::Command::new(bin);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                cmd.args(["-nostdin", "-v", "error", "-ss", &start_secs.to_string(), "-i"])
                    .arg(&file_path).args(["-map", "0:a:0", "-vn", "-c:a", "aac", "-b:a",
                        "160k", "-ac", "2", "-f", "adts", "pipe:1"])
                    .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
                if pipe_transcode(&mut stream, cmd, "audio/aac", &active_streams, &bytes_sent) {
                    return;
                }
            }
        }
        if !audio && method == "GET" && transcode_limit(&share_cfg) > 0 && !quality.eq_ignore_ascii_case("original") {
            let src_height = src_height.filter(|h| *h > 0).or_else(|| {
                valor_cast::probe_media(&file_path, 0.0, &[]).video.map(|v| v.height).filter(|h| *h > 0)
            });
            let explicit = query.get("rung").filter(|_| quality.eq_ignore_ascii_case("auto"))
                .and_then(|s| s.parse::<u32>().ok()).filter(|h| matches!(h, 360 | 480 | 720 | 1080 | 2160) || Some(*h) == src_height);
            let client_hdr = query.get("client").is_some_and(|c| c == "avplayer")
                && query.get("hdr").is_some_and(|v| v == "1");
            let target = explicit.or_else(|| resolve_transcode_height(quality, None, bw_kbps))
                .map(|h| if share_cfg.max_stream_height > 0 { h.min(share_cfg.max_stream_height) } else { h })
                // AVPlayer may need a codec change even without downscaling.
                .and_then(|h| share_rendition(h, src_height,
                    quality.eq_ignore_ascii_case("auto") && (
                        query.get("client").is_some_and(|c| c == "avplayer")
                        || exceeds_auto_budget(src_bytes, src_duration, src_height.unwrap_or(h), share_cfg.max_stream_bitrate_mbps)
                    )));
            if let Some(target_h) = target {
                let mut share_cfg = share_cfg;
                if quality.eq_ignore_ascii_case("auto") {
                    share_cfg.max_stream_bitrate_mbps = auto_video_cap(target_h, share_cfg.max_stream_bitrate_mbps);
                }
                if !preparing { *stream_detail.lock() = Some((
                    media_title.clone(),
                    peer_ip.clone(),
                    target_h,
                    format!("Transcode ({})", share_cfg.stream_encoder),
                    std::time::Instant::now(),
                )); }
                // Preferred: cached HLS session (seekable, resumable,
                // segments survive for replay). The legacy Matroska pipe
                // remains as fallback when session start fails.
                if share_cfg.stream_method != "pipe" {
                    let start_hls = |stream: &mut TcpStream, cfg: &ValorShareSettings| serve_hls_transcoded(
                        stream,
                        &snapshot,
                        &fp,
                        &media_title,
                        &file_path,
                        target_h,
                        start_secs,
                        cfg,
                        want_audio,
                        want_sub,
                        quality.eq_ignore_ascii_case("auto") && !query.contains_key("desktop"),
                        viewer, &rule, access_until, preparing, client_hdr,
                    );
                    if start_hls(&mut stream, &share_cfg) { return; }
                    if preparing {
                        write_simple(&mut stream,"503 Service Unavailable","text/plain",b"Preparation failed");
                        return;
                    }
                    let prefs = share_prefs(&share_cfg, target_h);
                    let available = valor_cast::transcode::encoders_for(&prefs);
                    if available.x264 && valor_cast::transcode::select_video_encoder(&prefs, &available).0 != "libx264" {
                        share_cfg.stream_encoder = "software".to_owned();
                        tracing::warn!("Retrying HLS using software encoding");
                        if start_hls(&mut stream, &share_cfg) { return; }
                    }
                    tracing::warn!("HLS startup failed for {fp}, falling back to pipe");
                }
                if let Some(id) = viewer { detach_viewer(&mut snapshot.read().hls_sessions.lock(), id); }
                if serve_transcoded_stream(
                    &mut stream,
                    &snapshot,
                    &file_path,
                    target_h,
                    start_secs,
                    &share_cfg,
                    StreamCounters { active_streams: &active_streams, bytes_sent: &bytes_sent },
                ) {
                    return;
                }
            }
        }
        if preparing {
            write_simple(&mut stream,"409 Conflict","text/plain",b"No rendition");
            return;
        }
        if method == "GET" {
            if let Some(id) = viewer { detach_viewer(&mut snapshot.read().hls_sessions.lock(), id); }
        }
        // Original / direct play with a resume offset: a 302 to the same
        // stream URL without `t` (and without `quality`, which would
        // re-resolve to a transcode) stops infinite redirect loops while
        // the client starts the plain file at byte 0 and applies its own
        // resume seek. Serving the file range directly here previously
        // restarted playback at 0 with no seek signal at all. The signed
        // `st` stream token (password rules) is carried over: dropping it
        // made the follow-up request 403 and resume dead on protected
        // shares. `resume=1` marks the URL so the redirect only fires once.
        if start_secs > 0.5 && quality.eq_ignore_ascii_case("original") && !query.contains_key("resume") {
            let st_suffix = query
                .get("st")
                .map(|st| format!("&st={}", st))
                .unwrap_or_default();
            let loc = format!("/api/valor/stream/{}?resume=1{}", fp, st_suffix);
            let hdr = format!(
                "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(hdr.as_bytes());
            return;
        }
        *stream_detail.lock() = Some((
            media_title,
            peer_ip,
            src_height.unwrap_or(1080),
            "Direct Play".to_string(),
            std::time::Instant::now(),
        ));
        let range_hdr = headers.get("range").map(|s| s.as_str());
        let offline = headers.get("x-valor-offline").is_some_and(|v| v=="1");
        if offline && std::env::var_os("VALOR_DISABLE_OFFLINE").is_some(){
            write_simple(&mut stream,"403 Forbidden","text/plain",b"Offline disabled");
            return;
        }
        if offline && (rule.one_play_only || quality != "original") {
            write_simple(&mut stream, "403 Forbidden", "text/plain", b"Original unavailable for offline use");
            return;
        }
        // Reuse only unambiguous, explicitly persistent bodyless range reads.
        // Re-enter request parsing and authorization on every request.
        static POOL:AtomicUsize=AtomicUsize::new(0);
        let persistent=reuse_left>0 && !offline && range_hdr.is_some()
            && headers.get("connection").is_some_and(|v|v.eq_ignore_ascii_case("keep-alive"))
            && !headers.contains_key("transfer-encoding") && !headers.contains_key("content-length")
            && buf.len()==header_end && std::env::var_os("VALOR_CLOSE_RANGES").is_none();
        let slot=persistent.then(||StreamCounterGuard::try_enter(&POOL,3)).flatten();
        let complete=serve_file_range(
            &mut stream,
            &file_path,
            RangeRequest {
                head_only: method == "HEAD",
                range_hdr,
                if_range: headers.get("if-range").map(String::as_str),
            },
            offline,
            slot.is_some(),
            StreamCounters { active_streams: &active_streams, bytes_sent: &bytes_sent },
        );
        drop(_open);
        if complete && slot.is_some() {
            let _=stream.set_read_timeout(Some(Duration::from_millis(200)));
            if matches!(stream.peek(&mut [0;1]),Ok(1)){
                drop(slot);
                handle_http_client(stream,snapshot,handshakes,changes_tx,reuse_left-1);
            }
        }
        return;
    }

    if (method == "GET" || method == "HEAD") && path_only.starts_with("/api/valor/hls/") {
        let rest = &path_only["/api/valor/hls/".len()..];
        // file_part keeps the FULL remainder (not split_once) so ABR nested
        // paths like "v720/seg_00001.m4s" survive intact.
        if let Some((sid, file_part)) = rest.split_once('/') {
            let range_hdr = headers.get("range").map(|s| s.as_str());
            let offset = query.get("offset").and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0);
            if serve_share_hls_file(
                &mut stream,
                &snapshot,
                (sid, file_part),
                method == "HEAD",
                range_hdr,
                client_accepts_gzip,
                offset,
            ) {
                return;
            }
        }
        write_simple(&mut stream, "404 Not Found", "text/plain", b"HLS session unavailable");
        return;
    }

    if method == "GET" && path_only.starts_with("/api/valor/thumb/") {
        let fp = percent_decode(&path_only["/api/valor/thumb/".len()..]);
        let thumb_path = {
            let snap = snapshot.read();
            let parsed_auth = extract_request_credentials(&headers, &query, &snap, now_unix);
            let allowed = authorized_item(&snap, now_unix, &parsed_auth, &fp).is_some();
            if allowed {
                snap.thumb_dir
                    .as_ref()
                    .map(|d| d.join(format!("{fp}.jpg")))
                    .filter(|p| p.is_file())
            } else {
                None
            }
        };
        if let Some(tp) = thumb_path {
            if let Ok(bytes) = std::fs::read(&tp) {
                write_simple(&mut stream, "200 OK", "image/jpeg", &bytes);
                return;
            }
        }
        write_simple(&mut stream, "404 Not Found", "text/plain", b"Thumbnail not found");
        return;
    }

    if method == "POST" && path_only == "/api/valor/sync/create" {
        let Ok(mut room) = serde_json::from_slice::<SyncPlayRoom>(&body) else {
            write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Invalid sync room\"}");
            return;
        };
        if room.room_code.trim().is_empty() {
            room.room_code = generate_random_hex(3).to_ascii_uppercase();
        }
        room.updated_at_ms = chrono::Utc::now().timestamp_millis();
        let mut snap = snapshot.write();
        snap.sync_rooms.insert(room.room_code.clone(), room.clone());
        write_json_gz(&mut stream, "200 OK", &room, client_accepts_gzip);
        return;
    }

    if method == "POST" && path_only == "/api/valor/sync/join" {
        #[derive(Deserialize)]
        struct JoinReq {
            room_code: String,
            peer_name: String,
        }
        let Ok(req) = serde_json::from_slice::<JoinReq>(&body) else {
            write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Invalid JSON\"}");
            return;
        };
        let mut snap = snapshot.write();
        if let Some(room) = snap.sync_rooms.get_mut(req.room_code.trim()) {
            let p = req.peer_name.trim().to_string();
            if !p.is_empty() && !room.participants.iter().any(|x| x == &p) {
                room.participants.push(p);
            }
            write_json_gz(&mut stream, "200 OK", room, client_accepts_gzip);
        } else {
            write_simple(&mut stream, "404 Not Found", "application/json", b"{\"error\":\"Room not found\"}");
        }
        return;
    }

    if method == "POST" && path_only == "/api/valor/sync/update" {
        #[derive(Deserialize)]
        struct UpdateReq {
            room_code: String,
            position_secs: f64,
            is_playing: bool,
        }
        let Ok(req) = serde_json::from_slice::<UpdateReq>(&body) else {
            write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Invalid JSON\"}");
            return;
        };
        let mut snap = snapshot.write();
        if let Some(room) = snap.sync_rooms.get_mut(req.room_code.trim()) {
            room.position_secs = req.position_secs;
            room.is_playing = req.is_playing;
            room.updated_at_ms = chrono::Utc::now().timestamp_millis();
            write_json_gz(&mut stream, "200 OK", room, client_accepts_gzip);
        } else {
            write_simple(&mut stream, "404 Not Found", "application/json", b"{\"error\":\"Room not found\"}");
        }
        return;
    }

    if method == "GET" && path_only == "/api/valor/sync/state" {
        let code = query.get("room").map(|s| s.trim()).unwrap_or("");
        let snap = snapshot.read();
        if let Some(room) = snap.sync_rooms.get(code) {
            write_json_gz(&mut stream, "200 OK", room, client_accepts_gzip);
        } else {
            write_simple(&mut stream, "404 Not Found", "application/json", b"{\"error\":\"Room not found\"}");
        }
        return;
    }

    if method == "POST" && path_only == "/api/valor/sync/invite" {
        let Ok(inv) = serde_json::from_slice::<SyncPlayInviteDto>(&body) else {
            write_simple(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"Invalid invite\"}");
            return;
        };
        let mut snap = snapshot.write();
        snap.pending_invites.push(inv);
        if snap.pending_invites.len() > 20 {
            snap.pending_invites.remove(0);
        }
        write_json_gz(&mut stream, "200 OK", &serde_json::json!({ "ok": true }), client_accepts_gzip);
        return;
    }

    if method == "POST" && path_only == "/api/valor/ping" {
        let snap = snapshot.read();
        write_json_gz(
            &mut stream,
            "200 OK",
            &serde_json::json!({
                "ok": true,
                "server_name": snap.settings.server_name,
            }),
            client_accepts_gzip,
        );
        return;
    }

    write_simple(&mut stream, "404 Not Found", "text/plain", b"Not found");
}

fn write_json_gz<T: Serialize>(stream: &mut TcpStream, status: &str, payload: &T, accept_gzip: bool) {
    if let Ok(bytes) = serde_json::to_vec(payload) {
        write_simple_gz(stream, status, "application/json", &bytes, accept_gzip);
    }
}

pub(crate) fn accepts_gzip(headers: &HashMap<String, String>) -> bool {
    headers.get("accept-encoding").is_some_and(|v| valor_cast::http_gzip::accepts_gzip(v))
}

/// Gzip `body` when the client accepts it and the payload is worth it
/// (>= 256 bytes, compressible type). Returns (bytes, was_gzipped).
pub(crate) fn maybe_gzip(
    body: &[u8],
    content_type: &str,
    accept_gzip: bool,
) -> (Vec<u8>, bool) {
    if accept_gzip && body.len() >= 256 && valor_cast::http_gzip::compressible(content_type) {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write as _;
        let mut enc = GzEncoder::new(Vec::with_capacity(body.len() / 3), Compression::fast());
        if enc.write_all(body).is_ok() {
            if let Ok(out) = enc.finish() {
                if out.len() < body.len() {
                    return (out, true);
                }
            }
        }
    }
    (body.to_vec(), false)
}

fn write_simple(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    write_simple_gz(stream, status, content_type, body, false);
}

/// Like `write_simple` but negotiates gzip + proper cache headers.
/// HLS playlists: short-lived cache (segments are immutable but the
/// playlist advances); JSON/catalog: no-store (auth-scoped).
fn write_simple_gz(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    accept_gzip: bool,
) {
    let date = chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let headers = format!(
        "HTTP/1.1 {status}\r\nDate: {date}\r\nContent-Type: {content_type}\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\n"
    );
    let _ = valor_cast::http_gzip::write_response(&mut *stream, headers, content_type, body, accept_gzip);
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

/// Decompress a gzipped request/response body. Returns None on any
/// error (caller falls back to the raw bytes).
pub(crate) fn gunzip_body(body: &[u8]) -> Option<Vec<u8>> {
    gunzip_limited(body, 8 * 1024 * 1024)
}

pub(crate) fn gunzip_limited(body: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(body.len().min(1024 * 1024));
    flate2::read::GzDecoder::new(body).take((limit + 1) as u64).read_to_end(&mut decoded).ok()?;
    (decoded.len() <= limit).then_some(decoded)
}

/// Gzip a JSON request body for sync peers (>= 256 bytes only; tiny
/// payloads are sent plain). Returns (bytes, gzipped).
pub(crate) fn gzip_request_body(body: &[u8]) -> (Vec<u8>, bool) {
    maybe_gzip(body, "application/json", true)
}

fn mime_for_path(path: &Path) -> &'static str {
    if let Some(mime) = valor_core::path_utils::audio_mime(path) {
        return mime;
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("mp4" | "m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("ts") => "video/mp2t",
        _ => "application/octet-stream",
    }
}

fn transcode_limit(cfg: &ValorShareSettings) -> u32 {
    if !cfg.allow_transcoding || valor_cast::find_binary("ffmpeg").is_none() { 0 }
    else if cfg.max_stream_height == 0 { 1080 } else { cfg.max_stream_height.min(1080) }
}

// Same-resolution Auto requests can still need a bitrate reduction.
fn exceeds_auto_budget(bytes: u64, seconds: f64, height: u32, configured: u32) -> bool {
    seconds > 0.0 && bytes as f64 * 8.0 > seconds * 1_000_000.0 * auto_video_cap(height, configured) as f64
}

fn auto_video_cap(height: u32, configured: u32) -> u32 {
    let budget = match height { 0..=360 => 1, 361..=480 => 2, 481..=720 => 4, _ => 8 };
    if configured > 0 { budget.min(configured) } else { budget }
}

fn audio_qualities(transcode: bool) -> Vec<String> {
    let mut choices = vec!["Original".into()];
    if transcode { choices.push("AAC".into()); }
    choices
}

fn share_quality_ladder(height: Option<u32>, limit: u32) -> Vec<String> {
    let mut ladder = quality_ladder_for_height(height, limit > 0);
    ladder.retain(|q| q.trim_end_matches('p').parse::<u32>().map_or(true, |h| h <= limit));
    ladder
}

fn share_stream_path(fp: &str, suffix: &str, height: Option<u32>, limit: u32) -> String {
    let sep = if suffix.is_empty() { "?" } else { "&" };
    format!("/api/valor/stream/{fp}{suffix}{sep}src_h={}&limit_h={limit}", height.unwrap_or(0))
}

struct ItemDetails<'a> {
    info: &'a LibraryMatch,
    it: &'a MediaItem,
    tele: Option<&'a valor_core::models::MediaTelemetry>,
    pos: Option<&'a PlaybackPosition>,
}

fn build_detail_json(
    ItemDetails { info, it, tele, pos }: ItemDetails<'_>,
    folder: &str,
    secret: &[u8; 32],
    settings: &ValorShareSettings,
    rule: &ValorShareRule,
    now_unix: i64,
) -> serde_json::Value {
    let audio = valor_core::path_utils::audio_mime(Path::new(&it.file_path)).is_some();
    let allow_transcoding = transcode_limit(settings) > 0;
    let limit = if audio { 0 } else { transcode_limit(settings) };
    let tmdb_id = info.metadata.tmdb_id;
    let probe = valor_cast::probe_media(Path::new(&it.file_path), it.duration, &[]);
    let duration = if probe.duration_secs > 0.0 { probe.duration_secs } else { it.duration };
    let size = if probe.size_bytes > 0 { probe.size_bytes } else { it.size_bytes };
    let bitrate = if duration > 0.0 && size > 0 { Some(((size as f64 * 8.0 / 1000.0) / duration) as u64) } else { None };
    let st_suffix = if rule.access_mode == "password" {
        format!("?st={}", sign_stream_url_token(secret, &it.fingerprint, now_unix + 12 * 3600))
    } else { String::new() };
    let height = it.height.filter(|h| *h > 0).or_else(|| probe.video.as_ref().map(|v| v.height).filter(|h| *h > 0));
    let mut stream_base = share_stream_path(&it.fingerprint, &st_suffix, height, limit);
    if !rule.one_play_only && settings.stream_method!="pipe" && limit>0 {stream_base.push_str("&prep=1");}
    let join_q = |base: &str, q: &str| format!("{base}&quality={q}");
    let ladder = if audio { audio_qualities(allow_transcoding) } else { share_quality_ladder(height, limit) };
    let stream_url = if !audio && allow_transcoding { join_q(&stream_base, "auto") } else { stream_base.clone() };
    let qualities: Vec<serde_json::Value> = ladder.iter().map(|label| {
        let token = label.to_ascii_lowercase();
        serde_json::json!({
            "label": label,
            "token": token,
            "url": join_q(&stream_base, &token),
        })
    }).collect();
    let audio_tracks: Vec<serde_json::Value> = probe.audio_tracks.iter().map(|t| serde_json::json!({
        "index": t.index, "language": t.language, "title": t.title, "codec": t.codec,
    })).collect();
    let subtitle_tracks: Vec<serde_json::Value> = probe.subtitle_tracks.iter().map(|t| serde_json::json!({
        "index": t.index, "language": t.language, "title": t.title, "codec": t.codec, "external": t.external_path.is_some(),
    })).collect();
    serde_json::json!({
        "fingerprint": it.fingerprint,
        "title": info.title,
        "overview": info.details.overview,
        "episode_overview": info.details.episode_overview,
        "certification": info.details.certification,
        "imdb_id": info.details.imdb,
        "directors": info.details.directors,
        "cast": info.details.cast.iter().map(|(name,role)| serde_json::json!({"name":name,"role":role})).collect::<Vec<_>>(),
        "file_name": Path::new(&it.file_path).file_name().map(|n| n.to_string_lossy().to_string()),
        "folder": folder,
        "kind": if audio { "music" } else { info.wire_kind() },
        "media_kind": if audio { "music" } else { info.media_kind() },
        "series_name": info.series,
        "season_number": info.season,
        "episode_number": info.episode,
        "episode_title": info.episode_title,
        "year": info.metadata.year,
        "duration_secs": duration,
        "size_bytes": size,
        "width": it.width.or_else(|| probe.video.as_ref().map(|v| v.width)),
        "height": height,
        "video_codec": it.video_codec.clone().or_else(|| probe.video.as_ref().map(|v| v.codec.clone())),
        "audio_codec": it.audio_codec.clone().or_else(|| probe.audio_tracks.first().map(|a| a.codec.clone())),
        "container": Path::new(&it.file_path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()),
        "bitrate_kbps": bitrate,
        "is_hdr": it.is_hdr || probe.video.as_ref().is_some_and(|v| v.is_hdr),
        "tmdb_id": tmdb_id,
        "tmdb_rating": tele.map(|t| t.vote_average).filter(|v| *v > 0.).or_else(|| (info.details.rating > 0.).then_some(info.details.rating)),
        "genres": tele.filter(|t| !t.genres.is_empty()).map(|t| &t.genres).unwrap_or(&info.details.genres),
        "audio_tracks": audio_tracks,
        "subtitle_tracks": subtitle_tracks,
        "position_secs": pos.map(|pp| pp.position_secs).unwrap_or(0.0),
        "completed": pos.map(|pp| pp.completed).unwrap_or(false),
        "stream_url": stream_url,
        "direct_stream_url": stream_base,
        "hls_stream_url": if !audio && allow_transcoding { Some(join_q(&stream_base, "auto")) } else { None },
        "thumb_url": format!("/api/valor/thumb/{}{}", it.fingerprint, st_suffix),
        "qualities": qualities,
        "quality_ladder": ladder,
        "transcoding": allow_transcoding,
        "server_name": settings.server_name,
    })
}

pub fn quality_ladder_for_height(src_height: Option<u32>, allow_transcoding: bool) -> Vec<String> {
    let h = src_height.unwrap_or(1080);
    let mut ladder = vec!["Auto".to_string(), "Original".to_string()];
    if allow_transcoding {
        for q in [1080u32, 720, 480, 360] {
            if q < h {
                ladder.push(format!("{q}p"));
            }
        }
    }
    ladder
}

pub fn auto_quality_height(bw_kbps: u32, src_height: Option<u32>) -> u32 {
    valor_player::service::auto_height_for_bw(bw_kbps, src_height.unwrap_or(1080))
}

/// Insert (or refresh) `#EXT-X-START:TIME-OFFSET=<begin>` in an HLS
/// playlist. Idempotent: an existing EXT-X-START line is replaced.
pub fn stamp_hls_start_offset(playlist: &[u8], begin_secs: f64) -> String {
    let text = String::from_utf8_lossy(playlist);
    let tag = format!("#EXT-X-START:TIME-OFFSET={:.3}", begin_secs.max(0.0));
    let mut out: Vec<String> = Vec::with_capacity(text.lines().count() + 1);
    let mut inserted = false;
    for line in text.lines() {
        if line.starts_with("#EXT-X-START") {
            if !inserted {
                out.push(tag.clone());
                inserted = true;
            }
            continue;
        }
        out.push(line.to_string());
        if !inserted && line.starts_with("#EXTM3U") {
            out.push(tag.clone());
            inserted = true;
        }
    }
    if !inserted {
        out.insert(0, tag);
    }
    let mut body = out.join("\n");
    body.push('\n');
    body
}

fn share_rendition(request: u32, source: Option<u32>, allow_native_height: bool) -> Option<u32> {
    match source.filter(|&h| h > 0) {
        Some(h) if request >= h => allow_native_height.then_some(h),
        _ => Some(request),
    }
}

pub fn resolve_transcode_height(
    quality: &str,
    src_height: Option<u32>,
    bw_kbps: Option<u32>,
) -> Option<u32> {
    let max_h = src_height.unwrap_or(2160).max(240);
    let q = quality.trim().to_ascii_lowercase();
    let desired = match q.as_str() {
        "" | "original" | "direct" => return None,
        "1080p" | "1080" => Some(1080),
        "720p" | "720" => Some(720),
        "480p" | "480" => Some(480),
        "360p" | "360" => Some(360),
        "auto" => Some(bw_kbps.map_or(720, |bw| auto_quality_height(bw, Some(1080)))),
        _ => None,
    }?;
    if desired >= max_h {
        None
    } else {
        Some(desired)
    }
}

fn http_json_request<R: serde::de::DeserializeOwned>(
    base_url: &str,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<R, String> {
    peer_json_request(base_url, method, path, body, &[])
}

pub(crate) fn peer_json_request<R: serde::de::DeserializeOwned>(
    base_url: &str, method: &str, path: &str, body: Option<&[u8]>, headers: &[(&str, &str)],
) -> Result<R, String> {
    peer_request(base_url, method, path, body, headers, |bytes| {
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid JSON response: {e}"))
    })
}

pub(crate) fn thumbnail_bytes(base: &str, path: &str) -> Result<Vec<u8>, String> {
    peer_request(base, "GET", path, None, &[], |bytes| {
        if bytes.starts_with(&[0xff, 0xd8]) && bytes.ends_with(&[0xff, 0xd9]) {
            Ok(bytes.to_vec())
        } else {
            Err("Invalid JPEG thumbnail".into())
        }
    })
}

fn peer_request<R>(
    base_url: &str, method: &str, path: &str, body: Option<&[u8]>, headers: &[(&str, &str)],
    decode: impl FnOnce(&[u8]) -> Result<R, String>,
) -> Result<R, String> {
    if path.contains(['\r','\n']) || base_url.contains(['\r','\n']) { return Err("Invalid URL".into()); }
    let trimmed = base_url
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let (authority, prefix) = trimmed.split_once('/').unwrap_or((trimmed, ""));
    let host_port = if authority.contains(':') { authority.to_owned() } else { format!("{authority}:80") };
    let path = if prefix.is_empty() { path.to_owned() } else { format!("/{prefix}{path}") };
    let addr: SocketAddr = host_port
        .parse()
        .or_else(|_| {
            use std::net::ToSocketAddrs;
            host_port
                .to_socket_addrs()
                .map_err(|e| e.to_string())?
                .next()
                .ok_or_else(|| format!("Cannot resolve {host_port}"))
        })
        .map_err(|e| format!("Invalid peer address '{host_port}': {e}"))?;

    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1800))
        .map_err(|e| format!("Connection failed: {e}"))?;
    let timeout = if path.starts_with("/api/valor/items") { 10 } else { 3 };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(timeout)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(2500)));

    let payload = body.unwrap_or(&[]);
    let (wire_payload, req_gzipped) = if body.is_some() && !payload.is_empty() {
        gzip_request_body(payload)
    } else {
        (payload.to_vec(), false)
    };
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nAccept-Encoding: gzip\r\nConnection: close\r\n"
    );
    for (name, value) in headers {
        if value.contains(['\r', '\n']) { return Err("Invalid header".into()); }
        req.push_str(&format!("{name}: {value}\r\n"));
    }
    if body.is_some() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            wire_payload.len()
        ));
        if req_gzipped {
            req.push_str("Content-Encoding: gzip\r\n");
        }
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .and_then(|_| {
            if !wire_payload.is_empty() {
                stream.write_all(&wire_payload)
            } else {
                Ok(())
            }
        })
        .map_err(|e| format!("Write failed: {e}"))?;

    let mut raw = Vec::new();
    let max = if path.contains("/api/valor/items") { 64 * 1024 * 1024 } else { 8 * 1024 * 1024 };
    stream.take((max + 1) as u64).read_to_end(&mut raw).map_err(|e| format!("Reading peer reply failed: {e}"))?;
    if raw.len() > max { return Err("Peer response exceeds size limit".into()); }
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "Malformed HTTP response".to_string())?;
    let head = String::from_utf8_lossy(&raw[..header_end]);
    let status_line = head.lines().next().unwrap_or("");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let resp_body_gzipped = head
        .lines()
        .any(|l| {
            let low = l.to_ascii_lowercase();
            low.starts_with("content-encoding:") && low.contains("gzip")
        });
    let resp_body_owned: Vec<u8>;
    let resp_body: &[u8] = if resp_body_gzipped {
        match gunzip_limited(&raw[header_end + 4..], max) {
            Some(decoded) => {
                resp_body_owned = decoded;
                &resp_body_owned
            }
            None => return Err("Invalid or excessive compressed response".into()),
        }
    } else {
        &raw[header_end + 4..]
    };
    if !(200..300).contains(&status_code) {
        let msg = String::from_utf8_lossy(resp_body);
        return Err(format!("HTTP {status_code}: {}", msg.trim()));
    }
    decode(resp_body)
}

pub fn sync_play_join(
    host_base_url: &str,
    room_code: &str,
    peer_name: &str,
) -> Result<SyncPlayRoom, String> {
    let body = serde_json::json!({
        "room_code": room_code.trim(),
        "peer_name": peer_name.trim(),
    });
    let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    http_json_request(host_base_url, "POST", "/api/valor/sync/join", Some(&bytes))
}

pub fn sync_play_update(
    host_base_url: &str,
    room_code: &str,
    position_secs: f64,
    is_playing: bool,
) -> Result<SyncPlayRoom, String> {
    let body = serde_json::json!({
        "room_code": room_code.trim(),
        "position_secs": position_secs,
        "is_playing": is_playing,
    });
    let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    http_json_request(host_base_url, "POST", "/api/valor/sync/update", Some(&bytes))
}

pub fn sync_play_state(host_base_url: &str, room_code: &str) -> Result<SyncPlayRoom, String> {
    let path = format!("/api/valor/sync/state?room={}", room_code.trim());
    http_json_request(host_base_url, "GET", &path, None)
}

pub fn sync_play_invite(peer_base_url: &str, invite: &SyncPlayInviteDto) -> Result<(), String> {
    let bytes = serde_json::to_vec(invite).map_err(|e| e.to_string())?;
    let _: serde_json::Value =
        http_json_request(peer_base_url, "POST", "/api/valor/sync/invite", Some(&bytes))?;
    Ok(())
}

struct StreamCounterGuard<'a> {
    counter: &'a AtomicUsize,
}

impl<'a> StreamCounterGuard<'a> {
    fn try_enter(counter: &'a AtomicUsize, limit: usize) -> Option<Self> {
        counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < limit).then_some(n + 1))
            .ok().map(|_| Self { counter })
    }

    fn enter(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self { counter }
    }
}

impl Drop for StreamCounterGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::Relaxed);
    }
}

fn share_segment_cache_root(_snapshot: &Arc<RwLock<ValorShareSnapshot>>) -> PathBuf {
    #[cfg(test)]
    { _snapshot.read().segment_dir.path().to_owned() }
    #[cfg(not(test))]
    { valor_player::service::valor_cache_root().join("share-hls") }
}

fn share_prefs(cfg: &ValorShareSettings, target_height: u32) -> valor_core::settings::CastPreferences {
    valor_core::settings::CastPreferences {
        max_height: target_height,
        max_bitrate_mbps: cfg.max_stream_bitrate_mbps,
        preferred_encoder: cfg.stream_encoder.clone(),
        force_sdr: cfg.stream_force_sdr,
        force_stereo: cfg.stream_force_stereo,
        normalize_loudness: cfg.stream_normalize_loudness,
        always_burn_subtitles: cfg.stream_burn_subtitles,
        ..Default::default()
    }
}

/// Start (or reuse) a cached HLS session and redirect the player to its
/// playlist. Returns true when the response was fully handled.
#[allow(clippy::too_many_arguments)]
fn serve_hls_transcoded(
    stream: &mut TcpStream,
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    fingerprint: &str,
    media_title: &str,
    file_path: &Path,
    target_height: u32,
    start_secs: f64,
    cfg: &ValorShareSettings,
    want_audio: Option<usize>,
    want_sub: Option<usize>,
    adaptive_client: bool,
    viewer: Option<u128>,
    rule: &ValorShareRule,
    access_until: i64,
    preparing: bool,
    hdr_capable: bool,
) -> bool {
    if !file_path.is_file() {
        return false;
    }
    let started = std::time::Instant::now();
    let probe = valor_cast::probe_media(file_path, 0.0, &[]);
    let prefs = share_prefs(cfg, target_height);
    let avail = valor_cast::transcode::encoders_for(&prefs);
    let sel_audio = want_audio
        .filter(|&a| a < probe.audio_tracks.len())
        .unwrap_or(0);
    let sel_sub = want_sub.filter(|&si| si < probe.subtitle_tracks.len());
    // Use AirPlay profile (HDR + up to 4K) for HDR-capable AVPlayer clients
    // when the server hasn't forced SDR; keep WebReceiver for browsers.
    let target_protocol = if hdr_capable && !cfg.stream_force_sdr {
        valor_cast::CastProtocol::AirPlay
    } else {
        valor_cast::CastProtocol::WebReceiver
    };
    let mut plan = valor_cast::plan_cast_route(
        &probe,
        target_protocol,
        sel_audio,
        sel_sub,
        &prefs,
        &avail,
    );
    // FFmpeg subtitle ordinals include image tracks, which WebVTT cannot encode.
    if !plan.burn_subtitles && plan.selected_subtitle_idx.is_none() {
        plan.selected_subtitle_idx = probe.subtitle_tracks.iter()
            .find(|track| !track.is_image && track.external_path.is_none())
            .map(|track| track.index);
    }
    let cpu = plan.ffmpeg_encoder == "libx264";
    let budget = valor_cast::cpu::CpuBudget::local();
    if cpu && !avail.x264 {
        write_simple(stream, "503 Service Unavailable", "text/plain", b"CPU encoding requires FFmpeg with libx264");
        return true;
    }
    let use_abr = adaptive_client && target_height >= 480 && plan.mode == valor_cast::CastRouteMode::HlsTranscode
        && (matches!(plan.ffmpeg_encoder, "h264_nvenc" | "h264_qsv" | "h264_amf" | "h264_videotoolbox")
            || (cpu && !plan.force_sdr && budget.can_run_ladder(target_height, plan.source_fps)))
        && !plan.burn_subtitles && plan.subtitle_track_count == 0;
    // A native-height bitrate conversion has no scale filter in the base
    // plan. Give the ladder its actual top instead of defaulting to 1080p.
    if use_abr && plan.scale_height.is_none() {
        plan.scale_height = Some(target_height);
    }
    let root = share_segment_cache_root(snapshot);
    // Profile excludes the seek time. A single writer owns each output
    // directory and all clients in its encoded range may share the files.
    // Decoder warm-up can complete between simultaneous opens. It does
    // not change the encoded format, so it must not split a live session.
    let mut profile_plan = plan.clone();
    profile_plan.nvdec = false;
    let policy = format!("v4/{target_protocol:?}/{sel_audio}/{sel_sub:?}/{profile_plan:?}/{use_abr}/{target_height}/{}/{:?}", probe.size_bytes, cfg.stream_encoder);
    let hash = runtime::key(file_path, fingerprint, &policy);
    let profile = hash.clone().unwrap_or(policy);
    let archives = snapshot.read().archives.clone();
    let eligible = rule.access_mode=="open" && rule.expires_at_unix.is_none() && !rule.one_play_only && hash.is_some() && !use_abr && !plan.burn_subtitles && plan.subtitle_track_count == 0 && probe.duration_secs > 0.0;
    let saved = hash.as_ref().filter(|_| eligible && start_secs < probe.duration_secs)
        .and_then(|key| archives.find(&root, key)).filter(|dir| runtime::valid(dir, probe.duration_secs));
    let sessions = snapshot.read().hls_sessions.clone();
    let pipes = snapshot.read().cpu_pipes.clone();
    // Terminating an old FFmpeg process can block. Release the map first.
    let mut retired = None;
    let (session_id, handle, offset, reused, encoder) = {
        let mut map = sessions.lock();
        if !preparing {if let Some(id) = viewer { detach_viewer(&mut map, id); }}
        let reuse = map.iter_mut().find(|(_, s)| {
            let offset = start_secs - s.begin_secs;
            if s.rule != *rule || s.access_until != access_until || s.fingerprint != fingerprint || s.profile != profile || offset < 0.0
                || (use_abr && offset > 0.001) { return false; }
            let finished = s.handle.progress.lock().finished;
            if finished {
                return start_secs < s.handle.encoded_upto_secs() && s.dir.join("master.m3u8").is_file();
            }
            s.handle.is_alive() && (offset < 0.001 || s.prepared_until.is_some_and(|t|start_secs<t) || s.handle.encoded_upto_secs() >= start_secs + 2.0)
        });
        if let Some((id, s)) = reuse {
            if !preparing { s.viewers.join(viewer); }
            s.last_access = std::time::Instant::now();
            (id.clone(), s.handle.clone(), start_secs - s.begin_secs, true, s.encoder)
        } else if let Some(dir) = saved.filter(|d| d.join("master.m3u8").is_file()) {
            let id = generate_random_hex(16);
            let handle = valor_cast::HlsTranscodeSession::completed(dir.clone(), probe.duration_secs);
            let mut viewers = Viewers::default();
            if !preparing { viewers.join(viewer); }
            map.insert(id.clone(), ShareHlsSession {
                prepared_until:None,_temporary:None,rule:rule.clone(),access_until,
                title: media_title.to_owned(), encoder_label: "HLS (disk cache)".into(),
                dir, fingerprint: fingerprint.to_owned(), height: target_height,
                begin_secs: 0.0, handle: handle.clone(), started, abr: false,
                last_access: started, profile, viewers, cpu: false,
                encoder: "cache", contexts: 0, pace: Default::default(),
            });
            (id, handle, start_secs, true, "cache")
        } else {
            let busy = map.values().filter(|s| s.handle.is_alive() && !s.handle.progress.lock().finished).count();
            let cpu_capacity = cpu_jobs(&map, &pipes) < budget.max_jobs();
            if cfg.stream_encoder.eq_ignore_ascii_case("auto") && (!use_abr || (!plan.force_sdr && budget.can_run_ladder(target_height, plan.source_fps))) {
                runtime::schedule(&mut plan, &avail, &map, cpu_capacity);
            }
            let encoder = plan.ffmpeg_encoder;
            let cpu = encoder == "libx264";
            let cpu_full = cpu && !cpu_capacity;
            if preparing && (cpu_full || busy >= MAX_HLS_ENCODERS || use_abr) {
                drop(map);
                write_simple(stream,"503 Service Unavailable","text/plain",b"No spare encoder");
                return true;
            }
            if cpu_full || busy >= MAX_HLS_ENCODERS {
                // Rapid seeks may fill all slots during the grace period.
                // Only reclaim an abandoned encoder with no in-flight readers.
                let stale = map.iter().filter(|(_, s)| (!cpu_full || s.cpu) && s.viewers.abandoned()
                    && Arc::strong_count(&s.handle) == 1 && s.handle.is_alive() && !s.handle.progress.lock().finished)
                    .min_by_key(|(_, s)| s.last_access).map(|(id, _)| id.clone());
                if let Some(stale) = stale {
                    retired = map.remove(&stale);
                } else {
                    drop(map);
                    write_simple(stream, "503 Service Unavailable", "text/plain", b"Encoder capacity reached");
                    return true;
                }
            }
            let id = generate_random_hex(16);
            let dir = match hash {
                Some(key) if eligible && start_secs == 0.0 => root.join(format!("{key}_{id}")),
                _ => root.join(&id),
            };
            // Only complete, public, non-expiring zero-based variants may survive the session.
            let temporary=if !eligible || start_secs>0. {
                if std::fs::create_dir_all(&root).is_err(){return false;}
                let Ok(tmp)=tempfile::Builder::new().prefix("transient-").tempdir_in(&root) else {return false};
                Some(tmp)
            } else {None};
            let dir=temporary.as_ref().map(|t|t.path().to_owned()).unwrap_or(dir);
            let contexts = if !use_abr { 1 } else if cpu { 2 } else {
                valor_cast::transcode::abr_ladder_for(target_height, plan.hevc_hw && encoder == "h264_nvenc").len()
            };
            let opts = valor_cast::transcode::HlsCacheOptions {
                keep_segments: true, segment_seconds: 2.0, fmp4: use_abr,
                abr_ladder: use_abr, throttle_ahead_secs: if busy >= 2 { 36.0 } else { 60.0 },
            };
            let handle = match valor_cast::HlsTranscodeSession::start_in_dir_arc(
                file_path, &dir, start_secs, probe.duration_secs.max(1.0), &plan, &opts,
            ) {
                Ok(h) => h,
                Err(err) => {
                    tracing::warn!("HLS startup failed: {err}");
                    return false;
                }
            };
            handle.set_playhead_secs(start_secs.max(0.001));
            let mut viewers = Viewers::default();
            if !preparing { viewers.join(viewer); }
            map.insert(id.clone(), ShareHlsSession {
                prepared_until:None,_temporary:temporary,rule:rule.clone(),access_until,
                title: media_title.to_owned(), encoder_label: format!("HLS ({encoder})"),
                dir, fingerprint: fingerprint.to_string(), height: target_height,
                begin_secs: start_secs, handle: handle.clone(), started, abr: use_abr,
                last_access: started, profile, viewers, cpu, encoder, contexts, pace: Default::default(),
            });
            (id, handle, 0.0, false, encoder)
        }
    };
    drop(retired);
    let master = handle.output_dir.join("master.m3u8");
    if preparing {
        // FFmpeg publishes the playlist after atomically renaming its independent TS segments.
        // Wait for the segment covering the advancing playhead, not just a playlist header.
        let mut ready=None;
        while started.elapsed()<Duration::from_secs(4) {
            let frontier=offset+started.elapsed().as_secs_f64()+0.25;
            if let Some(end)=runtime::independent_at(&handle.output_dir,frontier){
                ready=Some(end);
                break;
            }
            if !handle.is_alive() {break;}
            std::thread::sleep(Duration::from_millis(25));
        }
        if let Some(end)=ready {
            if let Some(s)=sessions.lock().get_mut(&session_id) {
                s.last_access=std::time::Instant::now();
                s.prepared_until=Some(s.begin_secs+end);
            }
            write_simple(stream,"200 OK","text/plain",b"VALOR-READY");
        } else {
            write_simple(stream,"503 Service Unavailable","text/plain",b"Not ready");
        }
        return true;
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(25);
    while !master.is_file() && std::time::Instant::now() < deadline && handle.is_alive() {
        // FFmpeg progress reports can trail the atomic playlist rename by 250 ms.
        handle.wait_for_next_segment(Duration::from_millis(50));
    }
    if !master.is_file() {
        sessions.lock().remove(&session_id);
        tracing::warn!(error = ?handle.error_text(), "HLS produced no playlist");
        return false;
    }
    tracing::info!(elapsed_ms = started.elapsed().as_millis(), reused, target_height, encoder, use_abr, "HLS ready");
    // The response is committed even if the client disconnects mid-write.
    let _ = write_hls_redirect(stream, &session_id, offset);
    true
}

fn write_hls_redirect(stream: &mut TcpStream, session_id: &str, within_secs: f64) -> bool {
    let loc = if within_secs > 0.001 {
        format!("/api/valor/hls/{session_id}/master.m3u8?offset={within_secs:.3}")
    } else {
        format!("/api/valor/hls/{session_id}/master.m3u8")
    };
    let hdr = format!(
        "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(hdr.as_bytes()).is_ok()
}

/// Present a cached seek as a new media timeline without modifying another
/// client's playlist. Use the actual EXTINF durations, including fractional GOPs.
fn seek_playlist(bytes: &[u8], offset: f64) -> String {
    let text = String::from_utf8_lossy(bytes);
    if offset <= 0.0 || text.contains("#EXT-X-STREAM-INF") { return text.into_owned(); }
    let mut skip = 0u64;
    let mut remaining = offset;
    let mut dropping = false;
    let mut result = String::new();
    for line in text.lines() {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let length = info.split(',').next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
            dropping = length > 0.0 && remaining >= length;
            if dropping {
                remaining -= length;
                skip += 1;
                continue;
            }
        }
        if dropping && !line.starts_with('#') {
            dropping = false;
            continue;
        }
        result.push_str(line);
        result.push('\n');
    }
    let result = result.replace("#EXT-X-MEDIA-SEQUENCE:0\n", &format!("#EXT-X-MEDIA-SEQUENCE:{skip}\n"));
    stamp_hls_start_offset(result.as_bytes(), remaining)
}

fn serve_share_hls_file(
    stream: &mut TcpStream,
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    (session_id, file_part): (&str, &str),
    head_only: bool,
    range_hdr: Option<&str>,
    accept_gzip: bool,
    offset: f64,
) -> bool {
    // ABR ladder files nest one level deep: /v720/seg_00001.m4s and
    // /v720.m3u8. Allow exactly one safe sub-directory component.
    let safe_part = |p: &str| -> bool {
        !p.is_empty()
            && !p.contains("..")
            && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
    };
    if !safe_part(file_part) || file_part.contains('\\') {
        return false;
    }
    let (dir, begin_secs, sess_handle, title, height, mode) = {
        let snap = snapshot.read();
        let mut map = snap.hls_sessions.lock();
        match map.get_mut(session_id) {
            Some(sess) => {
                let now = chrono::Utc::now().timestamp();
                let Some(item) = snap.index.get(&sess.fingerprint).and_then(|i|snap.items.get(*i)) else {return false};
                let active: Vec<_> = snap.settings.rules.iter().filter(|r|r.is_active_at(now)).collect();
                let rules = winning_rules(&active,item);
                if now >= sess.access_until || !rules.contains(&&sess.rule)
                    || (sess.rule.access_mode != "password" && rules.iter().any(|r|r.access_mode=="password")) {
                    write_simple(stream,"403 Forbidden","text/plain",b"Share expired");
                    return true;
                }
                sess.last_access = std::time::Instant::now();
                (
                sess.dir.clone(),
                sess.begin_secs,
                Arc::clone(&sess.handle),
                sess.title.clone(), sess.height, sess.encoder_label.clone(),
            ) },
            None => return false,
        }
    };
    // Resolve nested variant paths without allowing escape from dir.
    let mut target = dir;
    for comp in file_part.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." {
            return false;
        }
        target.push(comp);
    }
    if !target.is_file() {
        // First segment of a cold transcode can lag the playlist;
        // 6s was short enough to 404 healthy slow starts. Wait on the
        // session condvar (segment-ready notifications) instead of polling.
        if !sess_handle.is_alive() { return false; }
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while !target.is_file() && std::time::Instant::now() < deadline {
            sess_handle.wait_for_next_segment(Duration::from_millis(50));
            if !sess_handle.is_alive() {
                break;
            }
        }
        if !target.is_file() {
            return false;
        }
    }
    if !head_only {
        if let Ok(peer) = stream.peer_addr() {
            let snap = snapshot.read();
            snap.recent_clients.lock().insert(peer.ip().to_string(), chrono::Utc::now().timestamp());
            *snap.active_stream_detail.lock() = Some((
                title, peer.ip().to_string(), height, mode, std::time::Instant::now()
            ));
        }
    }
    // Throttle bookkeeping: serving seg_N implies the playhead is near
    // N*2s; feed it to the throttler so ffmpeg pauses once >60s ahead.
    if let Some(n) = file_part
        .rsplit('/')
        .next()
        .and_then(|f| f.strip_prefix("seg_"))
        .and_then(|n| n.rsplit('_').next()?.split('.').next())
        .and_then(|n| n.parse::<f64>().ok())
    {
        let approx_playhead = begin_secs + n * 2.0;
        sess_handle.set_playhead_secs(approx_playhead.max(sess_handle.playhead_secs()));
        sess_handle.apply_throttle();
    }
    if file_part.ends_with(".m3u8") {
        if let Ok(bytes) = std::fs::read(&target) {
            let body = seek_playlist(&bytes, offset);
            if head_only {
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            } else {
                write_simple_gz(stream, "200 OK", "application/vnd.apple.mpegurl", body.as_bytes(), accept_gzip);
            }
            return true;
        }
        return false;
    }
    let (active, bytes) = {
        let snap = snapshot.read();
        (snap.active_streams.clone(), snap.bytes_sent.clone())
    };
    serve_file_range(
        stream,
        &target,
        RangeRequest { head_only, range_hdr, if_range: None },
        false,
        false,
        StreamCounters { active_streams: &active, bytes_sent: &bytes },
    );
    true
}

fn cpu_jobs(map: &HashMap<String, ShareHlsSession>, pipes: &AtomicUsize) -> usize {
    pipes.load(Ordering::Relaxed) + map.values()
        .filter(|s| s.cpu && s.handle.is_alive() && !s.handle.progress.lock().finished).count()
}

struct StreamCounters<'a> {
    active_streams: &'a AtomicUsize,
    bytes_sent: &'a AtomicU64,
}

fn serve_transcoded_stream(
    stream: &mut TcpStream,
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    path: &Path,
    target_height: u32,
    start_secs: f64,
    cfg: &ValorShareSettings,
    StreamCounters { active_streams, bytes_sent }: StreamCounters<'_>,
) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(ffmpeg_bin) = valor_cast::probe::find_binary("ffmpeg") else {
        return false;
    };
    let prefs = share_prefs(cfg, target_height);
    let available = valor_cast::transcode::encoders_for(&prefs);
    let (vcodec, _) = valor_cast::transcode::select_video_encoder(&prefs, &available);
    let budget = valor_cast::cpu::CpuBudget::local();
    let pipes = snapshot.read().cpu_pipes.clone();
    let mut cmd = std::process::Command::new(ffmpeg_bin);
    let _cpu_slot = if vcodec == "libx264" {
        let sessions = snapshot.read().hls_sessions.clone();
        let map = sessions.lock();
        if !available.x264 || cpu_jobs(&map, &pipes) >= budget.max_jobs() {
            drop(map);
            write_simple(stream, "503 Service Unavailable", "text/plain", b"CPU encoder unavailable or busy");
            return true;
        }
        cmd.args(budget.input_args(false));
        Some(StreamCounterGuard::enter(&pipes))
    } else { None };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostdin");
    if start_secs > 0.5 {
        cmd.arg("-ss").arg(format!("{start_secs:.2}"));
    }
    cmd.arg("-i")
        .arg(path)
        .arg("-map")
        .arg("0:v:0")
        .arg("-map")
        .arg("0:a?")
        .arg("-map")
        .arg("0:s?")
        .arg("-c:s")
        .arg("copy");

    // Colour/scale policy shared with cast (valor-cast::color): share
    // clients are browsers/TVs of unknown HDR ability, so the safe default
    // is SDR tonemap for HDR sources — but only when the source actually
    // IS HDR (probed, cached; probe_media is path+size+mtime cached).
    // Previously force_sdr blindly applied hable even to SDR sources.
    let probe = valor_cast::probe_media(path, 0.0, &[]);
    let caps = valor_cast::color::ScreenCaps::sdr_browser();
    let do_tonemap = valor_cast::color::needs_tonemap(&probe, caps, cfg.stream_force_sdr);
    let peak_nits = valor_cast::color::source_peak_nits(&probe);
    let fast_height = target_height.clamp(2, 1080);
    let scale_plan = valor_cast::color::ScalePlan::Down(fast_height);
    let src_fps = probe.video.as_ref().map(|v| v.fps).unwrap_or(0.0);

    // Native fps preserved (no fps=30 force); GOP aligned to probed fps.
    let mut vf_parts: Vec<String> = Vec::new();
    if src_fps > 60.0 {
        vf_parts.push("fps=60".to_string());
    }
    if do_tonemap && available.zimg {
        vf_parts.push(valor_cast::color::tonemap_scaled(peak_nits, scale_plan));
    } else {
        if let Some(f) = scale_plan.ffmpeg_filter() { vf_parts.push(f); }
        if do_tonemap { vf_parts.push(valor_cast::color::hdr_to_sdr_filter_no_zimg().to_owned()); }
    }
    vf_parts.push("format=yuv420p".to_string());
    if !vf_parts.is_empty() {
        cmd.arg("-vf").arg(vf_parts.join(","));
    }

    cmd.arg("-c:v").arg(vcodec);
    if vcodec == "libx264" { cmd.args(budget.output_args(fast_height, None)); }
    if vcodec == "h264_nvenc" { cmd.args(["-preset", "p4", "-rc", "vbr"]); }
    if cfg.max_stream_bitrate_mbps > 0 {
        let cap = cfg.max_stream_bitrate_mbps.min(100);
        cmd.args(valor_cast::transcode::share_rate_args(vcodec, cap * 1000, src_fps, None));
    } else if vcodec == "libx264" {
        cmd.args(["-crf", "23"]);
    } else if vcodec == "h264_nvenc" {
        cmd.args(["-cq", "23"]);
    }
    let fps_hint = if src_fps > 1.0 { src_fps } else { 24.0 };
    let gop = ((fps_hint.min(60.0) * 2.0).round() as u32).clamp(12, 120);
    cmd.arg("-g").arg(gop.to_string()).arg("-keyint_min").arg(gop.to_string()).arg("-sc_threshold").arg("0").arg("-c:a").arg("aac").arg("-b:a").arg("128k");
    if cfg.stream_force_stereo {
        cmd.arg("-ac").arg("2");
    }
    if cfg.stream_normalize_loudness {
        cmd.arg("-af").arg("dynaudnorm");
    }
    cmd.arg("-cluster_time_limit")
        .arg("1000")
        .arg("-live")
        .arg("1")
        .arg("-f")
        .arg("matroska")
        .arg("pipe:1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    pipe_transcode(stream, cmd, "video/x-matroska", active_streams, bytes_sent)
}

fn pipe_transcode(stream: &mut TcpStream, mut cmd: std::process::Command, mime: &str,
    active_streams: &AtomicUsize, bytes_sent: &AtomicU64) -> bool {
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return false;
    };
    if let Some(mut err_pipe) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut tail = String::new();
            let mut b = [0u8; 2048];
            loop {
                match err_pipe.read(&mut b) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        tail.push_str(&String::from_utf8_lossy(&b[..n]));
                        if tail.len() > 4096 {
                            let mut start = tail.len() - 4096;
                            while !tail.is_char_boundary(start) { start += 1; }
                            tail.drain(..start);
                        }
                    }
                }
            }
            let t = tail.trim();
            if !t.is_empty() {
                tracing::error!("share transcode ffmpeg: {}", t.lines().rev().take(3).collect::<Vec<_>>().join(" | "));
            }
        });
    }

    let _guard = StreamCounterGuard::enter(active_streams);
    let hdr = format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
    if stream.write_all(hdr.as_bytes()).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return true;
    }
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let mut written = 0;
                let mut failed = false;
                while written < n {
                    match stream.write(&buf[written..n]) {
                        Ok(0) => {
                            failed = true;
                            break;
                        }
                        Ok(w) => {
                            written += w;
                            bytes_sent.fetch_add(w as u64, Ordering::Relaxed);
                        }
                        Err(ref e)
                            if e.kind() == std::io::ErrorKind::Interrupted =>
                        {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => {
                            failed = true;
                            break;
                        }
                    }
                }
                if failed {
                    break;
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    true
}

struct RangeRequest<'a> {
    head_only: bool,
    range_hdr: Option<&'a str>,
    if_range: Option<&'a str>,
}

fn serve_file_range(
    stream: &mut TcpStream,
    path: &Path,
    RangeRequest { head_only, range_hdr, if_range }: RangeRequest<'_>,
    offline: bool,
    persistent: bool,
    StreamCounters { active_streams, bytes_sent }: StreamCounters<'_>,
) -> bool {
    let start_time = std::time::Instant::now();
    let Ok(mut file) = File::open(path) else {
        write_simple(stream, "404 Not Found", "text/plain", b"File not found");
        return false;
    };
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mime = mime_for_path(path);

    // Hash the same file handle we serve. Never read an entire movie just
    // to start playback. Offline requests opt into a strong validator.
    let mut cache_hdr = String::from("Cache-Control: private, no-store\r\n");
    let mut tag = None;
    if offline {
        static HASHING: AtomicUsize = AtomicUsize::new(0);
        let Some(_hash) = StreamCounterGuard::try_enter(&HASHING, 2) else {
            write_simple(
                stream,
                "503 Service Unavailable",
                "text/plain",
                b"Download capacity reached",
            );
            return false;
        };
        let Ok(hash) = super::shell_app::offline::digest(&mut file) else {
            write_simple(
                stream,
                "503 Service Unavailable",
                "text/plain",
                b"Cannot verify file",
            );
            return false;
        };
        let etag = format!("\"{hash}\"");
        cache_hdr.push_str(&format!("ETag: {etag}\r\n"));
        tag = Some(etag);
    }
    serve_reader_range(stream,file,total,mime,head_only,range_hdr,if_range,tag,cache_hdr,
        persistent,active_streams,bytes_sent,start_time)
}

// A size-preserving DV reader uses exactly the same range semantics as a file.
#[allow(clippy::too_many_arguments)]
fn serve_reader_range(
    stream:&mut TcpStream, mut file:impl Read+Seek,total:u64,mime:&str,head_only:bool,
    range_hdr:Option<&str>,if_range:Option<&str>,tag:Option<String>,cache_hdr:String,
    persistent:bool,active_streams:&AtomicUsize,bytes_sent:&AtomicU64,start_time:std::time::Instant
)->bool {
    let ranges = std::env::var_os("VALOR_FULL_READS").is_none()
        && !head_only
        && if_range.is_none_or(|v| Some(v) == tag.as_deref());
    let range = range_hdr
        .filter(|_| ranges)
        .map(|v| byte_range(v, total))
        .unwrap_or(ByteRange::Full);
    let (status, start, end) = match range {
        ByteRange::Partial(start, end) => ("206 Partial Content", start, end),
        ByteRange::Full => ("200 OK", 0, total.saturating_sub(1)),
        ByteRange::Unsatisfiable => {
            let _=write!(stream,"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\n{cache_hdr}Content-Length: 0\r\nConnection: close\r\n\r\n");
            return false;
        }
    };
    let len = if total == 0 { 0 } else { end - start + 1 };
    let connection = if persistent { "keep-alive" } else { "close" };
    let mut hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\n{cache_hdr}Content-Length: {len}\r\nConnection: {connection}\r\n"
    );
    if status.starts_with("206") {
        hdr.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    hdr.push_str("\r\n");
    if stream.write_all(hdr.as_bytes()).is_err() {
        return false;
    }
    if std::env::var_os("VALOR_REMOTE_TRACE").is_some() {
        eprintln!(
            "remote response_us={} bytes={len} partial={} persistent={persistent}",
            start_time.elapsed().as_micros(),
            status.starts_with("206")
        );
    }
    if head_only || len == 0 {
        return true;
    }

    if file.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let _guard = StreamCounterGuard::enter(active_streams);
    let mut remaining = len;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        match file.read(&mut buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => {
                if stream.write_all(&buf[..n]).is_err() {
                    break;
                }
                bytes_sent.fetch_add(n as u64, Ordering::Relaxed);
                remaining -= n as u64;
            }
            Err(_) => break,
        }
    }
    remaining == 0
}

#[derive(Debug, PartialEq)]
enum ByteRange {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

fn byte_range(header: &str, total: u64) -> ByteRange {
    use ByteRange::*;
    let Some((unit, spec)) = header.trim().split_once('=') else {
        return Full;
    };
    if !unit.eq_ignore_ascii_case("bytes") || spec.contains(',') {
        return Full;
    }
    let Some((start, end)) = spec.split_once('-') else {
        return Full;
    };
    let (start, end) = (start.trim(), end.trim());
    if !start.bytes().chain(end.bytes()).all(|b| b.is_ascii_digit()) {
        return Full;
    }
    if start.is_empty() {
        if end.is_empty() {
            return Full;
        }
        let size = end.parse().unwrap_or(u64::MAX);
        if size == 0 || total == 0 {
            return Unsatisfiable;
        }
        return Partial(total.saturating_sub(size), total - 1);
    }
    let Ok(start) = start.parse::<u64>() else {
        return Unsatisfiable;
    };
    let end = end.parse().unwrap_or(u64::MAX);
    if end < start {
        Full
    } else if start >= total {
        Unsatisfiable
    } else {
        Partial(start, end.min(total - 1))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn nested_access_counts_match_catalog_and_credentials() {
        let mut snap = ValorShareSnapshot {
            settings: test_settings(),
            items: vec![mk_item("public","/library/free/a.mp4"),mk_item("locked","/library/private/b.mp4"),
                mk_item("nested","/library/private/free/c.mp4"),mk_item("second","/library/other/d.mp4")],
            ..Default::default()
        };
        for (folder,pass) in [("private","first"),("private/free",""),("other","second")] {
            snap.settings.rules.push(ValorShareRule{
                id:folder.into(),scope_kind:"folder".into(),target_path:format!("/library/{folder}"),
                enabled:true,access_mode:if pass.is_empty() {"open"} else {"password"}.into(),
                password:if pass.is_empty(){String::new()}else{ValorShareRule::hash_password(pass)},
                ..Default::default()
            });
        }
        assert_eq!(share_counts(&snap,1000),(2,2));
        let visible=|pass:&str| authorized_items_for(&snap,1000,Some(&(String::new(),pass.into())))
            .into_iter().map(|(item,_)|item.fingerprint.clone()).collect::<Vec<_>>();
        assert_eq!(visible(""),["public","nested"]);
        assert_eq!(visible("first"),["public","locked","nested"]);
        assert_eq!(visible("second"),["public","nested","second"]);
    }

    #[test]
    fn public_empty_server_listens_without_granting_media_access() {
        let mut settings = test_settings();
        settings.rules.clear();
        settings.private_sharing = false;
        let mut manager = ValorShareManager::new();
        manager.update_data_with_telemetry(&settings, &[mk_item("hidden", "private.mp4")],
            &HashMap::new(), &HashMap::new());
        assert_eq!(manager.running_port, Some(settings.port));
        let _connection = TcpStream::connect(("127.0.0.1",settings.port)).unwrap();
        assert_eq!(share_counts(&manager.snapshot.read(),chrono::Utc::now().timestamp()), (0,0));
        manager.stop();
    }

    pub(crate) fn mk_item(fp: &str, path: &str) -> MediaItem {
        let now = chrono::Utc::now();
        MediaItem {
            peer_metadata: None,
            id: fp.to_string(),
            fingerprint: fp.to_string(),
            file_path: path.to_string(),
            title: fp.to_string(),
            duration: 100.0,
            size_bytes: 1024,
            width: Some(1920),
            height: Some(1080),
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
        }
    }

    pub(crate) fn test_settings() -> ValorShareSettings {
        let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        ValorShareSettings {
            enabled: true, port, private_sharing: true, allow_transcoding: true,
            stream_method: "hls".into(), stream_encoder: "software".into(),
            rules: vec![ValorShareRule {
                id: "test".into(), scope_kind: "all".into(), access_mode: "open".into(),
                enabled: true, ..Default::default()
            }],
            ..Default::default()
        }
    }
    #[cfg(target_os = "macos")]
    fn ios_sources() -> PathBuf {
        std::env::var_os("VALOR_IOS_DIR").map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mobile/ios"))
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires Swift client sources and swiftc"]
    fn companion_loopback() {
        use valor_player::{PlayerCommand, PlaybackState};
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("companion");
        assert!(std::process::Command::new("swiftc").current_dir(ios_sources())
            .args(["Sources/ShareClient.swift", "Tests/Companion.swift", "-o"])
            .arg(&binary).status().unwrap().success());
        let file = dir.path().join("sample.mp4");
        std::fs::write(&file, b"fixture").unwrap();
        let cfg = test_settings();
        let mut manager = ValorShareManager::new();
        manager.update_data(&cfg, &[mk_item("sample", file.to_str().unwrap())], &HashMap::new());
        let mut snap = valor_player::PlayerSnapshot::default();
        let mut child = std::process::Command::new(binary).arg(cfg.port.to_string()).spawn().unwrap();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if let Some(request) = manager.companion_tick("ABCD123456", "ABCDEF", &snap) {
                request.finish(|cmd| {
                    match cmd {
                        PlayerCommand::Open { paths, start_position_secs, .. } => {
                            assert_eq!(paths.as_slice(), std::slice::from_ref(&file));
                            snap.path = Some(file.clone());
                            snap.position_secs = start_position_secs;
                            snap.state = PlaybackState::Playing;
                        }
                        PlayerCommand::Seek { seconds, .. } => snap.position_secs = seconds,
                        PlayerCommand::Pause { .. } => snap.state = PlaybackState::Paused,
                        PlayerCommand::Play { .. } => snap.state = PlaybackState::Playing,
                        _ => panic!("unexpected remote command"),
                    }
                    true
                });
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires swiftc, AVFoundation and FFmpeg"]
    fn avplayer_loopback() {
        use std::process::Command;
        let tmp = tempfile::tempdir().unwrap();
        let movie = tmp.path().join("test.mp4");
        let binary = tmp.path().join("swift-play");
        assert!(Command::new("swiftc")
            .current_dir(ios_sources())
            .args(["Sources/ShareClient.swift", "Sources/Media.swift", "Sources/History.swift", "Sources/Offline.swift", "Tests/Stream.swift", "-o"])
            .arg(&binary).status().unwrap().success());
        assert!(Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i",
            "testsrc2=size=640x360:rate=24", "-t", "8", "-c:v", "libx264",
            "-preset", "ultrafast", "-g", "48", "-movflags", "+faststart"])
            .arg(&movie).status().unwrap().success());
        let cfg = test_settings();
        let mut item = mk_item(&generate_random_hex(16), movie.to_str().unwrap());
        item.height = Some(360);
        item.duration = 8.0;
        let mut manager = ValorShareManager::new();
        manager.update_data(&cfg, &[item], &HashMap::new());
        assert!(Command::new(binary).arg(cfg.port.to_string()).status().unwrap().success());
        assert!(!manager.snapshot.read().hls_sessions.lock().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires swiftc, AVFoundation and FFmpeg"]
    fn music_deck_loopback() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("music-smoke");
        assert!(Command::new("swiftc")
            .current_dir(ios_sources())
            .args(["Sources/ShareClient.swift", "Sources/Media.swift", "Sources/MusicDeck.swift",
                "Sources/Offline.swift", "Tests/Music.swift", "-o"])
            .arg(&binary).status().unwrap().success());
        let mut tracks = Vec::new();
        for name in ["first.wav", "second.m4a", "third.ogg"] {
            let file = dir.path().join(name);
            assert!(Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i",
                "anullsrc=r=44100:cl=stereo", "-t", "2"]).arg(&file).status().unwrap().success());
            tracks.push(mk_item(&generate_random_hex(16), file.to_str().unwrap()));
        }
        let cfg = test_settings();
        let mut manager = ValorShareManager::new();
        manager.update_data(&cfg, &tracks, &HashMap::new());
        assert!(Command::new(binary).arg(cfg.port.to_string()).status().unwrap().success());
    }

    #[test]
    fn auto_caps_respect_server_and_source() {
        assert!(!exceeds_auto_budget(50_000_000, 100.0, 720, 0));
        assert!(exceeds_auto_budget(50_000_000, 100.0, 720, 3));
        assert!(exceeds_auto_budget(150_000_000, 100.0, 1080, 0));
        assert!(!exceeds_auto_budget(150_000_000, 0.0, 1080, 0));
        assert_eq!(auto_video_cap(360, 0), 1);
        assert_eq!(auto_video_cap(1080, 3), 3);
        assert_eq!(auto_video_cap(720, 25), 4);
        assert_eq!(share_quality_ladder(Some(1080), 480), ["Auto", "Original", "480p", "360p"]);
    }


    #[test]
    fn abandoned_encoders_require_all_viewers_to_leave() {
        let mut viewers = Viewers::default();
        viewers.join(Some(1));
        viewers.join(Some(2));
        viewers.desktop.remove(&1);
        assert!(!viewers.abandoned());
        viewers.desktop.remove(&2);
        assert!(viewers.abandoned());
        viewers.join(None);
        assert!(!viewers.abandoned());

        let counter = AtomicUsize::new(0);
        let held = StreamCounterGuard::try_enter(&counter, 1).unwrap();
        assert!(StreamCounterGuard::try_enter(&counter, 1).is_none());
        drop(held);
        assert!(StreamCounterGuard::try_enter(&counter, 1).is_some());
    }

    #[test]
    #[ignore = "uses FFmpeg and a three-minute test stream"]
    fn cpu_stream_throttles_resumes_and_switches() {
        use std::{process::Command, time::Instant};
        let ffmpeg = valor_cast::find_binary("ffmpeg").expect("FFmpeg required");
        let tmp = tempfile::tempdir().unwrap();
        let seed = tmp.path().join("seed.mp4");
        let movie = tmp.path().join("long.mp4");
        assert!(Command::new(&ffmpeg).args(["-v", "error", "-f", "lavfi", "-i",
            "testsrc2=size=960x540:rate=24", "-f", "lavfi", "-i", "anullsrc", "-t", "6",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "48", "-c:a", "aac"])
            .arg(&seed).status().unwrap().success());
        assert!(Command::new(&ffmpeg).args(["-v", "error", "-stream_loop", "29", "-i"])
            .arg(seed).args(["-c", "copy"]).arg(&movie).status().unwrap().success());
        let mut cfg = test_settings();
        let mut manager = ValorShareManager::new();
        let mut item = mk_item("long", movie.to_str().unwrap());
        item.height = Some(540);
        item.duration = 180.0;
        manager.update_data(&cfg, &[item.clone()], &HashMap::new());
        let port = cfg.port;
        let get = |path: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut data = vec![];
            stream.read_to_end(&mut data).unwrap();
            data
        };
        let link = "/api/valor/stream/long?desktop=1&viewer=00000000000000000000000000000001&quality=auto&rung=480";
        let start = Instant::now();
        let reply = String::from_utf8(get(link)).unwrap();
        let playlist = reply.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap();
        let cold = start.elapsed();
        let sessions = manager.snapshot.read().hls_sessions.clone();
        let handle = {
            let map = sessions.lock();
            let session = map.values().next().unwrap();
            assert!(session.cpu && !session.abr);
            session.handle.clone()
        };
        let wait = |condition: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(90);
            while !condition() {
                assert!(Instant::now() < until && handle.is_alive(), "{:?}", handle.error_text());
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        wait(&|| handle.is_throttled());
        let frontier = handle.encoded_upto_secs();
        let elapsed = start.elapsed();
        assert!(frontier > 60.0 && frontier < 180.0);
        assert!(get("/api/valor/info").starts_with(b"HTTP/1.1 200"));
        let cpu = valor_cast::cpu::CpuBudget::local();
        if cpu.max_jobs() == 1 {
            let second = link.replace("01&quality", "02&quality").replace("480", "360");
            assert!(get(&second).starts_with(b"HTTP/1.1 503"));
            assert!(get(link).starts_with(b"HTTP/1.1 302"));
        }
        let n = (frontier / 2.0) as usize - 3;
        let segment = playlist.replace("master.m3u8", &format!("seg_{n:05}.ts"));
        assert!(get(&segment).starts_with(b"HTTP/1.1 200"));
        wait(&|| handle.encoded_upto_secs() > frontier + 3.0);
        let prior = Arc::downgrade(&handle);
        drop(handle);
        assert!(get(&link.replace("480", "360")).starts_with(b"HTTP/1.1 302"));
        let deadline = Instant::now() + Duration::from_secs(12);
        while prior.upgrade().is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(prior.upgrade().is_none());
        eprintln!("CPU check {cpu:?}, cold={cold:?}, encoded={frontier:.1}s in {elapsed:?}, throttle/resume and switch passed");
        sessions.lock().clear();
        let browser = String::from_utf8(get("/api/valor/stream/long?quality=auto&rung=480")).unwrap();
        let location = browser.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap();
        let master = String::from_utf8(get(location)).unwrap();
        let expected = cpu.can_run_ladder(480, 24.0);
        assert_eq!(master.matches("#EXT-X-STREAM-INF").count(), if expected { 2 } else { 0 });
        assert_eq!(sessions.lock().values().next().unwrap().abr, expected);
        eprintln!("CPU check browser adaptive={expected}");
        sessions.lock().clear();
        cfg.stream_method = "pipe".into();
        manager.update_data(&cfg, &[item], &HashMap::new());
        let pipe = get(&format!("{link}&t=176"));
        let start = pipe.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(pipe.starts_with(b"HTTP/1.1 200"));
        let file = tmp.path().join("pipe.mkv");
        std::fs::write(&file, &pipe[start..]).unwrap();
        assert!(Command::new(ffmpeg).args(["-v", "error", "-xerror", "-i"]).arg(file)
            .args(["-map", "0:v:0", "-map", "0:a:0", "-t", "0.3", "-f", "null", "-"])
            .status().unwrap().success());
    }

    #[test]
    #[ignore = "one minute of simultaneous loopback playback with FFmpeg"]
    fn sustained_independent_streams() {
        use std::{process::Command, time::Instant};
        let ffmpeg = valor_cast::find_binary("ffmpeg").expect("FFmpeg required");
        let caps = valor_cast::probe_available_encoders();
        let devices = [caps.nvenc, caps.qsv, caps.amf, caps.videotoolbox]
            .into_iter().filter(|v| *v).count().min(2);
        let tmp = tempfile::tempdir().unwrap();
        let seed = tmp.path().join("seed.mp4");
        let movie = tmp.path().join("long.mp4");
        assert!(Command::new(&ffmpeg).args(["-v", "error", "-f", "lavfi", "-i",
            "testsrc2=size=1280x720:rate=24", "-f", "lavfi", "-i", "anullsrc", "-t", "6",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "48", "-c:a", "aac"])
            .arg(&seed).status().unwrap().success());
        assert!(Command::new(&ffmpeg).args(["-v", "error", "-stream_loop", "49", "-i"])
            .arg(seed).args(["-c", "copy"]).arg(&movie).status().unwrap().success());
        let mut cfg = test_settings();
        let mut manager = ValorShareManager::new();
        let items = (0..=devices).map(|i| {
            let mut item = mk_item(&format!("long{i}"), movie.to_str().unwrap());
            item.height = Some(720);
            item.duration = 300.0;
            item
        }).collect::<Vec<_>>();
        let port = cfg.port;
        let get = |path: &str| {
            let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            write!(socket, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut bytes = Vec::new();
            socket.read_to_end(&mut bytes).unwrap();
            bytes
        };
        let open = |i: usize| {
            let path = format!("/api/valor/stream/long{i}?desktop=1&viewer={:032x}&quality=auto&rung=480", i+1);
            let data = get(&path);
            let reply = String::from_utf8_lossy(&data);
            assert!(reply.starts_with("HTTP/1.1 302"), "{:.180}", reply);
            reply.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap().to_owned()
        };
        cfg.stream_encoder = "auto".into();
        manager.update_data(&cfg, &items, &HashMap::new());
        let mut playlists = std::thread::scope(|scope| {
            let threads = (0..devices).map(|i| scope.spawn(move || open(i))).collect::<Vec<_>>();
            threads.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>()
        });
        cfg.stream_encoder = "software".into();
        manager.update_data(&cfg, &items, &HashMap::new());
        playlists.push(open(devices));
        let sessions = manager.snapshot.read().hls_sessions.clone();
        let handles = {
            let map = sessions.lock();
            assert_eq!(map.len(), playlists.len());
            let encoders = map.values().map(|s| s.encoder).collect::<std::collections::HashSet<_>>();
            eprintln!("Share bench simultaneous encoders {encoders:?}");
            assert!(encoders.contains("libx264"));
            assert_eq!(encoders.len(), devices+1);
            map.values().map(|s| Arc::downgrade(&s.handle)).collect::<Vec<_>>()
        };
        let mut latency = Vec::new();
        let start = Instant::now();
        for n in 0..30 {
            std::thread::scope(|scope| {
                for playlist in &playlists {
                    let path = playlist.replace("master.m3u8", &format!("seg_{n:05}.ts"));
                    scope.spawn(move || {
                        let data = get(&path);
                        assert!(data.starts_with(b"HTTP/1.1 200") && data.len() > 188);
                    });
                }
                let at = Instant::now();
                assert!(get("/api/valor/info").starts_with(b"HTTP/1.1 200"));
                latency.push(at.elapsed());
            });
            std::thread::sleep(Duration::from_secs((n+1)*2).saturating_sub(start.elapsed()));
        }
        latency.sort_unstable();
        eprintln!("Share bench streams={}, elapsed={:?}, control p95={:?}, max={:?}",
            playlists.len(), start.elapsed(), latency[28], latency[29]);
        for handle in &handles {
            let live = handle.upgrade().unwrap();
            assert!(live.is_alive() && live.encoded_upto_secs() >= 60.0);
        }
        manager.stop();
        let deadline = Instant::now()+Duration::from_secs(5);
        while handles.iter().any(|h| h.upgrade().is_some()) {
            assert!(Instant::now() < deadline, "renderer survived server shutdown");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn only_local_history_advances_the_catalog() {
        let mut manager = ValorShareManager::new();
        let cfg = test_settings();
        let items = [mk_item("a", "a.mp4"), mk_item("b", "b.mp4")];
        let mut positions = HashMap::new();
        manager.update_data(&cfg, &items, &positions);
        let original = manager.snapshot.read().revision;
        for fp in ["remote", "a"] {
            positions.insert(fp.to_owned(), PlaybackPosition {
                fingerprint: fp.into(), position_secs: 4.0, duration_secs: 10.0,
                completed: false, updated_at: chrono::Utc::now(),
            });
            manager.update_data(&cfg, &items, &positions);
            let snap = manager.snapshot.read();
            assert_eq!(snap.revision, original + u64::from(fp == "a"));
            assert_eq!(snap.item_versions["b"], original);
            assert!(!snap.positions.contains_key("remote"));
        }
        positions.clear();
        manager.update_data(&cfg, &items, &positions);
        let snap = manager.snapshot.read();
        assert!(snap.positions.is_empty());
        assert_eq!(snap.item_versions["a"], original+2);
    }

    #[test]
    fn real_share_reuses_completed_segments_across_seeks() {
        exercise_share("software", 3);
    }

    #[test]
    #[ignore = "local FFmpeg performance check"]
    fn benchmark_concurrent_share() {
        let started = std::time::Instant::now();
        let available = valor_cast::probe_available_encoders();
        eprintln!("Share bench hardware probe {:?}, {available:?}", started.elapsed());
        for encoder in ["auto", "qsv", "software", "auto"] {
            exercise_share(encoder, 8);
        }
    }

    #[test]
    #[ignore="needs VALOR_TEST_VIDEO and mpv, ffprobe, curl on PATH"]
    fn real_remote_playback() {
        let file = std::env::var("VALOR_TEST_VIDEO").unwrap();
        let mut manager = ValorShareManager::new();
        let mut settings = test_settings();
        let mut item = mk_item("real", &file);
        let probe = valor_cast::probe_media(Path::new(&file), 0., &[]);
        item.height = probe.video.map(|v| v.height);
        assert!(item.height.unwrap() > 360);
        manager.update_data(&settings, &[item.clone()], &HashMap::new());
        let url = format!(
            "http://127.0.0.1:{}/api/valor/stream/real?desktop=1&prep=1&viewer={:032x}",
            settings.port, 1
        );
        let play = |u: &str| {
            let output = std::process::Command::new("mpv")
                .args([
                    "--no-config",
                    "--vo=null",
                    "--ao=null",
                    "--frames=12",
                    "--network-timeout=5",
                    u,
                ])
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && log.contains("VO:") && log.contains("AO:"),
                "{log}"
            );
        };
        play(&format!("{url}&quality=original"));
        for mode in ["close", "keep-alive"] {
            use std::io::BufRead;
            let now = std::time::Instant::now();
            let mut conn = None;
            for i in 0..64 {
                let stream = conn.get_or_insert_with(|| {
                    std::io::BufReader::new(
                        TcpStream::connect(("127.0.0.1", settings.port)).unwrap(),
                    )
                });
                let start = i * 16384;
                write!(stream.get_mut(),"GET /api/valor/stream/real HTTP/1.1\r\nHost: localhost\r\nRange: bytes={start}-{}\r\nConnection: {mode}\r\n\r\n",start+16383).unwrap();
                let mut hdr = String::new();
                while !hdr.ends_with("\r\n\r\n") {
                    assert!(stream.read_line(&mut hdr).unwrap() > 0);
                }
                assert!(hdr.contains("206 Partial Content"));
                stream.read_exact(&mut [0; 16384]).unwrap();
                if hdr.contains("Connection: close") {
                    conn = None;
                }
            }
            eprintln!("64 partial reads {mode} {:?}", now.elapsed());
        }
        let next = format!("{url}&quality=360p");
        let prep = std::process::Command::new("curl")
            .args([
                "-q",
                "-fsS",
                "--max-time",
                "6",
                &format!("{next}&t=4&prepare=1"),
            ])
            .output()
            .unwrap();
        assert_eq!(prep.stdout, b"VALOR-READY");
        let sessions = manager.snapshot.read().hls_sessions.clone();
        let (id, dir) = {
            let map = sessions.lock();
            let (id, s) = map.iter().next().unwrap();
            (id.clone(), s.dir.clone())
        };
        let packet = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=flags",
                "-of",
                "csv=p=0",
            ])
            .arg(dir.join("seg_00000.ts"))
            .output()
            .unwrap();
        assert!(packet.stdout.starts_with(b"K"));
        play(&format!("{next}&t=4.5"));
        assert_eq!(sessions.lock().len(), 1);
        // Keep the listener up while revoking this item's access.
        settings.rules[0].scope_kind = "item".into();
        settings.rules[0].target_path = "other-file".into();
        manager.update_data(&settings, &[item], &HashMap::new());
        let reply = std::process::Command::new("curl")
            .args([
                "-q",
                "-fsS",
                "--max-time",
                "3",
                &format!(
                    "http://127.0.0.1:{}/api/valor/hls/{id}/seg_00000.ts",
                    settings.port
                ),
            ])
            .output()
            .unwrap();
        assert_eq!(
            reply.status.code(),
            Some(22),
            "Expected HTTP rejection after revocation"
        );
    }

    fn exercise_share(encoder: &str, clients: usize) {
        use std::time::Instant;
        let (Some(ffmpeg), Some(_)) = (valor_cast::find_binary("ffmpeg"), valor_cast::find_binary("ffprobe")) else {
            eprintln!("Skipping media test, FFmpeg tools unavailable");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("source.mp4");
        let output = std::process::Command::new(ffmpeg).args(["-v", "error", "-f", "lavfi", "-i",
            "testsrc2=size=960x540:rate=24", "-f", "lavfi", "-i", "sine=frequency=440", "-t", "5",
            "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]).arg(&input).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let mut settings = test_settings();
        settings.stream_encoder = encoder.to_owned();
        let mut manager = ValorShareManager::new();
        let mut item = mk_item("movie", input.to_str().unwrap());
        item.height = Some(540);
        manager.update_data(&settings, &[item], &HashMap::new());
        assert!(manager.last_error.is_none(), "{:?}", manager.last_error);
        let fetch = |path: &str| {
            let mut socket = TcpStream::connect(("127.0.0.1", settings.port)).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
            write!(&mut socket, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut bytes = vec![];
            socket.read_to_end(&mut bytes).unwrap();
            if let Some(pos) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..pos]);
                if headers.contains("Content-Type: video/") {
                    let len = headers.lines().find_map(|s| s.strip_prefix("Content-Length: ")).unwrap();
                    assert_eq!(bytes.len() - pos - 4, len.parse::<usize>().unwrap());
                    return headers.into_owned();
                }
            }
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let redirect = |url: &str| {
            let reply = fetch(url);
            assert!(reply.starts_with("HTTP/1.1 302"), "{:.180}", reply);
            reply.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap().to_owned()
        };
        let link = "/api/valor/stream/movie?desktop=1&quality=auto&rung=480";
        let gate = std::sync::Barrier::new(clients);
        let t0 = Instant::now();
        let first = std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for client in 1..=clients {
                let gate = &gate;
                let redirect = &redirect;
                jobs.push(scope.spawn(move || {
                    gate.wait();
                    redirect(&format!("{link}&viewer={client:032x}"))
                }));
            }
            let urls = jobs.into_iter().map(|j| j.join().unwrap()).collect::<Vec<_>>();
            assert!(urls.iter().all(|u| u == &urls[0]));
            urls[0].clone()
        });
        let cold = t0.elapsed();
        let sessions = manager.snapshot.read().hls_sessions.clone();
        assert_eq!(sessions.lock().len(), 1);
        assert_eq!(manager.stats().active_streams, clients);
        let (handle, actual) = {
            let map = sessions.lock();
            let session = map.values().next().unwrap();
            (session.handle.clone(), session.encoder_label.clone())
        };
        assert!(handle.playhead_secs() > 0.0, "throttling must be active before the first segment");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !handle.progress.lock().finished && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(handle.progress.lock().finished);
        let seek = Instant::now();
        let cached = redirect(&format!("{link}&viewer={:032x}&t=2.25", 1));
        let warm = seek.elapsed();
        assert_eq!(cached, format!("{first}?offset=2.250"));
        let trimmed = fetch(&cached);
        assert!(trimmed.contains("#EXT-X-MEDIA-SEQUENCE:1"), "{trimmed}");
        assert!(!trimmed.contains("seg_00000.ts"));
        assert!(fetch(&first).contains("seg_00000.ts"));
        let next=format!("{}&viewer={:032x}", link.replace("480", "360"), 1);
        let prep=Instant::now();
        let reply=fetch(&format!("{next}&prepare=1"));
        assert!(reply.ends_with("VALOR-READY"),"{reply}");
        assert_eq!(manager.stats().active_streams,clients);
        let warm_switch=Instant::now();
        assert_ne!(redirect(&format!("{next}&t=0.75")), first);
        eprintln!("prepare={:?} handoff={:?}",warm_switch.duration_since(prep),warm_switch.elapsed());
        assert_eq!(sessions.lock().len(),2);
        assert_eq!(manager.stats().active_streams, clients);
        let before = manager.stats().bytes_sent;
        let start = Instant::now();
        let mut times = std::thread::scope(|scope| {
            let jobs = (0..clients).map(|_| scope.spawn(|| {
                (0..8).map(|i| {
                    let t = Instant::now();
                    let segment = fetch(&first.replace("master.m3u8", &format!("seg_{:05}.ts", i % 2)));
                    assert!(segment.starts_with("HTTP/1.1 200"));
                    t.elapsed()
                }).collect::<Vec<_>>()
            })).collect::<Vec<_>>();
            assert!(fetch("/api/valor/info").starts_with("HTTP/1.1 200"));
            jobs.into_iter().flat_map(|j| j.join().unwrap()).collect::<Vec<_>>()
        });
        times.sort();
        let bytes = manager.stats().bytes_sent - before;
        assert!(bytes > 1024);
        eprintln!("Share bench {encoder} -> {actual}, clients={clients}, cold={cold:?}, cached_seek={warm:?}, requests={}, p95={:?}, bytes={bytes}, elapsed={:?}",
            times.len(), times[times.len() * 95 / 100], start.elapsed());
        assert_eq!(sessions.lock().len(), 2);
        // Simulate a cold server losing its in-memory index and session IDs.
        sessions.lock().clear();
        manager.snapshot.write().archives = Default::default();
        let restored = redirect(link);
        assert_ne!(restored, first);
        let map = sessions.lock();
        let replay = map.values().next().unwrap();
        assert_eq!(replay.encoder, "cache");
        assert_eq!(replay.dir, handle.output_dir);
        assert!(!replay.handle.is_alive());
        drop(map);
        assert!(fetch(&restored.replace("master.m3u8", "seg_00000.ts")).starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn category_rules_only_grant_matching_local_files() {
        let mut movie = mk_item("Film 2024","/media/Film.2024.1080p.mp4");
        movie.duration=7000.;
        let show = mk_item("Series","/media/Series.S01E02.mkv");
        let mut clip=mk_item("Clip","/media/Clip.mp4");
        clip.duration=20.;
        let media=[movie,show,clip];
        for (i,kind) in ["movies","shows","videos"].into_iter().enumerate(){
            let rule=ValorShareRule{scope_kind:kind.into(),..Default::default()};
            for (j,item) in media.iter().enumerate(){
                assert_eq!(rule_matches_item(&rule,item),i==j,"{kind} / {}",item.title);
            }
            let mut remote=media[i].clone();
            remote.file_path="https://example.org/file".into();
            assert!(!rule_matches_item(&rule,&remote));
        }
    }

    #[test]
    fn share_rules_filter_scope_password_and_expiry() {
        let mut snap = ValorShareSnapshot {
            items: vec![
                mk_item("fp_a", "F:/Movies/Action/DieHard.mkv"),
                mk_item("fp_b", "F:/Movies/Drama/Heat.mkv"),
                mk_item("fp_c", "F:/TV/Show/S01E01.mkv"),
            ],
            ..Default::default()
        };
        snap.settings.rules = vec![
            ValorShareRule {
                id: "r1".into(),
                scope_kind: "folder".into(),
                target_path: "F:/Movies/Action".into(),
                label: "Action Open".into(),
                access_mode: "open".into(),
                enabled: true,
                ..Default::default()
            },
            ValorShareRule {
                id: "r2".into(),
                scope_kind: "item".into(),
                target_path: "F:/Movies/Drama/Heat.mkv".into(),
                label: "Secret Movie".into(),
                access_mode: "password".into(),
                username: "friend".into(),
                password: "pw".into(),
                expires_at_unix: Some(2000),
                enabled: true,
                ..Default::default()
            },
            ValorShareRule {
                id: "r3".into(),
                scope_kind: "all".into(),
                label: "Expired".into(),
                access_mode: "open".into(),
                expires_at_unix: Some(500),
                enabled: true,
                ..Default::default()
            },
        ];

        let anon = authorized_items_for(&snap, 1000, None);
        assert_eq!(anon.iter().map(|(i, _)| i.fingerprint.as_str()).collect::<Vec<_>>(), vec!["fp_a"]);

        let bad = authorized_items_for(&snap, 1000, Some(&("friend".into(), "wrong".into())));
        assert_eq!(bad.len(), 1);

        let ok = authorized_items_for(&snap, 1000, Some(&("friend".into(), "pw".into())));
        assert_eq!(ok.iter().map(|(i, _)| i.fingerprint.as_str()).collect::<Vec<_>>(), vec!["fp_a", "fp_b"]);

        let expired = authorized_items_for(&snap, 2500, Some(&("friend".into(), "pw".into())));
        assert_eq!(expired.iter().map(|(i, _)| i.fingerprint.as_str()).collect::<Vec<_>>(), vec!["fp_a"]);
    }

    #[test]
    fn music_share_original_and_aac() {
        let Some(bin) = valor_cast::find_binary("ffmpeg") else { return };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.wav");
        assert!(std::process::Command::new(bin).args(["-v","error","-f","lavfi","-i",
            "sine=frequency=440:duration=1"]).arg(&file).status().unwrap().success());
        let mut manager = ValorShareManager::new();
        let cfg = ValorShareSettings { port: 0, ..test_settings() };
        manager.update_data(&cfg, &[mk_item("song", file.to_str().unwrap())], &HashMap::new());
        let port = manager.running_port.unwrap_or_else(|| {
            panic!("share server failed to start: {:?}", manager.last_error)
        });
        let get = |quality: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            write!(stream,"GET /api/valor/stream/song?quality={quality} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut data = Vec::new();
            stream.read_to_end(&mut data).unwrap();
            let n = data.windows(4).position(|s|s==b"\r\n\r\n").unwrap();
            (String::from_utf8_lossy(&data[..n]).into_owned(),data[n+4..].to_vec())
        };
        let (headers, bytes) = get("original");
        assert!(headers.contains("audio/wav"), "{headers}");
        assert_eq!(bytes, std::fs::read(file).unwrap());
        let (headers, bytes) = get("aac");
        assert!(headers.contains("audio/aac"), "{headers}");
        assert!(bytes.len()>100 && bytes[0]==0xff && bytes[1]&0xf0==0xf0);
    }

    #[test]
    fn file_rule_links_authorize_each_range_request() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"0123456789ABCDEF").unwrap();
        let mut item = mk_item("local_file", file.path().to_str().unwrap());
        item.size_bytes = 16;
        let mut settings = test_settings();
        let port = settings.port;
        settings.rules[0].scope_kind = "item".into();
        settings.rules[0].target_path = item.file_path.clone();
        let mut manager = ValorShareManager::new();
        let mut apply = |settings: &ValorShareSettings| manager.update_data(settings, std::slice::from_ref(&item), &HashMap::new());
        apply(&settings);
        let request = |path: &str, extra: &str| {
            let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(socket, "GET {path} HTTP/1.1\r\nHost: localhost\r\n{extra}Connection: close\r\n\r\n").unwrap();
            let mut response = String::new();
            socket.read_to_string(&mut response).unwrap();
            response
        };
        let get = |suffix: &str, extra: &str| request(&format!("/api/valor/file/test{suffix}"), extra);
        let watch = valor_player::download::lan_link::watch_path("test", true);
        let page = request(&watch, "");
        let direct = "/api/valor/file/test";
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("<iframe"));
        assert!(page.contains("src=\"/watch/embed?theme=valor-crimson#url="));
        assert!(!page.contains("https://"));
        assert!(page.contains(&valor_player::download::lan_link::embed_url(direct, true)));
        assert!(request("/watch/unknown", "").contains("404 Not Found"));
        assert!(get("/watch", "").contains("404 Not Found"));
        let part = get("", "Range: bytes=4-9\r\n");
        assert!(part.starts_with("HTTP/1.1 206") && part.ends_with("456789"));
        assert!(get("x", "").contains("404 Not Found"));
        settings.rules[0].enabled = false;
        settings.rules.push(test_settings().rules.remove(0));
        settings.rules[1].id = "other".into();
        apply(&settings);
        assert!(get("", "").contains("404 Not Found"));
        assert!(request(&watch, "").contains("404 Not Found"));
        settings.rules[0].enabled = true;
        settings.rules[0].access_mode = "password".into();
        settings.rules[0].username = "alice".into();
        settings.rules[0].password = ValorShareRule::hash_password("secret");
        apply(&settings);
        assert!(get("", "").contains("401 Unauthorized"));
        assert!(request(&watch, "").contains("401 Unauthorized"));
        let private = request(&watch, "Authorization: Basic YWxpY2U6c2VjcmV0\r\n");
        assert!(private.contains("<video") && !private.contains("streamiteasy.xyz/embed"));
        assert!(!private.contains("secret") && !private.contains("YWxpY2U6c2VjcmV0"));
        assert!(get("", "Authorization: Basic YWxpY2U6c2VjcmV0\r\n").starts_with("HTTP/1.1 200"));
        settings.rules[0].expires_at_unix = Some(1);
        apply(&settings);
        assert!(get("", "").contains("404 Not Found"));
        assert!(request(&watch, "").contains("404 Not Found"));
    }

    #[test]
    fn http_share_server_auth_and_range_stream_roundtrip() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"0123456789ABCDEF").unwrap();
        let port = 19472;
        let mut mgr = ValorShareManager::new();
        let item = mk_item("fp_stream_test", &tmp.path().to_string_lossy());
        let settings = ValorShareSettings {
            enabled: true,
            port,
            server_name: "TestValor".into(),
            rules: vec![ValorShareRule {
                id: "r_pwd".into(),
                scope_kind: "item".into(),
                target_path: item.file_path.clone(),
                label: "Test Item".into(),
                access_mode: "password".into(),
                username: "alice".into(),
                password: "secret".into(),
                enabled: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        mgr.update_data(&settings, &[item], &HashMap::new());
        std::thread::sleep(Duration::from_millis(80));

        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let body = r#"{"username":"alice","password":"secret"}"#;
        let req = format!(
            "POST /api/valor/auth HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("200 OK"), "got {resp}");
        let json_part = resp.split("\r\n\r\n").nth(1).unwrap();
        let v: serde_json::Value = serde_json::from_str(json_part).unwrap();
        let token = v["token"].as_str().unwrap();

        let mut s2 = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req2 = format!(
        "GET /api/valor/stream/fp_stream_test?token={token} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=4-9\r\n\r\n"
    );
        s2.write_all(req2.as_bytes()).unwrap();
        let mut resp2 = String::new();
        s2.read_to_string(&mut resp2).unwrap();
        assert!(resp2.contains("206 Partial Content"), "got {resp2}");
        assert!(resp2.ends_with("456789"), "got {resp2}");

        use crate::shell_app::offline::{digest, transfer};
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("partial");
        let out = dir.path().join("output");
        let url = format!("http://127.0.0.1:{port}/api/valor/stream/fp_stream_test?token={token}");
        for (method, range, status, length) in [
            ("HEAD", "0-0", "200", 16),
            ("GET", "0-0", "206", 1),
            ("GET", "16-", "416", 0),
            ("GET", "-2", "206", 2),
        ] {
            let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(socket,"{method} /api/valor/stream/fp_stream_test?token={token} HTTP/1.1\r\nHost: localhost\r\nRange: bytes={range}\r\n\r\n").unwrap();
            let mut response = String::new();
            socket.read_to_string(&mut response).unwrap();
            assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
            assert!(response.contains(&format!("Content-Length: {length}\r\n")));
            if method == "HEAD" {
                assert!(response.ends_with("\r\n\r\n"));
            }
            if status == "416" {
                assert!(response.contains("Content-Range: bytes */16"));
            }
        }
        let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut reader = std::io::BufReader::new(socket.try_clone().unwrap());
        for i in 0..3 {
            use std::io::BufRead;
            write!(socket,"GET /api/valor/stream/fp_stream_test?token={token} HTTP/1.1\r\nHost: localhost\r\nRange: bytes={i}-{i}\r\nConnection: keep-alive\r\n\r\n").unwrap();
            let mut header = String::new();
            while !header.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut header).unwrap() > 0);
            }
            assert!(header.contains("206 Partial Content"));
            let mut byte = [0];
            reader.read_exact(&mut byte).unwrap();
            assert_eq!(byte[0], b'0' + i);
        }
        drop(reader);
        drop(socket);
        let data = std::env::var_os("VALOR_TEST_VIDEO")
            .map(|p| std::fs::read(p).unwrap())
            .unwrap_or_else(|| vec![23; 524288]);
        std::fs::write(tmp.path(), &data).unwrap();
        let tag = digest(&mut data.as_slice()).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        assert_eq!(
            transfer(&url, &base, &out, &stop, || true, |_, _| {})
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert!(!out.exists());
        let run = |url: &str| transfer(url, &base, &out, &stop, || false, |_, _| {});
        assert!(run(&url.replace(token, "invalid")).is_err());
        assert!(!out.exists());
        for size in [data.len() / 2, data.len(), 1, 0] {
            std::fs::write(base.with_extension("part"), &data[..size]).unwrap();
            let expected = if size == 1 {
                "0".repeat(64)
            } else {
                tag.clone()
            };
            std::fs::write(
                base.with_extension("json"),
                serde_json::json!({"total":data.len(),"tag":expected}).to_string(),
            )
            .unwrap();
            run(&url).unwrap();
            assert_eq!(
                digest(&mut std::fs::File::open(&out).unwrap()).unwrap(),
                tag
            );
            std::fs::remove_file(&out).unwrap();
        }
        assert!(transfer(
            &url,
            &base,
            &out,
            &stop,
            || false,
            |_, _| stop.store(true, std::sync::atomic::Ordering::Relaxed)
        )
        .is_err());
        stop.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(!out.exists());
        std::fs::write(base.with_extension("part"), b"broken").unwrap();
        assert!(run(&url).is_err());
        assert!(!out.exists());
        run(&url).unwrap();
    }

    #[test]
    fn x25519_chacha20poly1305_e2ee_auth_and_encrypted_catalog_roundtrip() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"ENCRYPTED_MEDIA_RANGE_DATA").unwrap();
        let port = 19474;
        let mut mgr = ValorShareManager::new();
        let item = mk_item("fp_e2ee", &tmp.path().to_string_lossy());
        let hashed_pw = ValorShareRule::hash_password("hunter2!secret");
        assert!(hashed_pw.starts_with("$pbkdf2-sha256$100000$"));
        let settings = ValorShareSettings {
            enabled: true,
            port,
            server_name: "CryptoValor".into(),
            rules: vec![ValorShareRule {
                id: "r_e2ee".into(),
                scope_kind: "item".into(),
                target_path: item.file_path.clone(),
                label: "E2EE Secret".into(),
                access_mode: "password".into(),
                username: "bob".into(),
                password: hashed_pw,
                enabled: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        mgr.update_data(&settings, &[item], &HashMap::new());
        std::thread::sleep(Duration::from_millis(80));

        // Opt in to exercising the iPhone wire client against this live fixture.
        #[cfg(target_os = "macos")]
        if std::env::var_os("VALOR_TEST_SWIFT").is_some() {
            let dir = tempfile::tempdir().unwrap();
            let binary = dir.path().join("valor-share-smoke");
            let build = std::process::Command::new("swiftc")
                .current_dir(ios_sources())
                .args(["Sources/ShareClient.swift", "Sources/Media.swift", "Tests/Smoke.swift", "-o"])
                .arg(&binary)
                .status()
                .unwrap();
            assert!(build.success());
            assert!(std::process::Command::new(binary).status().unwrap().success());
        }

        let mut s_hs = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s_hs.write_all(b"GET /api/valor/handshake HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut hs_resp = String::new();
        s_hs.read_to_string(&mut hs_resp).unwrap();
        let hs_json: serde_json::Value = serde_json::from_str(hs_resp.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        let key_id = hs_json["key_id"].as_str().unwrap();
        let server_pub = hs_json["server_pubkey"].as_str().unwrap();

        let rng = SystemRandom::new();
        let cli_priv = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &rng).unwrap();
        let cli_pub_b64 = base64::engine::general_purpose::STANDARD.encode(cli_priv.compute_public_key().unwrap().as_ref());
        let shared_key = derive_x25519_chacha_key(cli_priv, server_pub).unwrap();
        let creds_pt = serde_json::json!({ "username": "bob", "password": "hunter2!secret" });
        let (nonce, ciphertext) = aead_seal(&shared_key, key_id.as_bytes(), &serde_json::to_vec(&creds_pt).unwrap()).unwrap();

        let auth_body = serde_json::json!({
            "key_id": key_id,
            "client_pubkey": cli_pub_b64,
            "nonce": nonce,
            "ciphertext": ciphertext,
        }).to_string();
        let mut s_auth = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req_auth = format!(
            "POST /api/valor/auth HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
            auth_body.len(),
            auth_body
        );
        s_auth.write_all(req_auth.as_bytes()).unwrap();
        let mut auth_resp = String::new();
        s_auth.read_to_string(&mut auth_resp).unwrap();
        assert!(auth_resp.contains("200 OK"), "got {auth_resp}");
        let enc_resp: serde_json::Value = serde_json::from_str(auth_resp.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(enc_resp["encrypted"].as_bool(), Some(true));
        let pt_auth = aead_open(
            &shared_key,
            enc_resp["aad"].as_str().unwrap().as_bytes(),
            enc_resp["nonce"].as_str().unwrap(),
            enc_resp["ciphertext"].as_str().unwrap(),
        ).unwrap();
        let auth_json: serde_json::Value = serde_json::from_slice(&pt_auth).unwrap();
        let session_tok = auth_json["token"].as_str().unwrap();

        let mut s_items = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req_items = format!(
            "GET /api/valor/items HTTP/1.1\r\nHost: localhost\r\nX-Valor-Token: {session_tok}\r\nX-Valor-Enc: chacha20-poly1305\r\n\r\n"
        );
        s_items.write_all(req_items.as_bytes()).unwrap();
        let mut items_resp = String::new();
        s_items.read_to_string(&mut items_resp).unwrap();
        let enc_items: serde_json::Value = serde_json::from_str(items_resp.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(enc_items["encrypted"].as_bool(), Some(true));
        let pt_items = aead_open(
            &shared_key,
            b"valor-items-v1",
            enc_items["nonce"].as_str().unwrap(),
            enc_items["ciphertext"].as_str().unwrap(),
        ).unwrap();
        let cat: serde_json::Value = serde_json::from_slice(&pt_items).unwrap();
        let stream_path = cat["items"][0]["stream_path"].as_str().unwrap();
        assert!(stream_path.contains("?st="), "expected HMAC signed stream url: {stream_path}");

        let mut s_str = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req_str = format!("GET {stream_path} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=0-8\r\n\r\n");
        s_str.write_all(req_str.as_bytes()).unwrap();
        let mut str_resp = String::new();
        s_str.read_to_string(&mut str_resp).unwrap();
        assert!(str_resp.ends_with("ENCRYPTED"), "got {str_resp}");
    }

    #[test]
    fn transcode_height_caps_at_original_and_adapts_to_bandwidth() {
        assert_eq!(share_rendition(720, Some(480), true), Some(480));
        assert_eq!(share_rendition(720, Some(720), false), None);
        assert_eq!(share_rendition(720, Some(1080), true), Some(720));
        assert_eq!(resolve_transcode_height("original", Some(720), None), None);
        assert_eq!(resolve_transcode_height("1080p", Some(720), None), None);
        assert_eq!(resolve_transcode_height("720p", Some(720), None), None);
        assert_eq!(resolve_transcode_height("480p", Some(720), None), Some(480));
        assert_eq!(resolve_transcode_height("360p", Some(720), None), Some(360));
        assert_eq!(resolve_transcode_height("auto", Some(1080), Some(1000)), Some(360));
        assert_eq!(resolve_transcode_height("auto", Some(1080), Some(2500)), Some(480));
        assert_eq!(resolve_transcode_height("auto", Some(1080), Some(5000)), Some(720));
        assert_eq!(resolve_transcode_height("auto", Some(720), Some(5000)), None);
        assert_eq!(resolve_transcode_height("auto", Some(2160), Some(25000)), Some(1080));
        assert_eq!(resolve_transcode_height("1080p", Some(2160), None), Some(1080));
    }

    #[test]
    fn range_semantics() {
        use ByteRange::*;
        for (spec,expected) in [("0-0",Partial(0,0)),("99-",Partial(99,99)),("-10",Partial(90,99)),
            ("90-500",Partial(90,99)),(" 5-9 ",Partial(5,9)),("100-",Unsatisfiable),("-0",Unsatisfiable),
            ("0-9,20-29",Full),("4-3",Full),("x-y",Full)] {
            assert_eq!(byte_range(&format!("bytes={spec}"),100),expected);
        }
        assert_eq!(byte_range("bytes=0-",0),Unsatisfiable);
        assert_eq!(byte_range("items=0-9",100),Full);
    }

    #[test]
    fn path_percent_decode_keeps_plus_literal() {
        // Path segments: '+' is a literal plus (RFC 3986).
        assert_eq!(percent_decode("abc+def"), "abc+def");
        assert_eq!(percent_decode("a%20b"), "a b");
        // Query values: form decoding, '+' means space.
        assert_eq!(percent_decode_form("a+b"), "a b");
        assert_eq!(percent_decode_form("a%2Bb"), "a+b");
    }

    #[test]
    fn server_subtitles_are_independent_of_cast() {
        let mut s = valor_core::settings::Settings::default();
        s.cast.always_burn_subtitles = true;
        assert!(!share_prefs(&s.valor_share, 720).always_burn_subtitles);
        s.cast.always_burn_subtitles = false;
        s.valor_share.stream_burn_subtitles = true;
        assert!(share_prefs(&s.valor_share, 720).always_burn_subtitles);
    }

    #[test]
    fn hls_start_offset_stamp_is_idempotent_and_correct() {
        let pl = "#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:2.0,\nseg_00000.ts\n";
        let once = stamp_hls_start_offset(pl.as_bytes(), 124.0);
        assert!(once.contains("#EXT-X-START:TIME-OFFSET=124.000"), "{once}");
        assert!(once.starts_with("#EXTM3U"), "{once}");
        let twice = stamp_hls_start_offset(once.as_bytes(), 3662.5);
        assert_eq!(twice.matches("#EXT-X-START").count(), 1, "{twice}");
        assert!(twice.contains("TIME-OFFSET=3662.500"), "{twice}");
        assert!(twice.contains("seg_00000.ts"), "{twice}");
    }

    #[test]
    fn quality_ladder_and_auto_height_match_client_thresholds() {
        assert_eq!(quality_ladder_for_height(Some(1080), true), vec!["Auto", "Original", "720p", "480p", "360p"]);
        assert_eq!(quality_ladder_for_height(Some(720), true), vec!["Auto", "Original", "480p", "360p"]);
        assert_eq!(quality_ladder_for_height(Some(480), false), vec!["Auto", "Original"]);
        assert_eq!(auto_quality_height(0, Some(1080)), 360);
        assert_eq!(auto_quality_height(1400, Some(1080)), 360);
        assert_eq!(auto_quality_height(1401, Some(1080)), 480);
        assert_eq!(auto_quality_height(3001, Some(1080)), 720);
        assert_eq!(auto_quality_height(8001, Some(1080)), 1080);
        assert_eq!(auto_quality_height(99_000, Some(720)), 720);
    }

    #[test]
    fn specific_password_rule_overrides_open_library_rule_fail_closed() {
        let public_item = mk_item("fp_pub", r"F:/Movies/Public.mkv");
        let secret_item = mk_item("fp_sec", r"F:/Private/Secret.mkv");
        let snap = ValorShareSnapshot {
            file_rules: HashMap::new(),
            bridge: Default::default(),
            rate_window: Default::default(),
            settings: ValorShareSettings {
                enabled: true,
                port: 9472,
                server_name: "Test".into(),
                instance_id: "inst_rule_test".into(),
                run_in_background: false,
                start_at_sign_in: false,
                rules: vec![
                    ValorShareRule {
                        id: "r_all_open".into(),
                        scope_kind: "all".into(),
                        target_path: String::new(),
                        label: "All".into(),
                        access_mode: "open".into(),
                        username: String::new(),
                        password: String::new(),
                        active_from_unix: None,
                        expires_at_unix: None,
                        one_play_only: false,
                        plays_completed: 0,
                        enabled: true,
                    },
                    ValorShareRule {
                        id: "r_priv_pwd".into(),
                        scope_kind: "folder".into(),
                        target_path: r"F:/Private".into(),
                        label: "Private".into(),
                        access_mode: "password".into(),
                        username: "alice".into(),
                        password: ValorShareRule::hash_password("s3cr3t"),
                        active_from_unix: None,
                        expires_at_unix: None,
                        one_play_only: false,
                        plays_completed: 0,
                        enabled: true,
                    },
                ],
                ..ValorShareSettings::default()
            },
            items: vec![public_item, secret_item],
            positions: HashMap::new(),
            telemetry: HashMap::new(),
            thumb_dir: None,
            index: Default::default(),
            revision: 0,
            library_roots: Vec::new(),
            matches: HashMap::new(),
            item_versions: Default::default(),
            counts: Default::default(),
            compat: Mutex::default(),
            sessions: HashMap::new(),
            hmac_secret: [7u8; 32],
            sync_rooms: HashMap::new(),
            pending_invites: Vec::new(),
            stream_opens: Default::default(),
            cpu_pipes: Default::default(),
            archives: Default::default(),
            active_streams: Arc::new(AtomicUsize::new(0)),
            bytes_sent: Arc::new(AtomicU64::new(0)),
            recent_clients: Arc::new(Mutex::new(HashMap::new())),
            active_stream_detail: Arc::new(Mutex::new(None)),
            hls_sessions: Arc::new(Mutex::new(HashMap::new())),
            segment_dir: tempfile::tempdir().unwrap(),
        };

        let anon = authorized_items_for(&snap, 1000, None);
        assert_eq!(anon.len(), 1);
        assert_eq!(anon[0].0.fingerprint, "fp_pub");

        let authed = authorized_items_for(&snap, 1000, Some(&("alice".into(), "s3cr3t".into())));
        assert_eq!(authed.len(), 2);
    }

    #[test]
    fn watch_embed_css_has_uncorrupted_cinema_styles() {
        let settings = test_settings();
        let port = settings.port;
        let mut manager = ValorShareManager::new();
        manager.update_data(&settings, &[], &HashMap::new());

        let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            socket,
            "GET {} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            valor_player::download::lan_link::EMBED_PATH
        )
        .unwrap();
        let mut response = Vec::new();
        socket.read_to_end(&mut response).unwrap();
        let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let headers = String::from_utf8_lossy(&response[..split]);
        assert!(headers.starts_with("HTTP/1.1 200 OK"));
        let html = String::from_utf8(gunzip_body(&response[split + 4..]).unwrap()).unwrap();
        let css_start = html.find("<style>").unwrap() + "<style>".len();
        let css_end = css_start + html[css_start..].find("</style>").unwrap();
        let css = &html[css_start..css_end];
        assert!(!css.contains("@import"));
        let cinema_idx = css.find(".cinema-player").unwrap();
        let prefix = &css[..cinema_idx];
        assert_eq!(
            prefix.matches('"').count() % 2,
            0,
            "unbalanced double quotes in watch embed CSS before .cinema-player"
        );
        assert!(css.contains(".cinema-icon"));
    }
}

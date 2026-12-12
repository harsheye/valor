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
use valor_core::models::{MediaItem, PlaybackPosition};
use valor_core::settings::{ValorShareRule, ValorShareSettings};

pub const VALOR_DISCOVERY_PORT: u16 = 9473;
const VALOR_DISCOVER_MAGIC: &[u8] = b"VALOR_DISCOVER_V1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValorRemoteItemDto {
    pub fingerprint: String,
    pub title: String,
    pub kind: String,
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
    pub is_hdr: Option<bool>,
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
    /// Last playhead anchor reported by segment serving (throttle input):
    /// begin + segments served so far is approximated by encoded frontier
    /// minus consumed... we track max segment end requested by clients.
    pub last_served_end_secs: std::sync::atomic::AtomicU64,
}

pub struct ValorShareSnapshot {
    pub settings: ValorShareSettings,
    pub items: Vec<MediaItem>,
    pub positions: HashMap<String, PlaybackPosition>,
    pub telemetry: HashMap<String, valor_core::models::MediaTelemetry>,
    pub thumb_dir: Option<PathBuf>,
    pub sessions: HashMap<String, ValorSession>,
    pub hmac_secret: [u8; 32],
    pub sync_rooms: HashMap<String, SyncPlayRoom>,
    pub pending_invites: Vec<SyncPlayInviteDto>,
    pub active_streams: Arc<AtomicUsize>,
    pub bytes_sent: Arc<AtomicU64>,
    pub recent_clients: Arc<Mutex<HashMap<String, i64>>>,
    pub rate_window: Arc<Mutex<std::collections::VecDeque<(std::time::Instant, u64)>>>,
    pub active_stream_detail: Arc<Mutex<Option<(String, String, u32, String, std::time::Instant)>>>,
    /// Live Valor Share HLS transcode sessions by session id. Guest
    /// players get `.../stream/<fp>?t&quality` → redirect to
    /// `/api/valor/hls/<id>/master.m3u8`; segments are disk-cached.
    pub hls_sessions: Arc<Mutex<HashMap<String, ShareHlsSession>>>,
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
            settings: ValorShareSettings::default(),
            items: Vec::new(),
            positions: HashMap::new(),
            telemetry: HashMap::new(),
            thumb_dir: None,
            sessions: HashMap::new(),
            hmac_secret,
            sync_rooms: HashMap::new(),
            pending_invites: Vec::new(),
            active_streams: Arc::new(AtomicUsize::new(0)),
            bytes_sent: Arc::new(AtomicU64::new(0)),
            recent_clients: Arc::new(Mutex::new(HashMap::new())),
            rate_window: Arc::new(Mutex::new(std::collections::VecDeque::new())),
            active_stream_detail: Arc::new(Mutex::new(None)),
            hls_sessions: Arc::new(Mutex::new(HashMap::new())),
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
        {
            let mut snap = self.snapshot.write();
            snap.settings = settings.clone();
            snap.items = items
                .iter()
                .filter(|it| {
                    !it.is_missing
                        && !it.file_path.starts_with("http://")
                        && !it.file_path.starts_with("https://")
                })
                .cloned()
                .collect();
            snap.positions = positions.clone();
            snap.telemetry = telemetry.clone();
        }

        let now_unix = chrono::Utc::now().timestamp();
        let has_active_rule = settings.rules.iter().any(|r| r.is_active_at(now_unix));
        let has_sync_room = !self.snapshot.read().sync_rooms.is_empty();
        if !settings.enabled || (!has_active_rule && !has_sync_room) {
            self.stop();
            return;
        }

        let desired_port = settings.port.max(1024);
        if self.running_port != Some(desired_port) {
            self.stop();
            match start_share_server(
                desired_port,
                Arc::clone(&self.snapshot),
                Arc::clone(&self.handshakes),
            ) {
                Ok(stop_flag) => {
                    self.shutdown = Some(stop_flag);
                    self.running_port = Some(desired_port);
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

    pub fn stop(&mut self) {
        if let Some(flag) = self.shutdown.take() {
            flag.store(true, Ordering::SeqCst);
            if let Some(port) = self.running_port {
                let _ = TcpStream::connect_timeout(
                    &SocketAddr::from(([127, 0, 0, 1], port)),
                    Duration::from_millis(80),
                );
            }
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
        let session_clients = snap
            .sessions
            .values()
            .filter(|s| s.expires_at > now_unix)
            .count();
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
        let active_streams = if detail.is_some() { raw_active.max(1) } else { raw_active };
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
            clients_connected: session_clients.max(recent_count),
            active_streams,
            bytes_sent: bytes_now,
            outgoing_mbps: mbps,
            active_stream_detail: detail,
        }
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
    let mut found = Vec::new();
    let ifaces = valor_core::net::detect_all_local_lan_interfaces();
    let local_ips: std::collections::HashSet<std::net::IpAddr> = ifaces
        .iter()
        .map(|(ip, _)| std::net::IpAddr::V4(*ip))
        .collect();

    let mut sockets: Vec<UdpSocket> = Vec::new();
    let per_socket_timeout = Duration::from_millis(80);

    for (ip, mask) in &ifaces {
        if let Ok(sock) = UdpSocket::bind(SocketAddr::from((*ip, 0))) {
            let _ = sock.set_broadcast(true);
            let _ = sock.set_read_timeout(Some(per_socket_timeout));
            if let Some(bcast) = valor_core::net::directed_broadcast(*ip, *mask) {
                let _ = sock.send_to(VALOR_DISCOVER_MAGIC, (bcast, VALOR_DISCOVERY_PORT));
            }
            let _ = sock.send_to(
                VALOR_DISCOVER_MAGIC,
                SocketAddr::from(([255, 255, 255, 255], VALOR_DISCOVERY_PORT)),
            );
            sockets.push(sock);
        }
    }

    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        let _ = sock.set_broadcast(true);
        let _ = sock.set_read_timeout(Some(per_socket_timeout));
        let _ = sock.send_to(
            VALOR_DISCOVER_MAGIC,
            SocketAddr::from(([255, 255, 255, 255], VALOR_DISCOVERY_PORT)),
        );
        let _ = sock.send_to(
            VALOR_DISCOVER_MAGIC,
            SocketAddr::from(([127, 0, 0, 1], VALOR_DISCOVERY_PORT)),
        );
        sockets.push(sock);
    }

    if sockets.is_empty() {
        return found;
    }

    let mut buf = [0u8; 2048];
    let mut seen_urls = std::collections::HashSet::new();
    let mut seen_ids = std::collections::HashSet::new();
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        let mut any_received = false;
        for sock in &sockets {
            while let Ok((n, src)) = sock.recv_from(&mut buf) {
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
        if !any_received && std::time::Instant::now() >= deadline {
            break;
        }
    }
    found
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
) -> Result<Arc<AtomicBool>, String> {
    let listener = TcpListener::bind(("0.0.0.0", port))
        .map_err(|e| format!("Could not bind Valor Share Server on port {port}: {e}"))?;
    let _ = listener.set_nonblocking(true);
    let shutdown = Arc::new(AtomicBool::new(false));

    let flag_http = Arc::clone(&shutdown);
    let snap_http = Arc::clone(&snapshot);
    let hs_http = Arc::clone(&handshakes);
    std::thread::Builder::new()
        .name("valor-share-http".into())
        .spawn(move || {
            while !flag_http.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let snap = Arc::clone(&snap_http);
                        let hs = Arc::clone(&hs_http);
                        std::thread::spawn(move || handle_http_client(stream, snap, hs));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(35));
                    }
                    Err(_) => break,
                }
            }
        })
        .map_err(|e| format!("Failed to spawn HTTP server thread: {e}"))?;

    if let Ok(udp) = UdpSocket::bind(("0.0.0.0", VALOR_DISCOVERY_PORT)) {
        let _ = udp.set_read_timeout(Some(Duration::from_millis(250)));
        let flag_udp = Arc::clone(&shutdown);
        let snap_udp = Arc::clone(&snapshot);
        std::thread::Builder::new()
            .name("valor-share-discovery".into())
            .spawn(move || {
                let mut buf = [0u8; 256];
                while !flag_udp.load(Ordering::Relaxed) {
                    if let Ok((n, src)) = udp.recv_from(&mut buf) {
                        if &buf[..n] == VALOR_DISCOVER_MAGIC {
                            let snap = snap_udp.read();
                            let now = chrono::Utc::now().timestamp();
                            let has_active_rule = snap.settings.rules.iter().any(|r| r.is_active_at(now));
                            if snap.settings.enabled && !snap.settings.private_sharing && has_active_rule {
                                let open_count = count_items_by_mode(&snap, now, "open");
                                let protected_count = count_items_by_mode(&snap, now, "password");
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
    }

    Ok(shutdown)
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

pub fn rule_matches_item(rule: &ValorShareRule, item: &MediaItem) -> bool {
    match rule.scope_kind.as_str() {
        "all" => true,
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

fn count_items_by_mode(snap: &ValorShareSnapshot, now_unix: i64, access_mode: &str) -> usize {
    let active_rules: Vec<&ValorShareRule> = snap
        .settings
        .rules
        .iter()
        .filter(|r| r.is_active_at(now_unix) && r.access_mode == access_mode)
        .collect();
    if active_rules.is_empty() {
        return 0;
    }
    snap.items
        .iter()
        .filter(|it| active_rules.iter().any(|r| rule_matches_item(r, it)))
        .count()
}

pub fn rule_specificity(rule: &ValorShareRule) -> (u8, usize) {
    match rule.scope_kind.as_str() {
        "item" => (3, norm_cmp_path(&rule.target_path).len()),
        "folder" => (2, norm_cmp_path(&rule.target_path).len()),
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
    for it in &snap.items {
        let mut best_spec: Option<(u8, usize)> = None;
        let mut winning: Vec<&ValorShareRule> = Vec::new();
        for &r in &active_rules {
            if !rule_matches_item(r, it) {
                continue;
            }
            let spec = rule_specificity(r);
            match best_spec {
                None => {
                    best_spec = Some(spec);
                    winning.push(r);
                }
                Some(cur) if spec > cur => {
                    best_spec = Some(spec);
                    winning.clear();
                    winning.push(r);
                }
                Some(cur) if spec == cur => {
                    winning.push(r);
                }
                _ => {}
            }
        }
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
            if let Ok(hex) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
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
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, HEAD, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, X-Valor-Auth, X-Valor-Token, X-Valor-Enc, Range, Content-Type, Accept-Encoding\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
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
        write_json_gz(
            &mut stream,
            "200 OK",
            &serde_json::json!({
                "key_id": key_id,
                "server_pubkey": server_pubkey,
                "cipher": "X25519+HKDF-SHA256+ChaCha20-Poly1305",
            }),
            client_accepts_gzip,
        );
        return;
    }

    if method == "GET" && path_only == "/api/valor/info" {
        let snap = snapshot.read();
        let info = serde_json::json!({
            "device_id": snap.settings.instance_id,
            "name": snap.settings.server_name,
            "version": "1.1.0",
            "cipher": "X25519+HKDF-SHA256+ChaCha20-Poly1305+PBKDF2",
            "port": snap.settings.port,
            "open_count": count_items_by_mode(&snap, now_unix, "open"),
            "protected_count": count_items_by_mode(&snap, now_unix, "password"),
        });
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

        let mut snap = snapshot.write();
        let has_pwd_rules = snap
            .settings
            .rules
            .iter()
            .any(|r| r.is_active_at(now_unix) && r.access_mode == "password");
        let matched_rule_ids: Vec<String> = snap
            .settings
            .rules
            .iter()
            .filter(|r| {
                r.is_active_at(now_unix)
                    && (r.access_mode == "open"
                        || (r.access_mode == "password" && credentials_match_rule(r, Some(&creds))))
            })
            .map(|r| r.id.clone())
            .collect();
        let pwd_matched = snap.settings.rules.iter().any(|r| {
            r.is_active_at(now_unix)
                && r.access_mode == "password"
                && credentials_match_rule(r, Some(&creds))
        });

        if has_pwd_rules && !pwd_matched && (!creds.0.is_empty() || !creds.1.is_empty()) {
            {
                let mut fails = AUTH_FAILURES.lock();
                let entry = fails.entry(peer_ip.clone()).or_insert((0, now_unix + 60));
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
            let open_cnt = count_items_by_mode(&snap, now_unix, "open");
            if open_cnt == 0 {
                write_simple(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"Password required\"}");
                return;
            }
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
        snap.sessions.retain(|_, s| s.expires_at > now_unix);
        snap.sessions.insert(
            token.clone(),
            ValorSession {
                authorized_rule_ids: matched_rule_ids,
                aead_key: session_aead,
                expires_at: now_unix + 12 * 3600,
            },
        );
        let unlocked = authorized_items_for_session(
            &snap,
            now_unix,
            Some(&token),
            Some(&creds),
            None,
        )
        .len();
        let plain_payload = serde_json::json!({
            "token": token,
            "server_name": snap.settings.server_name,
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
        let authorized = authorized_items_for_session(
            &snap,
            now_unix,
            parsed_auth.session_token.as_deref(),
            parsed_auth.creds.as_ref(),
            None,
        );

        let list: Vec<ValorRemoteItemDto> = authorized
            .into_iter()
            .map(|(it, rule)| {
                let is_ep = it.series_id.is_some()
                    || it.season_number.is_some()
                    || it.episode_number.is_some();
                let parsed = valor_library::parser::parse_media_filename(&it.file_path);
                let pos = snap.positions.get(&it.fingerprint);
                let folder = Path::new(&it.file_path)
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let st_tok = if rule.access_mode == "password" {
                    format!(
                        "?st={}",
                        sign_stream_url_token(&snap.hmac_secret, &it.fingerprint, now_unix + 12 * 3600)
                    )
                } else {
                    String::new()
                };
                let tele = snap.telemetry.get(&it.fingerprint);
                let tmdb_id = tele.and_then(|t| t.tmdb_id).or_else(|| parsed.tmdb_id.map(|n| n as u64));
                let ladder = quality_ladder_for_height(it.height, snap.settings.allow_transcoding);
                let stream_path = format!("/api/valor/stream/{}{}", it.fingerprint, st_tok);
                let hls_path = if snap.settings.allow_transcoding {
                    // stream_path already carries ?st=... for password
                    // rules; append quality with the right separator.
                    let sep = if stream_path.contains('?') { '&' } else { '?' };
                    Some(format!("{stream_path}{sep}quality=auto"))
                } else { None };
                ValorRemoteItemDto {
                    fingerprint: it.fingerprint.clone(),
                    title: it.title.clone(),
                    kind: if is_ep { "Episode".into() } else { "Movie".into() },
                    folder,
                    series_name: it.series_id.clone(),
                    season_number: it.season_number,
                    episode_number: it.episode_number,
                    year: parsed.year,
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
                    imdb_id: None,
                    is_hdr: Some(it.is_hdr),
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
                    genres: tele.map(|t| t.genres.clone()).unwrap_or_default(),
                    tmdb_rating: tele.and_then(|t| if t.vote_average > 0.0 { Some(t.vote_average) } else { None }),
                    direct_stream_path: Some(stream_path.clone()),
                    hls_stream_path: hls_path,
                    quality_ladder: ladder,
                    detail_path: Some(format!("/api/valor/detail/{}{}", it.fingerprint, st_tok)),
                    updated_age_seconds: pos.map(|pp| (now_unix - pp.updated_at.timestamp()).max(0)),
                }
            })
            .collect();

        let catalog_json = serde_json::json!({
            "server_name": snap.settings.server_name,
            "items": list,
        });
        if headers.get("x-valor-enc").is_some_and(|v| v.contains("chacha20")) {
            if let Some(sess_tok) = parsed_auth.session_token.as_deref() {
                if let Some(sess) = snap.sessions.get(sess_tok) {
                    if let Ok(pt_bytes) = serde_json::to_vec(&catalog_json) {
                        if let Ok((nonce, ciphertext)) =
                            aead_seal(&sess.aead_key, b"valor-items-v1", &pt_bytes)
                        {
                            write_json_gz(
                                &mut stream,
                                "200 OK",
                                &serde_json::json!({
                                    "encrypted": true,
                                    "nonce": nonce,
                                    "ciphertext": ciphertext,
                                }),
                                client_accepts_gzip,
                            );
                            return;
                        }
                    }
                }
            }
        }
        write_json_gz(&mut stream, "200 OK", &catalog_json, client_accepts_gzip);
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
            let stream_auth = parsed_auth.stream_st.as_deref().map(|st| (fp.as_str(), st));
            authorized_items_for_session(&snap, now_unix, parsed_auth.session_token.as_deref(), parsed_auth.creds.as_ref(), stream_auth)
                .into_iter()
                .find(|(it, _)| it.fingerprint == fp)
                .map(|(it, rule)| {
                    let secret = snap.hmac_secret;
                    let allow = snap.settings.allow_transcoding;
                    build_detail_json(&secret, &snap, it, rule, now_unix, allow)
                })
        };
        match found {
            Some(payload) => write_json_gz(&mut stream, "200 OK", &payload, client_accepts_gzip),
            None => write_simple(&mut stream, "404 Not Found", "application/json", b"{\"error\":\"Not found or not authorized\"}"),
        }
        return;
    }

    if (method == "GET" || method == "HEAD") && path_only.starts_with("/api/valor/stream/") {
        let fp = percent_decode(&path_only["/api/valor/stream/".len()..]);
        if fp.is_empty() || fp.contains("..") || fp.contains('/') || fp.contains('\\') {
            write_simple(&mut stream, "400 Bad Request", "text/plain", b"Invalid stream identifier");
            return;
        }
        let target_info = {
            let snap = snapshot.read();
            let parsed_auth = extract_request_credentials(&headers, &query, &snap, now_unix);
            let stream_auth = parsed_auth.stream_st.as_deref().map(|st| (fp.as_str(), st));
            authorized_items_for_session(
                &snap,
                now_unix,
                parsed_auth.session_token.as_deref(),
                parsed_auth.creds.as_ref(),
                stream_auth,
            )
            .into_iter()
            .find(|(it, _)| it.fingerprint == fp)
            .map(|(it, _)| (PathBuf::from(&it.file_path), it.title.clone(), it.height, snap.settings.clone()))
        };
        let Some((file_path, media_title, src_height, share_cfg)) = target_info else {
            write_simple(&mut stream, "403 Forbidden", "text/plain", b"Unauthorized or expired share");
            return;
        };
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
        if method == "GET" && share_cfg.allow_transcoding {
            if let Some(mut target_h) = resolve_transcode_height(quality, src_height, bw_kbps) {
                if share_cfg.max_stream_height > 0 {
                    target_h = target_h.min(share_cfg.max_stream_height);
                }
                *stream_detail.lock() = Some((
                    media_title.clone(),
                    peer_ip.clone(),
                    target_h,
                    format!("Transcode ({})", share_cfg.stream_encoder),
                    std::time::Instant::now(),
                ));
                // Preferred: cached HLS session (seekable, resumable,
                // segments survive for replay). The legacy Matroska pipe
                // remains as fallback when session start fails.
                if share_cfg.stream_method != "pipe" {
                    if serve_hls_transcoded(
                        &mut stream,
                        &snapshot,
                        &fp,
                        &media_title,
                        &file_path,
                        target_h,
                        start_secs,
                        &share_cfg,
                        want_audio,
                        want_sub,
                    ) {
                        return;
                    }
                    tracing::warn!("HLS share session start failed for {fp}; falling back to pipe transcode");
                }
                if serve_transcoded_stream(
                    &mut stream,
                    &file_path,
                    target_h,
                    start_secs,
                    &share_cfg,
                    &active_streams,
                    &bytes_sent,
                ) {
                    return;
                }
            }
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
        serve_file_range(
            &mut stream,
            &file_path,
            method == "HEAD",
            range_hdr,
            &active_streams,
            &bytes_sent,
        );
        return;
    }

    if (method == "GET" || method == "HEAD") && path_only.starts_with("/api/valor/hls/") {
        let rest = &path_only["/api/valor/hls/".len()..];
        // file_part keeps the FULL remainder (not split_once) so ABR nested
        // paths like "v720/seg_00001.m4s" survive intact.
        if let Some((sid, file_part)) = rest.split_once('/') {
            let _ = file_part;
            let range_hdr = headers.get("range").map(|s| s.as_str());
            if serve_share_hls_file(&mut stream, &snapshot, sid, &rest[sid.len() + 1..], method == "HEAD", range_hdr, client_accepts_gzip) {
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
            let stream_auth = parsed_auth.stream_st.as_deref().map(|st| (fp.as_str(), st));
            let allowed = authorized_items_for_session(
                &snap,
                now_unix,
                parsed_auth.session_token.as_deref(),
                parsed_auth.creds.as_ref(),
                stream_auth,
            )
            .into_iter()
            .any(|(it, _)| it.fingerprint == fp);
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

fn write_json<T: Serialize>(stream: &mut TcpStream, status: &str, payload: &T) {
    write_json_gz(stream, status, payload, false);
}

fn write_json_gz<T: Serialize>(stream: &mut TcpStream, status: &str, payload: &T, accept_gzip: bool) {
    if let Ok(bytes) = serde_json::to_vec(payload) {
        write_simple_gz(stream, status, "application/json", &bytes, accept_gzip);
    }
}

/// Whether the client accepts gzip (Accept-Encoding contains gzip / *).
pub(crate) fn accepts_gzip(headers: &HashMap<String, String>) -> bool {
    headers
        .get("accept-encoding")
        .map(|v| {
            let v = v.to_ascii_lowercase();
            v.split(',').any(|tok| {
                let tok = tok.trim().split(';').next().unwrap_or("").trim();
                tok == "gzip" || tok == "*"
            })
        })
        .unwrap_or(false)
}

/// Compressible content types for gzip: text-like payloads only.
/// Video/audio segments and images are already compressed — gzipping
/// them wastes CPU and can even grow the payload.
fn is_compressible_type(content_type: &str) -> bool {
    let ct = content_type.to_ascii_lowercase();
    ct.starts_with("text/")
        || ct.contains("json")
        || ct.contains("mpegurl")
        || ct.contains("xml")
        || ct.contains("javascript")
}

/// Gzip `body` when the client accepts it and the payload is worth it
/// (>= 256 bytes, compressible type). Returns (bytes, was_gzipped).
pub(crate) fn maybe_gzip(
    body: &[u8],
    content_type: &str,
    accept_gzip: bool,
) -> (Vec<u8>, bool) {
    if accept_gzip && body.len() >= 256 && is_compressible_type(content_type) {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write as _;
        let mut enc = GzEncoder::new(Vec::with_capacity(body.len() / 3), Compression::best());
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
    let (payload, gzipped) = maybe_gzip(body, content_type, accept_gzip);
    let cache = if content_type.contains("mpegurl") {
        "Cache-Control: public, max-age=4\r\n"
    } else if content_type.contains("json") {
        "Cache-Control: no-store\r\n"
    } else {
        "Cache-Control: no-store\r\n"
    };
    let encoding = if gzipped { "Content-Encoding: gzip\r\n" } else { "" };
    let vary = if accept_gzip && is_compressible_type(content_type) {
        "Vary: Accept-Encoding\r\n"
    } else {
        ""
    };
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: *\r\n{cache}{encoding}{vary}Content-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(&payload);
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

/// Decompress a gzipped request/response body. Returns None on any
/// error (caller falls back to the raw bytes).
pub(crate) fn gunzip_body(body: &[u8]) -> Option<Vec<u8>> {
    use flate2::read::GzDecoder;
    use std::io::Read as _;
    let mut dec = GzDecoder::new(body);
    let mut out = Vec::with_capacity(body.len().saturating_mul(3));
    // Cap output to avoid zip-bomb style blowups from untrusted peers.
    let mut limited = dec.take(8 * 1024 * 1024);
    limited.read_to_end(&mut out).ok()?;
    Some(out)
}

/// Gzip a JSON request body for sync peers (>= 256 bytes only; tiny
/// payloads are sent plain). Returns (bytes, gzipped).
pub(crate) fn gzip_request_body(body: &[u8]) -> (Vec<u8>, bool) {
    maybe_gzip(body, "application/json", true)
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("ts") => "video/mp2t",
        _ => "application/octet-stream",
    }
}

fn build_detail_json(
    secret: &[u8; 32],
    snap: &ValorShareSnapshot,
    it: &MediaItem,
    rule: &ValorShareRule,
    now_unix: i64,
    allow_transcoding: bool,
) -> serde_json::Value {
    let parsed = valor_library::parser::parse_media_filename(&it.file_path);
    let tele = snap.telemetry.get(&it.fingerprint);
    let tmdb_id = tele.and_then(|t| t.tmdb_id).or_else(|| parsed.tmdb_id.map(|n| n as u64));
    let probe = valor_cast::probe_media(Path::new(&it.file_path), it.duration, &[]);
    let duration = if probe.duration_secs > 0.0 { probe.duration_secs } else { it.duration };
    let size = if probe.size_bytes > 0 { probe.size_bytes } else { it.size_bytes };
    let bitrate = if duration > 0.0 && size > 0 { Some(((size as f64 * 8.0 / 1000.0) / duration) as u64) } else { None };
    let st_suffix = if rule.access_mode == "password" {
        format!("?st={}", sign_stream_url_token(secret, &it.fingerprint, now_unix + 12 * 3600))
    } else { String::new() };
    let join_q = |base: &str, q: &str| -> String {
        if st_suffix.is_empty() { format!("{base}?quality={q}") } else { format!("{base}{st_suffix}&quality={q}") }
    };
    let stream_base = format!("/api/valor/stream/{}", it.fingerprint);
    let ladder = quality_ladder_for_height(it.height.or_else(|| probe.video.as_ref().map(|v| v.height)).filter(|h| *h > 0), allow_transcoding);
    let stream_url = if allow_transcoding { join_q(&stream_base, "auto") } else { format!("{stream_base}{st_suffix}") };
    let qualities: Vec<serde_json::Value> = ladder.iter().map(|label| {
        let q = label.to_ascii_lowercase();
        let token = if q == "original" { "original".to_string() } else { q.clone() };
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
    let pos = snap.positions.get(&it.fingerprint);
    serde_json::json!({
        "fingerprint": it.fingerprint,
        "title": it.title,
        "file_name": Path::new(&it.file_path).file_name().map(|n| n.to_string_lossy().to_string()),
        "folder": Path::new(&it.file_path).parent().and_then(|pp| pp.file_name()).map(|n| n.to_string_lossy().to_string()),
        "kind": if it.series_id.is_some() || it.season_number.is_some() || it.episode_number.is_some() { "Episode" } else { "Movie" },
        "series_name": it.series_id,
        "season_number": it.season_number,
        "episode_number": it.episode_number,
        "year": parsed.year,
        "duration_secs": duration,
        "size_bytes": size,
        "width": it.width.or_else(|| probe.video.as_ref().map(|v| v.width)),
        "height": it.height.or_else(|| probe.video.as_ref().map(|v| v.height)).filter(|h| *h > 0),
        "video_codec": it.video_codec.clone().or_else(|| probe.video.as_ref().map(|v| v.codec.clone())),
        "audio_codec": it.audio_codec.clone().or_else(|| probe.audio_tracks.first().map(|a| a.codec.clone())),
        "container": Path::new(&it.file_path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()),
        "bitrate_kbps": bitrate,
        "is_hdr": it.is_hdr || probe.video.as_ref().is_some_and(|v| v.is_hdr),
        "tmdb_id": tmdb_id,
        "tmdb_rating": tele.and_then(|t| if t.vote_average > 0.0 { Some(t.vote_average) } else { None }),
        "genres": tele.map(|t| t.genres.clone()).unwrap_or_default(),
        "audio_tracks": audio_tracks,
        "subtitle_tracks": subtitle_tracks,
        "position_secs": pos.map(|pp| pp.position_secs).unwrap_or(0.0),
        "completed": pos.map(|pp| pp.completed).unwrap_or(false),
        "stream_url": stream_url,
        "direct_stream_url": format!("{stream_base}{st_suffix}"),
        "hls_stream_url": if allow_transcoding { Some(join_q(&stream_base, "auto")) } else { None },
        "thumb_url": format!("/api/valor/thumb/{}{}", it.fingerprint, st_suffix),
        "qualities": qualities,
        "quality_ladder": ladder,
        "transcoding": allow_transcoding,
        "server_name": snap.settings.server_name,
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
    let max_h = src_height.unwrap_or(1080).max(360);
    let want = match bw_kbps {
        0..=1400 => 360,
        1401..=3000 => 480,
        3001..=8000 => 720,
        _ => 1080,
    };
    want.min(max_h)
}

fn quality_token_for_height(target_h: u32) -> String {
    format!("{}p", target_h)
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
        "auto" => match bw_kbps {
            Some(bw) if bw < 1400 => Some(360),
            Some(bw) if bw < 3000 => Some(480),
            Some(bw) if bw < 8000 => Some(720),
            Some(bw) if bw < 16000 => Some(1080),
            _ => Some(720),
        },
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
    let trimmed = base_url
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let host_port = trimmed.split('/').next().unwrap_or(trimmed);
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
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2500)));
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
    let _ = stream.read_to_end(&mut raw);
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
        match gunzip_body(&raw[header_end + 4..]) {
            Some(decoded) => {
                resp_body_owned = decoded;
                &resp_body_owned
            }
            None => &raw[header_end + 4..],
        }
    } else {
        &raw[header_end + 4..]
    };
    if !(200..300).contains(&status_code) {
        let msg = String::from_utf8_lossy(resp_body);
        return Err(format!("HTTP {status_code}: {}", msg.trim()));
    }
    serde_json::from_slice(resp_body).map_err(|e| format!("Invalid JSON response: {e}"))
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

fn share_segment_cache_root() -> PathBuf {
    // Segment cache lives beside mpv cache (same cross-platform root the
    // player uses) so cleanup/pruning is discoverable in one place.
    valor_player::service::valor_cache_root().join("share-hls")
}

fn share_prefs(cfg: &ValorShareSettings, target_height: u32) -> valor_core::settings::CastPreferences {
    valor_core::settings::CastPreferences {
        max_height: target_height,
        max_bitrate_mbps: cfg.max_stream_bitrate_mbps,
        preferred_encoder: cfg.stream_encoder.clone(),
        force_sdr: cfg.stream_force_sdr,
        force_stereo: cfg.stream_force_stereo,
        normalize_loudness: cfg.stream_normalize_loudness,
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
) -> bool {
    if !file_path.is_file() {
        return false;
    }
    let probe = valor_cast::probe_media(file_path, 0.0, &[]);
    let avail = valor_cast::probe_available_encoders();
    // ABR ladder is the default Share path: one decode feeds 1080/720/480
    // (+ HEVC twins on NVENC-class hardware) so hls.js adapts to measured
    // throughput instead of a static quality guess. Only fall back to the
    // single-rendition encode when no hardware encoder exists.
    let use_abr = avail.nvenc || avail.qsv || avail.amf;
    let prefs = share_prefs(cfg, target_height);
    let sel_audio = want_audio
        .filter(|&a| a < probe.audio_tracks.len())
        .unwrap_or(0);
    let sel_sub = want_sub.filter(|&si| si < probe.subtitle_tracks.len());
    // Browser/share clients: SDR H.264 only for the base plan.
    let plan = valor_cast::plan_cast_route(
        &probe,
        valor_cast::CastProtocol::WebReceiver,
        sel_audio,
        sel_sub,
        &prefs,
        &avail,
    );
    let encoder = plan.ffmpeg_encoder.to_string();
    let accel = encoder != "libx264" && encoder != "copy";
    let root = share_segment_cache_root();
    let _ = std::fs::create_dir_all(&root);
    let begin = (start_secs.floor() / 2.0 * 2.0).max(0.0);
    let within = start_secs - begin;
    let cache_tag = format!(
        "{}-a{}",
        if use_abr { "abr2" } else { "single1" },
        sel_audio
    );
    let dir = valor_cast::transcode::segment_cache_dir(&root, fingerprint, target_height, &encoder, accel)
        .join(cache_tag)
        .join(format!("b{}", begin as u64));

    // Reuse a live session for the same fingerprint+height whose begin
    // bucket covers the requested start (seek-back/replay is then free).
    let sessions = {
        let snap = snapshot.read();
        snap.hls_sessions.clone()
    };
    {
        // Reuse a live session whose playlist covers the requested time.
        // The playlist's time 0 is the session's begin bucket, so the
        // redirect fragment must carry `start - begin` (not 0, and not
        // the fresh-session `within`): browsers seek to #t=, and the
        // embedded player reads the same value from its URL to set its
        // media-time offset. Getting this wrong made resumed/restored
        // playback restart at the session begin instead of the resume
        // point. Segments are 2s, so clamp to the 2s bucket grid.
        let reuse: Option<(String, f64)> = {
            let map = sessions.lock();
            map.iter()
                .find(|(_, sess)| {
                    if sess.fingerprint != fingerprint
                        || sess.height != target_height
                        || sess.abr != use_abr
                        || sess.dir != dir
                        || start_secs < sess.begin_secs
                        || sess.started.elapsed() >= Duration::from_secs(6 * 3600)
                        || !sess.handle.is_alive()
                    {
                        return false;
                    }
                    let finished = sess.handle.progress.lock().finished;
                    // Reuse anywhere inside the encoded frontier (seek-back
                    // and replay are free); previously only <=6s ahead.
                    finished || sess.handle.encoded_upto_secs() >= start_secs + 2.0
                })
                .map(|(id, sess)| (id.clone(), (start_secs - sess.begin_secs).max(0.0)))
        };
        if let Some((id, offset)) = reuse {
            let bucketed = (offset * 2.0).round() / 2.0;
            return write_hls_redirect(stream, &id, bucketed);
        }
        // Stop any older in-flight session for this same item+height so it
        // doesn't compete for CPU/GPU after a random skip.
        {
            let mut map = sessions.lock();
            map.retain(|_, sess| {
                !(sess.fingerprint == fingerprint
                    && sess.height == target_height
                    && !sess.handle.progress.lock().finished)
            });
        }
    }

    let session_id = format!(
        "s{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let cache_opts = valor_cast::transcode::HlsCacheOptions {
        keep_segments: true,
        segment_seconds: 2.0,
        fmp4: use_abr,
        abr_ladder: use_abr,
        throttle_ahead_secs: 60.0,
    };
    let handle = match valor_cast::transcode::HlsTranscodeSession::start_in_dir_arc(
        file_path, &dir, begin, probe.duration_secs.max(1.0), &plan, &cache_opts,
    ) {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("share HLS start failed: {e}");
            return false;
        }
    };
    // Wait for the first playlist so the redirect lands on a ready
    // asset. Cold starts (ffmpeg encoder init + first GOP on a large
    // file) regularly exceed 2s; giving up then made the client fall
    // back to the pipe transcode or fail with raw mpv -13. 25s matches
    // the player's patience while still failing truly dead encodes.
    // Wait on the session condvar instead of polling the filesystem.
    let master = dir.join("master.m3u8");
    let deadline = std::time::Instant::now() + Duration::from_secs(25);
    while !master.is_file() && std::time::Instant::now() < deadline {
        if !handle.is_alive() {
            break;
        }
        if !handle.wait_for_next_segment(Duration::from_millis(500)) {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    if !master.is_file() {
        if let Some(err) = handle.error_text() {
            tracing::error!("share HLS produced no playlist: {err}");
        }
        return false;
    }
    // Prune cache to ~4 GiB after starting a new encode.
    valor_cast::transcode::prune_segment_cache(&root, 4 * 1024 * 1024 * 1024);
    sessions.lock().insert(
        session_id.clone(),
        ShareHlsSession {
            title: media_title.to_owned(),
            encoder_label: format!("HLS ({encoder})"),
            dir: dir.clone(),
            fingerprint: fingerprint.to_string(),
            height: target_height,
            begin_secs: begin,
            handle,
            started: std::time::Instant::now(),
            abr: use_abr,
            last_served_end_secs: std::sync::atomic::AtomicU64::new(0),
        },
    );
    // Bound the live-session map: drop oldest finished/expired entries.
    {
        let mut map = sessions.lock();
        while map.len() > 8 {
            let oldest = map
                .iter()
                .min_by_key(|(_, v)| v.started)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => { map.remove(&k); }
                None => break,
            }
        }
    }
    write_hls_redirect(stream, &session_id, within)
}

fn write_hls_redirect(stream: &mut TcpStream, session_id: &str, within_secs: f64) -> bool {
    let loc = if within_secs > 0.5 {
        format!("/api/valor/hls/{session_id}/master.m3u8#t={:.2}", within_secs)
    } else {
        format!("/api/valor/hls/{session_id}/master.m3u8")
    };
    let hdr = format!(
        "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(hdr.as_bytes()).is_ok()
}

/// Serve playlist/segments for share HLS sessions. Playlists are
/// rewritten to absolute media time via `#EXT-X-START` offset comments
/// the local player reads from the `t` it requested (see player offset
/// plumbing); segments themselves are plain files with Range support.
fn serve_share_hls_file(
    stream: &mut TcpStream,
    snapshot: &Arc<RwLock<ValorShareSnapshot>>,
    session_id: &str,
    file_part: &str,
    head_only: bool,
    range_hdr: Option<&str>,
    accept_gzip: bool,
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
        let map = snap.hls_sessions.lock();
        match map.get(session_id) {
            Some(sess) => (
                sess.dir.clone(),
                sess.begin_secs,
                Arc::clone(&sess.handle),
                sess.title.clone(), sess.height, sess.encoder_label.clone(),
            ),
            None => return false,
        }
    };
    // Resolve nested variant paths without allowing escape from dir.
    let mut target = dir.clone();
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
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while !target.is_file() && std::time::Instant::now() < deadline {
            if !sess_handle.wait_for_next_segment(Duration::from_millis(500)) {
                std::thread::sleep(Duration::from_millis(80));
            }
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
            *snapshot.read().active_stream_detail.lock() = Some((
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
        .and_then(|n| n.split('.').next())
        .and_then(|n| n.parse::<f64>().ok())
    {
        let approx_playhead = begin_secs + n * 2.0;
        sess_handle.set_playhead_secs(approx_playhead);
        sess_handle.apply_throttle();
    }
    if file_part.ends_with(".m3u8") {
        if let Ok(bytes) = std::fs::read(&target) {
            // Stamp the session begin so every client (mpv fragment `#t=`,
            // hls.js STARTING_AT, Safari) can anchor playlist time 0 to
            // absolute media time. `#EXT-X-START:TIME-OFFSET` is the
            // standard attribute for exactly this.
            let body = stamp_hls_start_offset(&bytes, begin_secs);
            write_simple_gz(stream, "200 OK", "application/vnd.apple.mpegurl", body.as_bytes(), accept_gzip);
        }
        return true;
    }
    serve_file_range(stream, &target, head_only, range_hdr, &Arc::new(AtomicUsize::new(0)), &Arc::new(AtomicU64::new(0)));
    true
}

fn serve_transcoded_stream(
    stream: &mut TcpStream,
    path: &Path,
    target_height: u32,
    start_secs: f64,
    cfg: &ValorShareSettings,
    active_streams: &AtomicUsize,
    bytes_sent: &AtomicU64,
) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(ffmpeg_bin) = valor_cast::probe::find_binary("ffmpeg") else {
        return false;
    };
    let mut cmd = std::process::Command::new(ffmpeg_bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-fflags")
        .arg("+nobuffer")
        .arg("-flags")
        .arg("low_delay");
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
    let fast_height = target_height.min(720).max(2);
    let scale_plan = valor_cast::color::ScalePlan::Down(fast_height);
    let src_fps = probe.video.as_ref().map(|v| v.fps).unwrap_or(0.0);

    // Native fps preserved (no fps=30 force); GOP aligned to probed fps.
    let mut vf_parts: Vec<String> = Vec::new();
    if src_fps > 60.0 {
        vf_parts.push("fps=60".to_string());
    }
    if do_tonemap {
        let avail = valor_cast::probe_available_encoders();
        if avail.zimg {
            vf_parts.push(valor_cast::color::hdr_to_sdr_filter(peak_nits));
        } else {
            vf_parts.push(valor_cast::color::hdr_to_sdr_filter_no_zimg().to_string());
        }
    }
    if let Some(f) = scale_plan.ffmpeg_filter() {
        vf_parts.push(f);
    }
    vf_parts.push("format=yuv420p".to_string());
    if !vf_parts.is_empty() {
        cmd.arg("-vf").arg(vf_parts.join(","));
    }

    let vcodec = match cfg.stream_encoder.as_str() {
        "nvenc" => "h264_nvenc",
        "qsv" => "h264_qsv",
        "amf" => "h264_amf",
        "videotoolbox" | "vt" => "h264_videotoolbox",
        _ => "libx264",
    };
    cmd.arg("-c:v").arg(vcodec);
    // Pipe fallback is still VOD-over-HTTP (disk-like buffering by the
    // player), so use balanced presets — one rate-control mode only:
    // pure CQ/CRF here (no -b:v stack). The capped path lives in HLS.
    if vcodec == "libx264" {
        cmd.arg("-preset")
            .arg("veryfast")
            .arg("-crf")
            .arg("23");
    } else if vcodec == "h264_nvenc" {
        cmd.arg("-preset").arg("p4").arg("-tune").arg("hq").arg("-rc").arg("vbr").arg("-cq").arg("23");
    } else if vcodec == "h264_videotoolbox" {
        cmd.arg("-allow_sw").arg("0").arg("-realtime").arg("1").arg("-cq").arg("23");
    }
    let fps_hint = if src_fps > 1.0 { src_fps } else { 24.0 };
    let gop = ((fps_hint * 2.0).round() as u32).clamp(12, 240);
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
                        if tail.len() > 4096 { tail = tail[tail.len()-4096..].to_string(); }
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
    let _ = stream.set_write_timeout(None);
    let hdr = "HTTP/1.1 200 OK\r\nContent-Type: video/x-matroska\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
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
                            if e.kind() == std::io::ErrorKind::Interrupted
                                || e.kind() == std::io::ErrorKind::WouldBlock
                                || e.kind() == std::io::ErrorKind::TimedOut =>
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

fn serve_file_range(
    stream: &mut TcpStream,
    path: &Path,
    head_only: bool,
    range_hdr: Option<&str>,
    active_streams: &AtomicUsize,
    bytes_sent: &AtomicU64,
) {
    let Ok(mut file) = File::open(path) else {
        write_simple(stream, "404 Not Found", "text/plain", b"File not found");
        return;
    };
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mime = mime_for_path(path);

    let (status, start, end) = if let Some(rh) = range_hdr.and_then(|r| parse_range(r, total)) {
        ("206 Partial Content", rh.0, rh.1)
    } else {
        ("200 OK", 0, total.saturating_sub(1))
    };

    let len = if total == 0 {
        0
    } else {
        end.saturating_sub(start) + 1
    };
    // HLS segments (seg_NNNNN.ts/.m4s, init.mp4) are immutable once written;
    // cache them hard. Direct-play files never match these names. Playlist
    // (.m3u8) stays short-cache via write_simple_gz, not this path.
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let cache_hdr = if fname.contains("seg_") || fname == "init.mp4" {
        "Cache-Control: public, max-age=31536000, immutable\r\n"
    } else {
        ""
    };
    let mut hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\n{cache_hdr}Content-Length: {len}\r\nConnection: close\r\n"
    );
    if status.starts_with("206") {
        hdr.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    hdr.push_str("\r\n");
    if stream.write_all(hdr.as_bytes()).is_err() || head_only || len == 0 {
        return;
    }

    if file.seek(SeekFrom::Start(start)).is_err() {
        return;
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
}

fn parse_range(hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = hdr.trim().strip_prefix("bytes=")?.trim();
    // Multipart ranges ("0-99, 200-299") are legal HTTP. A single-part
    // server cannot answer them with a plain 206, so a range-aware
    // client sending them (VLC, browsers) must get the whole entity
    // (200 OK) instead of a 416 or a wrong partial. Cover only the
    // first range in full: answering with the first part alone is what
    // VLC's httpd does too.
    let first = spec.split(',').next()?.trim();
    let (s_str, e_str) = first.split_once('-')?;
    let s_str = s_str.trim();
    let e_str = e_str.trim();
    if s_str.is_empty() {
        if e_str.is_empty() {
            return None;
        }
        let suffix: u64 = e_str.parse().ok()?;
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = s_str.parse().ok()?;
    let end = if e_str.is_empty() {
        total - 1
    } else {
        e_str.parse::<u64>().ok()?.min(total - 1)
    };
    if start <= end && start < total {
        Some((start, end))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(fp: &str, path: &str) -> MediaItem {
        let now = chrono::Utc::now();
        MediaItem {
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

    #[test]
    fn share_rules_filter_scope_password_and_expiry() {
        let mut snap = ValorShareSnapshot::default();
        snap.items = vec![
            mk_item("fp_a", "F:\\Movies\\Action\\DieHard.mkv"),
            mk_item("fp_b", "F:\\Movies\\Drama\\Heat.mkv"),
            mk_item("fp_c", "F:\\TV\\Show\\S01E01.mkv"),
        ];
        snap.settings.rules = vec![
            ValorShareRule {
                id: "r1".into(),
                scope_kind: "folder".into(),
                target_path: "F:\\Movies\\Action".into(),
                label: "Action Open".into(),
                access_mode: "open".into(),
                enabled: true,
                ..Default::default()
            },
            ValorShareRule {
                id: "r2".into(),
                scope_kind: "item".into(),
                target_path: "F:\\Movies\\Drama\\Heat.mkv".into(),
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
    fn range_header_is_tolerant_like_vlc_httpd() {
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=10-", 100), Some((10, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        // Whitespace around the spec and numbers (VLC trims tokens).
        assert_eq!(parse_range("bytes= 5-9 ", 100), Some((5, 9)));
        // Multipart: answer the first range, as VLC's httpd does.
        assert_eq!(parse_range("bytes=0-9, 20-29", 100), Some((0, 9)));
        // Clamped end and unsatisfiable ranges.
        assert_eq!(parse_range("bytes=90-500", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=100-200", 100), None);
        assert_eq!(parse_range("items=0-9", 100), None);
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
        let public_item = mk_item("fp_pub", r"F:\Movies\Public.mkv");
        let secret_item = mk_item("fp_sec", r"F:\Private\Secret.mkv");
        let snap = ValorShareSnapshot {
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
                        target_path: r"F:\Private".into(),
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
            sessions: HashMap::new(),
            hmac_secret: [7u8; 32],
            sync_rooms: HashMap::new(),
            pending_invites: Vec::new(),
            active_streams: Arc::new(AtomicUsize::new(0)),
            bytes_sent: Arc::new(AtomicU64::new(0)),
            recent_clients: Arc::new(Mutex::new(HashMap::new())),
            active_stream_detail: Arc::new(Mutex::new(None)),
            hls_sessions: Arc::new(Mutex::new(HashMap::new())),
        };

        let anon = authorized_items_for(&snap, 1000, None);
        assert_eq!(anon.len(), 1);
        assert_eq!(anon[0].0.fingerprint, "fp_pub");

        let authed = authorized_items_for(&snap, 1000, Some(&("alice".into(), "s3cr3t".into())));
        assert_eq!(authed.len(), 2);
    }
}

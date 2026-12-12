//! Magnet / torrent streaming via a local aria2 daemon.
//!
//! Valor does not bundle a torrent engine. When the user pastes a
//! `magnet:` link (or drops/opens one), `TorrentStreamer`:
//!   1. finds (or spawns) `aria2c` with JSON-RPC on loopback,
//!   2. adds the magnet with sequential download + piece prioritization
//!      from the start, so playback can begin almost immediately,
//!   3. picks the largest video file in the torrent,
//!   4. serves that file over a local HTTP range server
//!      (`http://127.0.0.1:<port>/s/<token>`) that mpv opens like any
//!      other direct stream — seekable within the downloaded prefix,
//!      and it simply buffers ahead as pieces arrive.
//!
//! Everything fails soft: no aria2 binary → a clear, friendly error
//! ("install aria2…") instead of a dead player. Downloads keep running
//! in aria2 after playback stops (like a real torrent client); the
//! local file server is what shuts down.

use parking_lot::Mutex;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_WAIT_SECS: u64 = 90;
const VIDEO_EXTS: [&str; 12] = [
    "mkv", "mp4", "webm", "mov", "avi", "m4v", "ts", "mts", "m2ts", "wmv", "flv", "mpg",
];

/// One file inside a torrent, as aria2 reports it.
#[derive(Debug, Clone)]
pub struct TorrentFile {
    pub index: String,
    pub path: PathBuf,
    pub length: u64,
}

/// Live progress for the current torrent stream.
#[derive(Debug, Clone, Default)]
pub struct TorrentProgress {
    pub download_speed_bps: u64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub progress_pct: f32,
    pub peers: u32,
    pub ready: bool,
}

struct Aria2Daemon {
    child: Child,
    port: u16,
    secret: String,
}

impl Drop for Aria2Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Owns an aria2 daemon (spawned on demand) and the active torrent
/// stream file server. One active stream at a time is fine — switching
/// magnets swaps the served file and keeps downloading in the background.
pub struct TorrentStreamer {
    daemon: Mutex<Option<Aria2Daemon>>,
    stream_stop: Arc<AtomicBool>,
    active: Mutex<Option<ActiveStream>>,
    download_dir: PathBuf,
}

#[allow(dead_code)]
struct ActiveStream {
    gid: String,
    file: TorrentFile,
    token: String,
    progress: TorrentProgress,
    started: Instant,
}

impl TorrentStreamer {
    pub fn new() -> Self {
        Self {
            daemon: Mutex::new(None),
            stream_stop: Arc::new(AtomicBool::new(false)),
            active: Mutex::new(None),
            download_dir: torrent_download_dir(),
        }
    }

    /// Is an aria2c binary available on this machine?
    pub fn aria2_available() -> bool {
        crate::probe::find_binary("aria2c").is_some()
    }

    fn ensure_daemon(&self) -> Result<(), String> {
        if self.daemon.lock().is_some() {
            return Ok(());
        }
        let bin = crate::probe::find_binary("aria2c").ok_or_else(|| {
            "Torrent playback needs aria2c, which isn't installed yet. \
             Install aria2 (winget install aria2.aria2 on Windows, \
             brew install aria2 on macOS, apt install aria2 on Linux) \
             and try the magnet again."
                .to_string()
        })?;
        let _ = std::fs::create_dir_all(&self.download_dir);
        // Pick a free loopback port for RPC.
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Could not reserve a port for aria2: {e}"))?;
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(6800);
        drop(listener);
        let secret = format!("valor{:016x}", random_u64());
        let mut cmd = Command::new(&bin);
        cmd.arg("--enable-rpc")
            .arg("--rpc-listen-all=false")
            .arg("--rpc-listen-port")
            .arg(port.to_string())
            .arg("--rpc-secret")
            .arg(&secret)
            .arg("--dir")
            .arg(&self.download_dir)
            .arg("--continue=true")
            .arg("--max-connection-per-server=16")
            .arg("--split=16")
            .arg("--file-allocation=none")
            .arg("--disk-cache=64M")
            .arg("--summary-interval=0")
            .arg("--console-log-level=warn")
            .arg("--daemon=false")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("Could not start aria2c: {e}"))?;
        let daemon = Aria2Daemon { child, port, secret };
        // Wait until RPC answers (usually <200ms).
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut guard = self.daemon.lock();
        *guard = Some(daemon);
        loop {
            if rpc_call(guard.as_ref().unwrap(), "aria2.getVersion", json!([])).is_ok() {
                break;
            }
            if Instant::now() >= deadline {
                *guard = None;
                return Err(
                    "aria2c started but didn't answer, so torrent streaming \
                     can't start. Try again in a moment."
                        .to_string(),
                );
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        tracing::info!("aria2 daemon up for torrent streaming");
        Ok(())
    }

    /// Add a magnet and block (on the caller's worker thread, never the
    /// UI thread) until the largest video file can start streaming —
    /// i.e. metadata is known and the first pieces around the start of
    /// the file are on disk. Returns the local stream URL for mpv.
    pub fn stream_magnet(&self, magnet: &str) -> Result<String, String> {
        let magnet = magnet.trim();
        if !magnet.to_ascii_lowercase().starts_with("magnet:") {
            return Err("That doesn't look like a magnet link.".to_string());
        }
        self.ensure_daemon()?;
        let gid = {
            let guard = self.daemon.lock();
            let d = guard.as_ref().ok_or("aria2 daemon unavailable")?;
            let opts = json!({
                "dir": self.download_dir.to_string_lossy(),
                "continue": "true",
                "file-allocation": "none",
                "max-connection-per-server": "16",
                "split": "16",
                "seed-time": "0",
                "bt-metadata-only": "false",
                // Sequential + prioritize the head of the file so the
                // stream can start while the rest downloads.
                "bt-sequential-download": "true",
                "piece-length": "1M",
            });
            let res = rpc_call(d, "aria2.addUri", json!([[magnet], opts]))?;
            res.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| "aria2 refused the magnet link.".to_string())?
        };
        tracing::info!("aria2 torrent added gid={gid}");

        // Poll status until metadata arrives and the head is playable.
        let deadline = Instant::now() + Duration::from_secs(MAX_WAIT_SECS);
        let mut chosen: Option<TorrentFile> = None;
        let mut last_status;
        loop {
            let guard = self.daemon.lock();
            let d = guard.as_ref().ok_or("aria2 daemon unavailable")?;
            let status = rpc_call(
                d,
                "aria2.tellStatus",
                json!([gid, ["status", "totalLength", "completedLength", "downloadSpeed", "numPeers", "files", "errorMessage", "bittorrent"]]),
            )?;
            drop(guard);
            let st = status.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if st == "error" {
                let msg = status
                    .get("errorMessage")
                    .and_then(|v| v.as_str())
                    .unwrap_or("the torrent failed");
                return Err(format!(
                    "Torrent failed: {msg}. Check the magnet link and your connection."
                ));
            }
            last_status = st.to_string();
            if chosen.is_none() {
                if let Some(f) = largest_video_file(&status) {
                    chosen = Some(f);
                }
            }
            if let Some(file) = chosen.clone() {
                // Prioritize the first 64 pieces of the chosen file so
                // mpv gets a playable head immediately.
                let guard = self.daemon.lock();
                if let Some(d) = guard.as_ref() {
                    let _ = rpc_call(
                        d,
                        "aria2.changePieceSelection",
                        json!([gid, [0usize, 64usize], true]),
                    );
                }
                drop(guard);
                if head_playable(&file.path) {
                    let progress = progress_from(&status);
                    return Ok(self.serve_file(gid.clone(), file, progress));
                }
            }
            if Instant::now() >= deadline {
                return Err(match last_status.as_str() {
                    "waiting" => {
                        "Still waiting for torrent metadata — no peers answered yet. \
                         Leave it a moment and press Retry, or try a better-seeded magnet."
                            .to_string()
                    }
                    _ => {
                        "The torrent is taking too long to start streaming. \
                         Press Retry once more peers connect."
                            .to_string()
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// Latest progress for the active stream (for status/toasts).
    pub fn progress(&self) -> Option<TorrentProgress> {
        self.active.lock().as_ref().map(|a| a.progress.clone())
    }

    /// Refresh progress from aria2 (cheap; call from a worker thread).
    pub fn poll_progress(&self) {
        let gid = { self.active.lock().as_ref().map(|a| a.gid.clone()) };
        let Some(gid) = gid else { return };
        let guard = self.daemon.lock();
        let Some(d) = guard.as_ref() else { return };
        if let Ok(status) = rpc_call(
            d,
            "aria2.tellStatus",
            json!([gid, ["completedLength", "downloadSpeed", "numPeers", "totalLength"]]),
        ) {
            let p = progress_from(&status);
            if let Some(a) = self.active.lock().as_mut() {
                a.progress.download_speed_bps = p.download_speed_bps;
                a.progress.downloaded_bytes = p.downloaded_bytes;
                a.progress.total_bytes = p.total_bytes;
                a.progress.progress_pct = p.progress_pct;
                a.progress.peers = p.peers;
                a.progress.ready = true;
            }
        }
    }

    /// Stop serving the current file (download continues in aria2).
    pub fn stop_stream(&self) {
        self.stream_stop.store(true, Ordering::Relaxed);
        *self.active.lock() = None;
    }

    fn serve_file(&self, gid: String, file: TorrentFile, progress: TorrentProgress) -> String {
        let token = format!("{:016x}", random_u64());
        {
            let mut a = self.active.lock();
            *a = Some(ActiveStream {
                gid,
                file: file.clone(),
                token: token.clone(),
                progress,
                started: Instant::now(),
            });
        }
        self.stream_stop.store(false, Ordering::Relaxed);
        let stop = Arc::clone(&self.stream_stop);
        let path = file.path.clone();
        // Advertise the torrent's full length (not the sparse on-disk
        // size): mpv must see the complete file and buffer ahead of
        // the download frontier instead of treating it as truncated.
        let advertised_total = if file.length > 0 {
            file.length
        } else {
            std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
        };
        let listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(_) => return String::new(),
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        std::thread::Builder::new()
            .name("valor-torrent-http".into())
            .spawn(move || {
                let _ = listener.set_nonblocking(true);
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let p = path.clone();
                            std::thread::spawn(move || {
                                serve_range_client(stream, &p, advertised_total)
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(40));
                        }
                        Err(_) => break,
                    }
                }
            })
            .ok();
        format!("http://127.0.0.1:{port}/s/{token}")
    }
}

fn torrent_download_dir() -> PathBuf {
    if let Ok(x) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(x).join("valor").join("Valor").join("torrents");
    }
    if let Ok(x) = std::env::var("XDG_CACHE_HOME") {
        return PathBuf::from(x).join("valor").join("torrents");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".cache").join("valor").join("torrents");
    }
    std::env::temp_dir().join("valor-torrents")
}

fn random_u64() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e3779b97f4a7c15);
    // xorshift scramble — uniqueness is all we need (loopback-only tokens).
    let mut x = t ^ (std::process::id() as u64).wrapping_mul(0x2545F4914F6CDD1D);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

fn largest_video_file(status: &Value) -> Option<TorrentFile> {
    let files = status.get("files")?.as_array()?;
    let mut best: Option<TorrentFile> = None;
    for f in files {
        let path = f.get("path").and_then(|v| v.as_str()).unwrap_or("");
        if path.is_empty() {
            continue;
        }
        let ext = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !VIDEO_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let length = f
            .get("length")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let cand = TorrentFile {
            index: f.get("index").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            path: PathBuf::from(path),
            length,
        };
        if best.as_ref().map(|b| cand.length > b.length).unwrap_or(true) {
            best = Some(cand);
        }
    }
    best
}

/// The head of the file is streamable once the sparse file exists and
/// the first chunk of pieces has landed (aria2 preallocates sparsely
/// with file-allocation=none, so existence + size growth is the signal).
fn head_playable(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(m) => m.is_file() && m.len() > 256 * 1024,
        Err(_) => false,
    }
}

fn progress_from(status: &Value) -> TorrentProgress {
    let dl = status
        .get("downloaded_bytes")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            status
                .get("completedLength")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok())
        })
        .unwrap_or(0);
    let total = status
        .get("totalLength")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    TorrentProgress {
        download_speed_bps: status
            .get("downloadSpeed")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0),
        downloaded_bytes: dl,
        total_bytes: total,
        progress_pct: if total > 0 {
            (dl as f32 / total as f32 * 100.0).min(100.0)
        } else {
            0.0
        },
        peers: status
            .get("numPeers")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0),
        ready: true,
    }
}

fn rpc_call(daemon: &Aria2Daemon, method: &str, params: Value) -> Result<Value, String> {
    use std::io::{Read as _, Write as _};
    let mut stream = TcpStream::connect_timeout(
        &format!("127.0.0.1:{}", daemon.port).parse::<std::net::SocketAddr>().map_err(|e| e.to_string())?,
        Duration::from_secs(3),
    )
    .map_err(|e| format!("aria2 RPC connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    let mut params = params.as_array().cloned().unwrap_or_default();
    params.insert(0, Value::String(format!("token:{}", daemon.secret)));
    let body = json!({ "jsonrpc": "2.0", "id": "valor", "method": method, "params": params })
        .to_string();
    let req = format!(
        "POST /jsonrpc HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("aria2 RPC write failed: {e}"))?;
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("aria2 RPC malformed response")?;
    let resp: Value =
        serde_json::from_slice(&raw[header_end + 4..]).map_err(|e| format!("aria2 RPC bad JSON: {e}"))?;
    if let Some(err) = resp.get("error") {
        return Err(format!("aria2 RPC error: {err}"));
    }
    resp.get("result")
        .cloned()
        .ok_or_else(|| "aria2 RPC empty result".to_string())
}

/// Minimal HTTP range file server for the (still downloading) torrent file.
/// mpv seeks within the downloaded prefix; requests at/beyond the
/// frontier wait briefly for pieces instead of failing.
fn serve_range_client(mut stream: TcpStream, path: &Path, advertised_total: u64) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_nodelay(true);
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]).to_string();
    let first = req.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    if method == "OPTIONS" {
        let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, HEAD, OPTIONS\r\nAccess-Control-Allow-Headers: Range\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let range_hdr = req.lines().find_map(|l| {
        let low = l.to_ascii_lowercase();
        low.starts_with("range:")
            .then(|| l.split_once(':').map(|(_, v)| v.trim().to_string()))
            .flatten()
    });
    serve_file_bytes(&mut stream, path, method == "HEAD", range_hdr.as_deref(), advertised_total);
}

fn serve_file_bytes(stream: &mut TcpStream, path: &Path, head_only: bool, range_hdr: Option<&str>, advertised_total: u64) {
    let Ok(mut file) = std::fs::File::open(path) else {
        let _ = write_simple_http(stream, "404 Not Found", b"Not found");
        return;
    };
    // Full torrent length wins over the sparse on-disk size; reads at
    // the frontier wait for pieces (below) instead of EOF-ing.
    let disk_total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let total = advertised_total.max(disk_total);
    let mime = mime_for(path);
    let (status, start, end) = match range_hdr.and_then(|r| parse_range(&r, total)) {
        Some((s, e)) => ("206 Partial Content", s, e),
        None => ("200 OK", 0, total.saturating_sub(1)),
    };
    let len = if total == 0 { 0 } else { end - start + 1 };
    let mut hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Length: {len}\r\nConnection: close\r\n"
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
    // Stream until the requested range is delivered; if aria2 hasn't
    // written a chunk yet, read returns what exists and the next read
    // waits briefly (pieces land continuously while downloading).
    let mut remaining = len;
    let mut chunk = vec![0u8; 256 * 1024];
    let mut empty_retries = 0;
    while remaining > 0 {
        let want = (remaining as usize).min(chunk.len());
        match file.read(&mut chunk[..want]) {
            Ok(0) => {
                empty_retries += 1;
                if empty_retries > 120 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(120));
                // Re-check size: file may have been extended.
                if let Ok(m) = file.metadata() {
                    if m.len() == total && status == "200 OK" {
                        // whole-file request fully delivered below
                    }
                }
            }
            Ok(n) => {
                empty_retries = 0;
                if stream.write_all(&chunk[..n]).is_err() {
                    break;
                }
                remaining -= n as u64;
            }
            Err(_) => break,
        }
    }
}

fn write_simple_http(stream: &mut TcpStream, status: &str, body: &[u8]) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)
}

fn parse_range(hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = hdr.strip_prefix("bytes=")?.trim();
    let (a, b) = spec.split_once(',').map(|(first, _)| first).unwrap_or(spec).split_once('-')?;
    if a.is_empty() {
        let suffix: u64 = b.trim().parse().ok()?;
        Some((total.saturating_sub(suffix), total - 1))
    } else {
        let start: u64 = a.trim().parse().ok()?;
        let end: u64 = if b.trim().is_empty() {
            total - 1
        } else {
            b.trim().parse().ok()?
        };
        if start > end || start >= total {
            return None;
        }
        Some((start, end.min(total - 1)))
    }
}

fn mime_for(path: &Path) -> &'static str {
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
        Some("ts" | "m2ts" | "mts") => "video/mp2t",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// Classify a pasted/opened string before touching the network.
/// Pure and unit-testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaySourceKind {
    LocalFile,
    DirectStream,
    Magnet,
    HlsPlaylist,
}

pub fn classify_source(input: &str) -> PlaySourceKind {
    let s = input.trim();
    let low = s.to_ascii_lowercase();
    if low.starts_with("magnet:") {
        return PlaySourceKind::Magnet;
    }
    if low.starts_with("http://") || low.starts_with("https://") {
        let path_part = low.split('?').next().unwrap_or(&low);
        if path_part.ends_with(".m3u8") || path_part.contains(".m3u8/") {
            return PlaySourceKind::HlsPlaylist;
        }
        return PlaySourceKind::DirectStream;
    }
    PlaySourceKind::LocalFile
}

impl Default for TorrentStreamer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_sources() {
        assert_eq!(classify_source("magnet:?xt=urn:btih:abc"), PlaySourceKind::Magnet);
        assert_eq!(
            classify_source("MAGNET:?xt=urn:btih:abc"),
            PlaySourceKind::Magnet
        );
        assert_eq!(
            classify_source("https://cdn.example.com/movie.mkv?token=x"),
            PlaySourceKind::DirectStream
        );
        assert_eq!(
            classify_source("http://192.168.1.50:8096/Videos/abc/stream?static=true"),
            PlaySourceKind::DirectStream
        );
        assert_eq!(
            classify_source("https://x.test/hls/master.m3u8?tok=1"),
            PlaySourceKind::HlsPlaylist
        );
        assert_eq!(classify_source(r"C:\Movies\Heat.mkv"), PlaySourceKind::LocalFile);
        assert_eq!(classify_source("/home/u/movie.mp4"), PlaySourceKind::LocalFile);
    }

    #[test]
    fn ranges_parse() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=200-99999", 1000), Some((200, 999)));
        assert_eq!(parse_range("bytes=1000-", 1000), None);
    }

    #[test]
    fn picks_largest_video() {
        let status = json!({
            "files": [
                {"index":"1","path":"/dl/movie.srt","length":"100"},
                {"index":"2","path":"/dl/movie.mkv","length":"5000000000"},
                {"index":"3","path":"/dl/sample.mp4","length":"1000000"},
            ]
        });
        let f = largest_video_file(&status).unwrap();
        assert!(f.path.ends_with("movie.mkv"));
    }
}

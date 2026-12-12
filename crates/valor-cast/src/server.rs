
use crate::probe::find_binary;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReceiverControlState {
    pub media_url: String,
    pub subtitle_url: Option<String>,
    pub title: String,
    pub paused: bool,
    pub seek_seq: u64,
    pub seek_target_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub loop_enabled: bool,
    pub stopped: bool,
    pub reported_pos_secs: f64,
    pub reported_duration_secs: f64,
    pub reported_playing: bool,
    pub last_report_epoch: u64,
}

#[derive(Default)]
pub struct ServerSharedState {
    pub session_token: String,
    pub media_path: Option<PathBuf>,
    pub hls_dir: Option<PathBuf>,
    pub subtitle_source: Option<SubtitleServeSpec>,
    pub receiver: ReceiverControlState,
    /// Live transcode session (throttle frontier + segment-ready condvar).
    /// Set when an HLS encode is running; cleared on stop/disconnect.
    pub hls_session: Option<Arc<crate::transcode::HlsTranscodeSession>>,
}

#[derive(Debug, Clone)]
pub enum SubtitleServeSpec {
    External(PathBuf),
    Embedded { media_path: PathBuf, track_idx: usize },
}

pub struct LocalVideoServer {
    pub port: u16,
    pub state: Arc<RwLock<ServerSharedState>>,
    stop: Arc<AtomicBool>,
}

impl LocalVideoServer {
    pub fn start() -> Result<Self, String> {
        let listener = TcpListener::bind("0.0.0.0:0")
            .map_err(|e| format!("Failed binding LocalVideoServer: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed reading server port: {e}"))?
            .port();
        let _ = listener.set_nonblocking(true);

        let state = Arc::new(RwLock::new(ServerSharedState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let stop_clone = Arc::clone(&stop);

        std::thread::Builder::new()
            .name("valor-cast-http".into())
            .spawn(move || {
                while !stop_clone.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            let s = Arc::clone(&st_clone);
                            std::thread::spawn(move || handle_client(stream, s));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Failed spawning HTTP server thread: {e}"))?;

        Ok(Self { port, state, stop })
    }
}

impl Drop for LocalVideoServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn handle_client(mut stream: TcpStream, state: Arc<RwLock<ServerSharedState>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_nodelay(true);
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req_txt = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req_txt.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let full_target = parts.next().unwrap_or("/");
    let (path_only, query) = full_target.split_once('?').unwrap_or((full_target, ""));

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, HEAD, OPTIONS\r\nAccess-Control-Allow-Headers: Range, Content-Type, Accept, Origin, Accept-Encoding\r\nAccess-Control-Max-Age: 86400\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    let range_hdr = req_txt
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
        .and_then(|l| l.split_once(':').map(|(_, v)| v.trim().to_string()));
    let client_accepts_gzip = accepts_gzip(&req_txt);

    if path_only == "/file" {
        let media_path = state.read().media_path.clone();
        if let Some(p) = media_path {
            serve_file_range(&mut stream, &p, method == "HEAD", range_hdr.as_deref());
        } else {
            write_simple(&mut stream, "404 Not Found", "text/plain", b"No active media");
        }
        return;
    }

    if let Some(rest) = path_only.strip_prefix("/hls/") {
        let file_part = rest.split_once('/').map(|(_, f)| f).unwrap_or(rest);
        if file_part.contains("..") {
            write_simple(&mut stream, "403 Forbidden", "text/plain", b"Invalid path");
            return;
        }
        let hls_dir = state.read().hls_dir.clone();
        let hls_session = state.read().hls_session.clone();
        if let Some(dir) = hls_dir {
            let target = dir.join(file_part);
            // Cold transcode: first segment can lag well past 6s. Wait on the
            // session's segment-ready condvar (notified by the progress
            // reader) with a coarse filesystem re-check fallback — replaces
            // the old 80ms busy-poll that tied up a thread per request.
            let deadline = Instant::now() + Duration::from_secs(15);
            while !target.is_file() && Instant::now() < deadline {
                match &hls_session {
                    Some(sess) => {
                        if !sess.wait_for_next_segment(Duration::from_millis(500)) {
                            break;
                        }
                    }
                    None => {
                        std::thread::sleep(Duration::from_millis(80));
                    }
                }
            }
            if target.is_file() {
                if file_part.ends_with(".m3u8") {
                    if let Ok(bytes) = fs::read(&target) {
                        write_bytes_with_cache_gz(
                            &mut stream,
                            "200 OK",
                            "application/vnd.apple.mpegurl",
                            &bytes,
                            false,
                            client_accepts_gzip,
                        );
                        return;
                    }
                } else {
                    serve_file_range(&mut stream, &target, method == "HEAD", range_hdr.as_deref());
                    return;
                }
            }
        }
        write_simple(&mut stream, "404 Not Found", "text/plain", b"HLS asset unavailable");
        return;
    }

    if path_only == "/subtitle" {
        let fmt = query_param(query, "fmt").unwrap_or("vtt");
        let spec = state.read().subtitle_source.clone();
        if let Some(sub) = spec {
            if let Some(body) = load_subtitle_payload(&sub, fmt) {
                let mime = if fmt == "srt" {
                    "application/x-subrip; charset=utf-8"
                } else {
                    "text/vtt; charset=utf-8"
                };
                write_bytes_with_cache_gz(&mut stream, "200 OK", mime, body.as_bytes(), false, client_accepts_gzip);
                return;
            }
        }
        write_simple(&mut stream, "404 Not Found", "text/plain", b"No subtitle");
        return;
    }

    if path_only == "/receiver" || path_only == "/" {
        write_bytes_with_cache_gz(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            RECEIVER_HTML.as_bytes(),
            false,
            client_accepts_gzip,
        );
        return;
    }

    if path_only == "/receiver/status" {
        let json = serde_json::to_vec(&state.read().receiver).unwrap_or_else(|_| b"{}".to_vec());
        write_bytes_with_cache_gz(&mut stream, "200 OK", "application/json; charset=utf-8", &json, false, client_accepts_gzip);
        return;
    }

    if path_only == "/receiver/report" && method == "POST" {
        let body_bytes = req_txt
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.as_bytes())
            .unwrap_or(&[]);
        if let Ok(rep) = serde_json::from_slice::<ReceiverReport>(body_bytes) {
            let mut st = state.write();
            st.receiver.reported_pos_secs = rep.pos;
            st.receiver.reported_duration_secs = rep.dur;
            st.receiver.reported_playing = rep.playing;
            st.receiver.last_report_epoch = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
        }
        write_simple(&mut stream, "200 OK", "application/json", b"{\"ok\":true}");
        return;
    }

    write_simple(&mut stream, "404 Not Found", "text/plain", b"Not Found");
}

#[derive(Deserialize)]
struct ReceiverReport {
    pos: f64,
    dur: f64,
    playing: bool,
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("ts" | "m2ts") => "video/mp2t",
        Some("m4s") => "video/iso.segment",
        Some("m3u8") => "application/vnd.apple.mpegurl",
        _ => "application/octet-stream",
    }
}

fn serve_file_range(stream: &mut TcpStream, path: &Path, head_only: bool, range_hdr: Option<&str>) {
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

    let len = if total == 0 { 0 } else { end.saturating_sub(start) + 1 };
    // HLS segments are immutable once written (seg_NNNNN.* names); long-lived
    // caching is safe and saves re-downloads on replay/seek-back. Direct-play
    // files (/file) never match the seg_ name, so they stay uncached.
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let is_hls_segment = fname.contains("seg_");
    let cache_hdr = if is_hls_segment {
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
    let mut remaining = len;
    let mut buf = vec![0u8; 256 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        match file.read(&mut buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => {
                if stream.write_all(&buf[..n]).is_err() {
                    break;
                }
                remaining -= n as u64;
            }
            Err(_) => break,
        }
    }
}

pub(crate) fn parse_range(hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = hdr.strip_prefix("bytes=")?.trim();
    let (s_str, e_str) = spec.split_once('-')?;
    if s_str.is_empty() {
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

fn load_subtitle_payload(spec: &SubtitleServeSpec, target_fmt: &str) -> Option<String> {
    // Cache embedded extraction: previously EVERY /subtitle hit spawned
    // ffmpeg and re-extracted the whole track. Key = path + track + fmt.
    match spec {
        SubtitleServeSpec::Embedded { media_path, track_idx } => {
            static SUB_CACHE: OnceLock<parking_lot::Mutex<HashMap<(PathBuf, usize, bool), Arc<String>>>> =
                OnceLock::new();
            let want_srt = target_fmt == "srt";
            let key = (media_path.clone(), *track_idx, want_srt);
            let cache = SUB_CACHE.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
            if let Some(hit) = cache.lock().get(&key) {
                return Some((**hit).clone());
            }
            let raw = extract_embedded_srt(media_path, *track_idx)?;
            let body = if target_fmt == "srt" {
                raw.clone()
            } else if raw.trim_start().starts_with("WEBVTT") {
                raw.clone()
            } else {
                srt_to_webvtt(&raw)
            };
            let mut guard = cache.lock();
            if guard.len() > 16 {
                guard.clear();
            }
            guard.insert(key, Arc::new(body.clone()));
            Some(body)
        }
        SubtitleServeSpec::External(p) => {
            let raw = fs::read_to_string(p).ok()?;
            if target_fmt == "srt" {
                Some(raw)
            } else if raw.trim_start().starts_with("WEBVTT") {
                Some(raw)
            } else {
                Some(srt_to_webvtt(&raw))
            }
        }
    }
}

fn extract_embedded_srt(media_path: &Path, track_idx: usize) -> Option<String> {
    let ffmpeg = find_binary("ffmpeg")?;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(media_path)
        .args(["-map", &format!("0:s:{track_idx}"), "-f", "srt", "pipe:1"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn srt_to_webvtt(srt: &str) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for line in srt.replace('\r', "").lines() {
        if line.contains("-->") {
            out.push_str(&line.replace(',', "."));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn write_simple(stream: &mut TcpStream, status: &str, mime: &str, body: &[u8]) {
    write_bytes_with_cache(stream, status, mime, body, true);
}

/// Whether the client accepts gzip (Accept-Encoding contains gzip / *).
fn accepts_gzip(req_txt: &str) -> bool {
    req_txt.lines().any(|l| {
        let low = l.to_ascii_lowercase();
        if !low.starts_with("accept-encoding:") {
            return false;
        }
        low.split(',').any(|tok| {
            let tok = tok.trim().split(';').next().unwrap_or("").trim();
            tok == "gzip" || tok == "*"
        })
    })
}

fn is_compressible_type(mime: &str) -> bool {
    let ct = mime.to_ascii_lowercase();
    ct.starts_with("text/")
        || ct.contains("json")
        || ct.contains("mpegurl")
        || ct.contains("xml")
        || ct.contains("javascript")
        || ct.contains("vnd.apple.mpegurl")
}

/// Gzip when worthwhile (>= 256B, compressible type, actually smaller).
fn maybe_gzip(body: &[u8], mime: &str, accept_gzip: bool) -> (Vec<u8>, bool) {
    if accept_gzip && body.len() >= 256 && is_compressible_type(mime) {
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

fn write_bytes_with_cache(
    stream: &mut TcpStream,
    status: &str,
    mime: &str,
    body: &[u8],
    no_cache: bool,
) {
    write_bytes_with_cache_gz(stream, status, mime, body, no_cache, false);
}

fn write_bytes_with_cache_gz(
    stream: &mut TcpStream,
    status: &str,
    mime: &str,
    body: &[u8],
    no_cache: bool,
    accept_gzip: bool,
) {
    let (payload, gzipped) = maybe_gzip(body, mime, accept_gzip);
    // Playlists advance as encoding proceeds: short public cache.
    // Everything else here is live state (receiver/status): no-store.
    let cache = if mime.contains("mpegurl") {
        "Cache-Control: public, max-age=4\r\n"
    } else if no_cache {
        "Cache-Control: no-store\r\n"
    } else {
        "Cache-Control: no-store, no-cache\r\n"
    };
    let encoding = if gzipped { "Content-Encoding: gzip\r\n" } else { "" };
    let vary = if accept_gzip && is_compressible_type(mime) {
        "Vary: Accept-Encoding\r\n"
    } else {
        ""
    };
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\n{cache}{encoding}{vary}Access-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(&payload);
}

const RECEIVER_HTML: &str = r##"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Valor Cast Receiver</title>
<style>
  html, body { margin:0; height:100%; background:#0a0a0c; color:#f5f5f7; font-family:system-ui,sans-serif; overflow:hidden; }
  video { width:100%; height:100%; object-fit:contain; background:#000; }
  #hud { position:fixed; top:16px; left:20px; padding:8px 14px; border-radius:10px; background:rgba(20,20,24,0.78); font-size:14px; pointer-events:none; }
  #err { position:fixed; inset:auto 16px 16px 16px; padding:10px 14px; border-radius:10px; background:rgba(90,20,20,0.88); font-size:13px; display:none; }
</style>
</head>
<body>
<div id="hud">Valor Cast Receiver — waiting for media…</div>
<div id="err"></div>
<video id="vid" controls autoplay playsinline crossorigin="anonymous"></video>
<script src="https://cdn.jsdelivr.net/npm/hls.js@1.5.13/dist/hls.min.js"></script>
<script>
const v = document.getElementById('vid');
const hud = document.getElementById('hud');
const errBox = document.getElementById('err');
let curUrl = '', lastSeq = -1, hls = null, seekAt = 0, retryTimer = null;

function showErr(msg) {
  if (!msg) { errBox.style.display = 'none'; return; }
  errBox.textContent = msg;
  errBox.style.display = 'block';
}
function destroyHls() {
  if (hls) { try { hls.destroy(); } catch(_) {} hls = null; }
}
function isHls(u) { return /\.m3u8($|\?)/i.test(u || ''); }
function scheduleRetry(url) {
  // Transient network/transcode failures: retry with backoff instead of
  // leaving a dead player on the TV. Gives up after ~30s of attempts.
  if (retryTimer) return;
  let tries = 0;
  const attempt = () => {
    tries++;
    if (tries > 6 || curUrl !== url) { retryTimer = null; return; }
    const delay = Math.min(1000 * Math.pow(2, tries - 1), 8000);
    retryTimer = setTimeout(() => {
      retryTimer = null;
      if (curUrl !== url) return;
      loadMedia(url, seekAt, true);
      if (tries < 6) scheduleRetry(url);
    }, delay);
  };
  attempt();
}

function loadMedia(url, seekSecs, isRetry) {
  destroyHls();
  showErr('');
  seekAt = Number.isFinite(seekSecs) ? seekSecs : 0;
  if (isHls(url) && window.Hls && Hls.isSupported()) {
    // MSE path (Chrome/Firefox/Smart-TV browsers): HLS plays natively
    // through hls.js. Safari uses native HLS below.
    hls = new Hls({ enableWorker: true, lowLatencyMode: false, backBufferLength: 90, maxBufferLength: 30, liveSyncDurationCount: 3 });
    hls.on(Hls.Events.ERROR, (evt, data) => {
      if (!data || !data.fatal) return;
      if (data.type === Hls.ErrorTypes.NETWORK_ERROR) hls.startLoad();
      else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) hls.recoverMediaError();
      else scheduleRetry(url);
    });
    hls.loadSource(url);
    hls.attachMedia(v);
    v.addEventListener('loadedmetadata', function once() {
      if (seekAt > 1 && v.duration > seekAt) v.currentTime = seekAt;
      v.removeEventListener('loadedmetadata', once);
    });
  } else if (isHls(url) && v.canPlayType('application/vnd.apple.mpegurl')) {
    v.src = url; // Safari native HLS
    v.addEventListener('loadedmetadata', function once() {
      if (seekAt > 1 && v.duration > seekAt) v.currentTime = seekAt;
      v.removeEventListener('loadedmetadata', once);
    });
  } else {
    v.src = url; // progressive file (mp4/webm direct play)
    if (seekAt > 1) {
      const onMeta = () => { try { v.currentTime = seekAt; } catch(_) {} v.removeEventListener('loadedmetadata', onMeta); };
      v.addEventListener('loadedmetadata', onMeta);
    }
  }
  v.play().catch(()=>{});
}

v.addEventListener('error', () => {
  const msg = (v.error && v.error.message) || 'Media failed to load';
  showErr(msg + ' — retrying automatically…');
  if (curUrl) scheduleRetry(curUrl);
}, true);

async function poll() {
  try {
    const r = await fetch('/receiver/status');
    const st = await r.json();
    if (st.stopped) { destroyHls(); v.pause(); v.removeAttribute('src'); curUrl=''; hud.textContent='Cast stopped'; return; }
    if (st.media_url && st.media_url !== curUrl) {
      curUrl = st.media_url;
      hud.textContent = st.title || 'Valor Cast';
      loadMedia(curUrl, st.seek_target_secs || 0, false);
    }
    if (st.seek_seq !== lastSeq) {
      lastSeq = st.seek_seq;
      if (Number.isFinite(st.seek_target_secs) && Math.abs(v.currentTime - st.seek_target_secs) > 1.5) {
        v.currentTime = st.seek_target_secs;
      }
    }
    v.muted = !!st.muted;
    v.volume = Math.max(0, Math.min(1, (st.volume ?? 100) / 100));
    v.loop = !!st.loop_enabled;
    if (st.paused && !v.paused) v.pause();
    else if (!st.paused && v.paused && curUrl) v.play().catch(()=>{});
  } catch(_) {}
}
async function report() {
  try {
    await fetch('/receiver/report', {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({ pos: v.currentTime || 0, dur: v.duration || 0, playing: !v.paused })
    });
  } catch(_) {}
}
setInterval(poll, 1200);
setInterval(report, 2000);
poll();
</script>
</body>
</html>"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_ranges_and_converts_srt() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        let vtt = srt_to_webvtt("1\n00:00:01,500 --> 00:00:03,000\nHello\n");
        assert!(vtt.starts_with("WEBVTT"));
        assert!(vtt.contains("00:00:01.500 --> 00:00:03.000"));
    }
}

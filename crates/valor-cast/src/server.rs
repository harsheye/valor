
use crate::probe::find_binary;
use parking_lot::RwLock;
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

#[derive(Default)]
pub struct ServerSharedState {
    pub session_token: String,
    pub media_path: Option<PathBuf>,
    pub hls_dir: Option<PathBuf>,
    pub subtitle_source: Option<SubtitleServeSpec>,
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
        let listener = TcpListener::bind(if cfg!(test) { "127.0.0.1:0" } else { "0.0.0.0:0" })
            .map_err(|e| format!("Failed binding LocalVideoServer: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed reading server port: {e}"))?
            .port();

        let state = Arc::new(RwLock::new(ServerSharedState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let stop_clone = Arc::clone(&stop);

        std::thread::Builder::new()
            .name("valor-cast-http".into())
            .spawn(move || {
                valor_core::net::serve_tcp(listener, stop_clone, 6, move |stream| {
                    handle_client(stream, Arc::clone(&st_clone))
                });
            })
            .map_err(|e| format!("Failed spawning HTTP server thread: {e}"))?;

        Ok(Self { port, state, stop })
    }
}

impl Drop for LocalVideoServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(80));
    }
}

fn handle_client(mut stream: TcpStream, state: Arc<RwLock<ServerSharedState>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_nodelay(true);
    let mut buf = [0u8; 8192];
    // Receivers can split the request line and range headers across TCP writes.
    let mut n = 0usize;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if Instant::now() >= deadline || n == buf.len() { return; }
        let from = n.saturating_sub(3);
        match stream.read(&mut buf[n..]) {
            Ok(0) | Err(_) => return,
            Ok(count) => n += count,
        }
        if buf[from..n].windows(4).any(|part| part == b"\r\n\r\n") { break; }
    }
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

    if !matches!(method, "GET" | "HEAD") {
        write_simple(&mut stream, "405 Method Not Allowed", "text/plain", b"Method not allowed");
        return;
    }
    // Take the resource handles and check the session in the same lock scope.
    let access = {
        let current = state.read();
        let token = match path_only.strip_prefix("/hls/") {
            Some(rest) => rest.split_once('/').map(|(id, _)| id),
            None => query_param(query, "gen"),
        };
        (!current.session_token.is_empty() && token == Some(current.session_token.as_str())).then(|| (
            current.media_path.clone(), current.hls_dir.clone(), current.hls_session.clone(),
            current.subtitle_source.clone(),
        ))
    };
    let Some((media_path, hls_dir, hls_session, spec)) = access else {
        write_simple(&mut stream, "403 Forbidden", "text/plain", b"Session unavailable");
        return;
    };

    let range_hdr = req_txt
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
        .and_then(|l| l.split_once(':').map(|(_, v)| v.trim().to_string()));
    let client_accepts_gzip = accepts_gzip(&req_txt);

    if path_only == "/file" {
        if let Some(p) = media_path {
            serve_file_range(&mut stream, &p, method == "HEAD", range_hdr.as_deref());
        } else {
            write_simple(&mut stream, "404 Not Found", "text/plain", b"No active media");
        }
        return;
    }

    if let Some(rest) = path_only.strip_prefix("/hls/") {
        let file_part = rest.split_once('/').map(|(_, f)| f).unwrap_or(rest);
        if !["master.m3u8", "init.mp4"].contains(&file_part)
            && !(file_part.starts_with("seg_") && (file_part.ends_with(".ts") || file_part.ends_with(".m4s"))) {
            write_simple(&mut stream, "403 Forbidden", "text/plain", b"Invalid asset");
            return;
        }
        if file_part.contains(['/', '\\', ':']) || file_part.contains("..") {
            write_simple(&mut stream, "403 Forbidden", "text/plain", b"Invalid path");
            return;
        }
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
                        if !sess.is_alive() { break; }
                        sess.wait_for_next_segment(Duration::from_millis(250));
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

    write_simple(&mut stream, "404 Not Found", "text/plain", b"Not Found");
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
    let (start, end) = hdr.strip_prefix("bytes=")?.trim().split_once('-')?;
    resolve_byte_range(start, end, total)
}

pub(crate) fn resolve_byte_range(s_str: &str, e_str: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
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

fn subtitle_body(raw: String, target_fmt: &str) -> String {
    if target_fmt == "srt" || raw.trim_start().starts_with("WEBVTT") {
        raw
    } else {
        srt_to_webvtt(&raw)
    }
}

fn load_subtitle_payload(spec: &SubtitleServeSpec, target_fmt: &str) -> Option<String> {
    // Cache embedded extraction: previously EVERY /subtitle hit spawned
    // ffmpeg and re-extracted the whole track. Key = path + track + fmt.
    match spec {
        SubtitleServeSpec::Embedded { media_path, track_idx } => {
            type SubtitleCache = HashMap<(PathBuf, usize, bool), Arc<String>>;
            static SUB_CACHE: OnceLock<parking_lot::Mutex<SubtitleCache>> =
                OnceLock::new();
            let want_srt = target_fmt == "srt";
            let key = (media_path.clone(), *track_idx, want_srt);
            let cache = SUB_CACHE.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
            if let Some(hit) = cache.lock().get(&key) {
                return Some((**hit).clone());
            }
            let raw = extract_embedded_srt(media_path, *track_idx)?;
            let body = subtitle_body(raw, target_fmt);
            let mut guard = cache.lock();
            if guard.len() > 16 {
                guard.clear();
            }
            guard.insert(key, Arc::new(body.clone()));
            Some(body)
        }
        SubtitleServeSpec::External(p) => {
            let raw = fs::read_to_string(p).ok()?;
            Some(subtitle_body(raw, target_fmt))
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

fn accepts_gzip(req_txt: &str) -> bool {
    let values = req_txt.lines().take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("accept-encoding"))
        .map(|(_, value)| value)
        .collect::<Vec<_>>();
    crate::http_gzip::accepts_gzip(&values.join(","))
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
    // Playlists advance as encoding proceeds: short public cache.
    // Live playlists must not be cached.
    let cache = if mime.contains("mpegurl") {
        "Cache-Control: public, max-age=4\r\n"
    } else if no_cache {
        "Cache-Control: no-store\r\n"
    } else {
        "Cache-Control: no-store, no-cache\r\n"
    };
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\n{cache}Access-Control-Allow-Origin: *\r\n"
    );
    let _ = crate::http_gzip::write_response(stream, headers, mime, body, accept_gzip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlc_cast_session_limits_access() {
        use std::net::TcpListener;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("video.mp4");
        fs::write(&file, b"sample").unwrap();
        fs::write(dir.path().join("master.m3u8"), b"#EXTM3U").unwrap();
        let state = Arc::new(RwLock::new(ServerSharedState {
            session_token: "current".into(), media_path: Some(file), ..Default::default()
        }));
        let request = |target: &str| {
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut client = TcpStream::connect_timeout(&socket.local_addr().unwrap(), Duration::from_secs(2)).unwrap();
            client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            write!(client, "GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            handle_client(socket.accept().unwrap().0, state.clone());
            let mut result = String::new();
            client.read_to_string(&mut result).unwrap();
            result
        };
        assert!(request("/file").contains("403 Forbidden"));
        assert!(request("/file?gen=current").ends_with("sample"));
        *state.write() = ServerSharedState {
            session_token: "next".into(), hls_dir: Some(dir.path().into()), ..Default::default()
        };
        assert!(request("/file?gen=current").contains("403 Forbidden"));
        assert!(request("/file?gen=next").contains("404 Not Found"));
        assert!(request("/subtitle?gen=current").contains("403 Forbidden"));
        assert!(request("/hls/current/master.m3u8").contains("403 Forbidden"));
        assert!(request("/hls/next/video.mp4").contains("403 Forbidden"));
        assert!(request("/hls/next/master.m3u8").ends_with("#EXTM3U"));
    }

    #[test]
    fn gzip_first_coding_and_explicit_exclusion() {
        assert!(accepts_gzip("GET / HTTP/1.1\r\nAccept-Encoding: gzip, br\r\n\r\n"));
        assert!(!accepts_gzip("Accept-Encoding: *\r\nAccept-Encoding: gzip;q=0\r\n\r\n"));
    }

    #[test]
    fn parses_http_ranges_and_converts_srt() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=0-99,110-129", 1000), None);
        assert_eq!(parse_range("bytes=0-99", 0), None);
        assert_eq!(parse_range("bytes=200-100", 1000), None);
        assert_eq!(parse_range("bytes=10-99", 50), Some((10, 49)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        let srt = "1\n00:00:01,500 --> 00:00:03,000\nHello\n";
        assert_eq!(subtitle_body(srt.into(), "srt"), srt);
        let vtt = subtitle_body(srt.into(), "vtt");
        assert_eq!(subtitle_body(vtt.clone(), "vtt"), vtt);
        assert!(vtt.starts_with("WEBVTT"));
        assert!(vtt.contains("00:00:01.500 --> 00:00:03.000"));
    }
}

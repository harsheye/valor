//! Embedded pure-Rust BitTorrent streaming engine (powered by `librqbit`).
//!
//! Inspired by Webtor.io's `torrent-web-seeder` pipeline, `TorrentStreamer`:
//!   1. runs an embedded `librqbit::Session` on a dedicated Tokio worker runtime
//!      (no external `aria2c` dependency required on Windows/macOS/Linux),
//!   2. resolves `magnet:` links, local `.torrent` files, or `http(s)://.../*.torrent`
//!      URLs into a full multi-file [`TorrentCollection`] preserving folder structure,
//!      sidecar subtitles (`.srt`, `.ass`, `.ssa`, `.vtt`, `.sup`), and nested `.zip`
//!      archives ("magnet ZIPs"),
//!   3. serves any file over a loopback HTTP range proxy
//!      (`http://127.0.0.1:<port>/valor-torrent/<infohash>/<file_id>/<name>`)
//!      backed by `ManagedTorrent::stream(file_id)` (`AsyncRead + AsyncSeek`) with
//!      Tokio event-driven piece wakeups, 32 MiB lookahead, first/last piece warmup,
//!      and stable `ETag` headers so Valor's `remote_zip` reader can stream nested
//!      stored/block-deflate `.zip` archives straight out of a torrent without extraction,
//!   4. focuses swarm bandwidth on the active file(s) via `Session::update_only_files`
//!      and retains a bounded 90 s `reader-linger` window across reconnects/retries.

use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ManagedTorrent, Session, SessionOptions,
};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

const MAX_WAIT_SECS: u64 = 90;
const READER_LINGER: Duration = Duration::from_secs(90);
const MAX_LINGER_WINDOWS: usize = 512;

const VIDEO_EXTS: [&str; 13] = [
    "mkv", "mp4", "webm", "mov", "avi", "m4v", "ts", "mts", "m2ts", "wmv", "flv", "mpg", "mpeg",
];
const SUBTITLE_EXTS: [&str; 7] = ["srt", "ass", "ssa", "vtt", "sub", "idx", "sup"];
const ARCHIVE_EXTS: [&str; 1] = ["zip"];
const COMPRESSED_ARCHIVE_EXTS: [&str; 6] = ["rar", "7z", "tar", "gz", "xz", "bz2"];

/// Category of a file inside a multi-file torrent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentEntryKind {
    Video,
    Audio,
    Subtitle,
    ZipArchive,
    CompressedArchive,
    Other,
}

impl TorrentEntryKind {
    pub fn from_path(path: &str) -> Self {
        let ext = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if VIDEO_EXTS.contains(&ext.as_str()) {
            Self::Video
        } else if valor_core::path_utils::AUDIO_EXTENSIONS.contains(&ext.as_str()) {
            Self::Audio
        } else if SUBTITLE_EXTS.contains(&ext.as_str()) {
            Self::Subtitle
        } else if ARCHIVE_EXTS.contains(&ext.as_str()) {
            Self::ZipArchive
        } else if COMPRESSED_ARCHIVE_EXTS.contains(&ext.as_str()) {
            Self::CompressedArchive
        } else {
            Self::Other
        }
    }

    pub fn is_playable(self) -> bool {
        matches!(self, Self::Video | Self::Audio)
    }
}

/// One file inside a resolved torrent.
#[derive(Debug, Clone)]
pub struct TorrentEntry {
    pub file_id: usize,
    pub relative_path: String,
    pub file_name: String,
    pub length: u64,
    pub kind: TorrentEntryKind,
    pub stream_url: String,
    pub downloaded_bytes: u64,
}

impl TorrentEntry {
    pub fn parent_folder(&self) -> &str {
        match self.relative_path.rfind(['/', '\\']) {
            Some(i) => &self.relative_path[..i],
            None => "",
        }
    }
}

/// Resolved torrent metadata and loopback stream URLs for every file.
#[derive(Debug, Clone)]
pub struct TorrentCollection {
    pub info_hash: String,
    pub title: String,
    pub source: String,
    pub total_bytes: u64,
    pub entries: Vec<TorrentEntry>,
    pub subtitles: Vec<TorrentEntry>,
    pub archives: Vec<TorrentEntry>,
}

impl TorrentCollection {
    /// Returns videos when present, otherwise audio files (for album torrents).
    pub fn playable_entries(&self) -> Vec<&TorrentEntry> {
        let videos: Vec<&TorrentEntry> = self
            .entries
            .iter()
            .filter(|e| e.kind == TorrentEntryKind::Video)
            .collect();
        if !videos.is_empty() {
            return videos;
        }
        self.entries
            .iter()
            .filter(|e| e.kind == TorrentEntryKind::Audio)
            .collect()
    }

    /// True when the torrent has audio files and no video files.
    pub fn is_audio_only(&self) -> bool {
        let has_video = self
            .entries
            .iter()
            .any(|e| e.kind == TorrentEntryKind::Video);
        let has_audio = self
            .entries
            .iter()
            .any(|e| e.kind == TorrentEntryKind::Audio);
        !has_video && has_audio
    }

    /// Picks the best matching sidecar subtitle for a given media file
    /// (exact stem match first, then same `SxxExx` episode code).
    pub fn matching_subtitles(&self, media: &TorrentEntry) -> Vec<&TorrentEntry> {
        let stem = Path::new(&media.file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let ep = extract_episode_code(&media.file_name);
        let mut matched = Vec::new();
        for sub in &self.subtitles {
            let sub_stem = Path::new(&sub.file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let stem_match = !stem.is_empty()
                && (sub_stem == stem
                    || sub_stem.starts_with(&format!("{stem}."))
                    || sub_stem.starts_with(&format!("{stem}_")));
            let ep_match = ep.is_some() && extract_episode_code(&sub.file_name) == ep;
            if stem_match || ep_match {
                matched.push(sub);
            }
        }
        matched
    }

    /// Picks the largest playable video (or audio) file, used by the single-file shortcut.
    pub fn largest_playable(&self) -> Option<&TorrentEntry> {
        self.playable_entries()
            .into_iter()
            .max_by_key(|e| e.length)
    }

    /// Returns file IDs that should be prioritized when playing `media_file_id`:
    /// the media file itself plus any matched sidecar subtitles.
    pub fn focus_ids_for(&self, media_file_id: usize) -> Vec<usize> {
        let mut ids = vec![media_file_id];
        if let Some(media) = self.entries.iter().find(|e| e.file_id == media_file_id) {
            for sub in self.matching_subtitles(media) {
                if !ids.contains(&sub.file_id) {
                    ids.push(sub.file_id);
                }
            }
        }
        ids
    }
}

/// Live progress for the active torrent stream.
#[derive(Debug, Clone, Default)]
pub struct TorrentProgress {
    pub info_hash: String,
    pub fetched_bytes: Option<u64>,
    pub download_speed_bps: u64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub progress_pct: f32,
    pub peers: u32,
    pub ready: bool,
    pub status_text: String,
}

/// Tracks recently read byte offsets so flaky clients / seeks don't immediately
/// lose their read-ahead window (Webtor `reader-linger` pattern).
#[derive(Default)]
struct LingerTracker {
    windows: HashMap<(String, usize), (u64, Instant)>,
}

impl LingerTracker {
    fn record(&mut self, info_hash: &str, file_id: usize, pos: u64) {
        let now = Instant::now();
        self.windows.retain(|_, (_, at)| now.duration_since(*at) < READER_LINGER);
        if self.windows.len() >= MAX_LINGER_WINDOWS {
            if let Some(oldest) = self
                .windows
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
            {
                self.windows.remove(&oldest);
            }
        }
        self.windows
            .insert((info_hash.to_owned(), file_id), (pos, now));
    }

    #[cfg(test)]
    fn active_len(&self) -> usize {
        let now = Instant::now();
        self.windows
            .values()
            .filter(|(_, at)| now.duration_since(*at) < READER_LINGER)
            .count()
    }
}

struct ProxyState {
    handles: Mutex<HashMap<String, Arc<ManagedTorrent>>>,
    linger: Mutex<LingerTracker>,
    stop: AtomicBool,
}

struct Engine {
    runtime: Runtime,
    session: Arc<Session>,
    proxy_port: u16,
    proxy: Arc<ProxyState>,
    shutdown_tx: Mutex<Option<oneshot::Sender<()>>>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.proxy.stop.store(true, Ordering::Relaxed);
        if let Some(tx) = self.shutdown_tx.lock().take() {
            let _ = tx.send(());
        }
    }
}

/// Owns the embedded `librqbit` session and loopback HTTP range proxy.
/// Cheaply shared behind an `Arc<TorrentStreamer>`.
pub struct TorrentStreamer {
    engine: Mutex<Option<Arc<Engine>>>,
    active_hash: Mutex<Option<String>>,
    active_progress: Mutex<Option<TorrentProgress>>,
    download_dir: PathBuf,
}

impl TorrentStreamer {
    pub fn new() -> Self {
        Self {
            engine: Mutex::new(None),
            active_hash: Mutex::new(None),
            active_progress: Mutex::new(None),
            download_dir: torrent_download_dir(),
        }
    }

    /// Embedded pure-Rust BitTorrent is always available (no external `aria2c`).
    pub fn engine_available() -> bool {
        true
    }

    /// Kept for compatibility with callers checking the old helper name.
    pub fn aria2_available() -> bool {
        true
    }

    pub fn download_dir(&self) -> &Path {
        &self.download_dir
    }

    /// Builds the deterministic on-the-fly TAR export URL for an entire torrent
    /// or a folder prefix (`?prefix=...`), mirroring Webtor's `torrent-archiver`.
    pub fn archive_url_for(
        &self,
        info_hash: &str,
        name: &str,
        prefix: Option<&str>,
    ) -> Option<String> {
        let engine = self.engine.lock().clone()?;
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let base = format!(
            "http://127.0.0.1:{}/valor-torrent-archive/{info_hash}/{safe_name}.tar",
            engine.proxy_port
        );
        match prefix.filter(|p| !p.is_empty()) {
            Some(p) => Some(format!("{base}?prefix={}", url_encode_query(p))),
            None => Some(base),
        }
    }

    /// Evicts oldest cached torrent files on disk until total size is at or below
    /// `max_bytes` (no-op when `max_bytes == 0`). Returns bytes deleted.
    pub fn enforce_cache_limit(&self, max_bytes: u64) -> u64 {
        if max_bytes == 0 || !self.download_dir.exists() {
            return 0;
        }
        let mut files = Vec::new();
        collect_files(&self.download_dir, &mut files);
        let mut total: u64 = files.iter().map(|(_, len, _)| *len).sum();
        if total <= max_bytes {
            return 0;
        }
        files.sort_by_key(|(_, _, mtime)| *mtime);
        let mut freed = 0u64;
        for (path, len, _) in files {
            if total <= max_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
                freed += len;
            }
        }
        freed
    }

    /// Current disk usage of cached torrent data in bytes.
    pub fn cache_size_bytes(&self) -> u64 {
        dir_size(&self.download_dir)
    }

    /// Clears all downloaded torrent cache files and resets the active session.
    pub fn clear_cache(&self) -> Result<(), String> {
        self.stop_stream();
        *self.engine.lock() = None;
        if self.download_dir.exists() {
            std::fs::remove_dir_all(&self.download_dir)
                .map_err(|e| format!("Could not clear torrent cache: {e}"))?;
        }
        Ok(())
    }

    fn ensure_engine(&self) -> Result<Arc<Engine>, String> {
        if let Some(engine) = self.engine.lock().clone() {
            return Ok(engine);
        }
        let _ = std::fs::create_dir_all(&self.download_dir);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("valor-torrent-rt")
            .build()
            .map_err(|e| format!("Could not start torrent runtime: {e}"))?;

        let opts = SessionOptions {
            fastresume: false,
            persistence: None,
            disable_local_service_discovery: false,
            ..Default::default()
        };
        let dl_dir = self.download_dir.clone();
        let (session, listener, proxy_port) = runtime
            .block_on(async move {
                let session = Session::new_with_opts(dl_dir, opts)
                    .await
                    .map_err(|e| format!("Could not start BitTorrent engine: {e}"))?;
                let listener = TcpListener::bind("127.0.0.1:0")
                    .await
                    .map_err(|e| format!("Could not bind local torrent stream proxy: {e}"))?;
                let port = listener
                    .local_addr()
                    .map_err(|e| format!("Could not read proxy address: {e}"))?
                    .port();
                Ok::<_, String>((session, listener, port))
            })?;

        let proxy = Arc::new(ProxyState {
            handles: Mutex::new(HashMap::new()),
            linger: Mutex::new(LingerTracker::default()),
            stop: AtomicBool::new(false),
        });
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        let proxy_clone = Arc::clone(&proxy);
        runtime.spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let p = Arc::clone(&proxy_clone);
                        tokio::spawn(async move {
                            let _ = serve_client(stream, p).await;
                        });
                    }
                }
            }
        });

        let engine = Arc::new(Engine {
            runtime,
            session,
            proxy_port,
            proxy,
            shutdown_tx: Mutex::new(Some(shutdown_tx)),
        });
        let mut guard = self.engine.lock();
        if let Some(existing) = guard.as_ref() {
            return Ok(Arc::clone(existing));
        }
        *guard = Some(Arc::clone(&engine));
        tracing::info!("embedded librqbit engine up on 127.0.0.1:{proxy_port}");
        Ok(engine)
    }

    /// Resolves a `magnet:` link, local `.torrent` file path, or `http(s)://.../*.torrent`
    /// URL into a full multi-file [`TorrentCollection`] without blocking the UI thread.
    pub fn resolve_torrent(&self, source: &str) -> Result<TorrentCollection, String> {
        let trimmed = source.trim().trim_matches('"').trim();
        let kind = classify_source(trimmed);
        if !matches!(kind, PlaySourceKind::Magnet | PlaySourceKind::TorrentFile) {
            return Err("That doesn't look like a magnet link or .torrent file.".to_string());
        }

        let engine = self.ensure_engine()?;
        let display_hint = extract_magnet_display_name(trimmed)
            .or_else(|| {
                Path::new(trimmed)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(String::from)
            })
            .unwrap_or_else(|| "Torrent".to_string());

        *self.active_progress.lock() = Some(TorrentProgress {
            status_text: "Connecting to DHT & trackers…".to_string(),
            ..Default::default()
        });

        let session = Arc::clone(&engine.session);
        let source_owned = trimmed.to_string();
        let handle = engine.runtime.block_on(async move {
            let add_source = if kind == PlaySourceKind::TorrentFile
                && !source_owned.to_ascii_lowercase().starts_with("http")
            {
                AddTorrent::from_local_filename(&source_owned)
                    .map_err(|e| format!("Could not read .torrent file: {e}"))?
            } else {
                AddTorrent::from_url(&source_owned)
            };
            let opts = AddTorrentOptions {
                overwrite: true,
                paused: false,
                ..Default::default()
            };
            let added = tokio::time::timeout(
                Duration::from_secs(MAX_WAIT_SECS),
                session.add_torrent(add_source, Some(opts)),
            )
            .await
            .map_err(|_| {
                "Timed out waiting for torrent metadata — no peers answered yet. \
                 Try a better-seeded link or retry in a moment."
                    .to_string()
            })?
            .map_err(|e| format!("Could not add torrent: {e}"))?;

            let handle = match added {
                AddTorrentResponse::Added(_, h) | AddTorrentResponse::AlreadyManaged(_, h) => h,
                AddTorrentResponse::ListOnly(_) => {
                    return Err("Torrent returned metadata only.".to_string())
                }
            };

            tokio::time::timeout(
                Duration::from_secs(MAX_WAIT_SECS),
                handle.wait_until_initialized(),
            )
            .await
            .map_err(|_| {
                "Still waiting for torrent peers to respond. Press Retry in a moment."
                    .to_string()
            })?
            .map_err(|e| format!("Torrent initialization failed: {e}"))?;

            Ok::<_, String>(handle)
        })?;

        let info_hash = handle.info_hash().as_string();
        engine
            .proxy
            .handles
            .lock()
            .insert(info_hash.clone(), Arc::clone(&handle));
        *self.active_hash.lock() = Some(info_hash.clone());

        let stats = handle.stats();
        let file_progress = stats.file_progress.clone();
        let (title, entries) = handle
            .with_metadata(|meta| {
                let name = handle.name().unwrap_or_else(|| display_hint.clone());
                let mut entries = Vec::with_capacity(meta.file_infos.len());
                for (idx, fi) in meta.file_infos.iter().enumerate() {
                    let rel = fi
                        .relative_filename
                        .to_string_lossy()
                        .replace('\\', "/");
                    let file_name = fi
                        .relative_filename
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| rel.clone());
                    let kind = TorrentEntryKind::from_path(&rel);
                    let stream_url =
                        build_stream_url(engine.proxy_port, &info_hash, idx, &file_name);
                    entries.push(TorrentEntry {
                        file_id: idx,
                        relative_path: rel,
                        file_name,
                        length: fi.len,
                        kind,
                        stream_url,
                        downloaded_bytes: file_progress.get(idx).copied().unwrap_or(0),
                    });
                }
                entries.sort_by(|a, b| {
                    valor_core::path_utils::natural_cmp(&a.relative_path, &b.relative_path)
                });
                (name, entries)
            })
            .map_err(|e| format!("Could not read torrent file list: {e}"))?;

        let total_bytes = entries.iter().map(|e| e.length).sum();
        let subtitles = entries
            .iter()
            .filter(|e| e.kind == TorrentEntryKind::Subtitle)
            .cloned()
            .collect();
        let archives = entries
            .iter()
            .filter(|e| {
                matches!(
                    e.kind,
                    TorrentEntryKind::ZipArchive | TorrentEntryKind::CompressedArchive
                )
            })
            .cloned()
            .collect();

        let collection = TorrentCollection {
            info_hash,
            title,
            source: trimmed.to_string(),
            total_bytes,
            entries,
            subtitles,
            archives,
        };
        self.poll_progress();
        Ok(collection)
    }

    /// Single-file convenience wrapper: resolves a magnet/torrent and immediately
    /// focuses & returns the stream URL for the largest playable media file.
    pub fn stream_magnet(&self, magnet: &str) -> Result<String, String> {
        let collection = self.resolve_torrent(magnet)?;
        let chosen = collection
            .largest_playable()
            .ok_or_else(|| "No playable video or audio files found in this torrent.".to_string())?;
        let focus_ids = collection.focus_ids_for(chosen.file_id);
        let _ = self.focus_files(&collection.info_hash, &focus_ids);
        Ok(chosen.stream_url.clone())
    }

    /// Focuses swarm bandwidth on a specific set of file indices (plus sidecar subtitles).
    pub fn focus_files(&self, info_hash: &str, file_ids: &[usize]) -> Result<(), String> {
        let engine = self.engine.lock().clone().ok_or("Torrent engine is not running.")?;
        let handle = engine
            .proxy
            .handles
            .lock()
            .get(info_hash)
            .cloned()
            .ok_or("Torrent is no longer loaded.")?;
        let set: HashSet<usize> = file_ids.iter().copied().collect();
        *self.active_hash.lock() = Some(info_hash.to_owned());
        engine
            .runtime
            .block_on(engine.session.update_only_files(&handle, &set))
            .map_err(|e| format!("Could not update active torrent files: {e}"))
    }

    /// Builds the loopback range proxy URL for an already-loaded torrent file.
    pub fn stream_url_for(&self, info_hash: &str, file_id: usize, name: &str) -> Option<String> {
        let engine = self.engine.lock().clone()?;
        Some(build_stream_url(engine.proxy_port, info_hash, file_id, name))
    }

    /// Latest aggregate progress for the active torrent (for opening HUD / stats).
    pub fn progress(&self) -> Option<TorrentProgress> {
        self.active_progress.lock().clone()
    }

    /// Refreshes aggregate progress from `librqbit` (cheap; call from a worker thread).
    pub fn poll_progress(&self) {
        let Some(hash) = self.active_hash.lock().clone() else {
            return;
        };
        if let Some((p, _)) = self.collection_progress(&hash) {
            *self.active_progress.lock() = Some(p);
        }
    }

    /// Returns aggregate stats and per-file downloaded byte counts for `info_hash`.
    pub fn collection_progress(&self, info_hash: &str) -> Option<(TorrentProgress, Vec<u64>)> {
        let engine = self.engine.lock().clone()?;
        let handle = engine.proxy.handles.lock().get(info_hash).cloned()?;
        let stats = handle.stats();
        let (speed_bps, peers) = match &stats.live {
            Some(live) => (
                live.download_speed.as_bytes(),
                live.snapshot.peer_stats.live,
            ),
            None => (0, 0),
        };
        let total = stats.total_bytes;
        let dl = stats.progress_bytes;
        let pct = if total > 0 {
            (dl as f32 / total as f32 * 100.0).min(100.0)
        } else {
            0.0
        };
        let status_text = if stats.finished {
            "Complete".to_string()
        } else if peers == 0 {
            "Finding peers…".to_string()
        } else if speed_bps > 0 {
            format!(
                "{:.1}% · {:.1} MB/s · {} {}",
                pct,
                speed_bps as f64 / 1_048_576.0,
                peers,
                if peers == 1 { "peer" } else { "peers" }
            )
        } else {
            format!(
                "{:.1}% · {} {}",
                pct,
                peers,
                if peers == 1 { "peer" } else { "peers" }
            )
        };
        Some((
            TorrentProgress {
                info_hash: info_hash.to_owned(),
                fetched_bytes: stats.live.as_ref().map(|live| live.snapshot.fetched_bytes),
                download_speed_bps: speed_bps,
                downloaded_bytes: dl,
                total_bytes: total,
                progress_pct: pct,
                peers,
                ready: true,
                status_text,
            },
            stats.file_progress,
        ))
    }

    /// Stops tracking the active stream HUD (the engine stays warm for fast switching).
    pub fn stop_stream(&self) {
        *self.active_hash.lock() = None;
        *self.active_progress.lock() = None;
    }
}

fn build_stream_url(port: u16, info_hash: &str, file_id: usize, name: &str) -> String {
    let safe_name: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("stream")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("http://127.0.0.1:{port}/valor-torrent/{info_hash}/{file_id}/{safe_name}")
}

/// Parses `/valor-torrent-archive/<infohash>/<name>.tar[?prefix=...]`.
pub fn parse_archive_route(route: &str) -> Option<(String, String, Option<String>)> {
    let (path, query) = route
        .split_once('?')
        .map_or((route, ""), |(p, q)| (p, q));
    let rest = path.strip_prefix("/valor-torrent-archive/")?;
    let mut parts = rest.splitn(2, '/');
    let hash = parts.next()?.to_owned();
    if hash.is_empty() {
        return None;
    }
    let name = parts.next().unwrap_or("torrent.tar").to_owned();
    let prefix = query.split('&').find_map(|pair| {
        let val = pair.strip_prefix("prefix=")?;
        let decoded = percent_decode(val.replace('+', " ").as_bytes());
        (!decoded.is_empty()).then_some(decoded)
    });
    Some((hash, name, prefix))
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Deterministic POSIX `ustar` header for one entry inside an on-the-fly TAR stream.
fn build_ustar_header(rel_path: &str, size: u64) -> [u8; 512] {
    let mut h = [0u8; 512];
    let clean = rel_path.trim_start_matches('/').replace('\\', "/");
    let bytes = clean.as_bytes();
    let name_len = bytes.len().min(100);
    h[..name_len].copy_from_slice(&bytes[..name_len]);
    // mode, uid, gid
    h[100..107].copy_from_slice(b"0000644");
    h[108..115].copy_from_slice(b"0000000");
    h[116..123].copy_from_slice(b"0000000");
    // size in octal (11 digits + NUL)
    let size_oct = format!("{size:011o}");
    h[124..135].copy_from_slice(size_oct.as_bytes());
    // mtime
    h[136..147].copy_from_slice(b"00000000000");
    // checksum placeholder (8 spaces)
    h[148..156].copy_from_slice(b"        ");
    // typeflag = regular file
    h[156] = b'0';
    // magic + version
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    // compute checksum
    let sum: u32 = h.iter().map(|&b| b as u32).sum();
    let cksum = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(cksum.as_bytes());
    h
}

fn tar_total_size(files: &[(usize, String, u64)]) -> u64 {
    let body: u64 = files
        .iter()
        .map(|(_, _, len)| {
            let pad = (512 - (len % 512)) % 512;
            512 + len + pad
        })
        .sum();
    body + 1024 // two 512-byte EOF zero blocks
}

async fn serve_tar_archive(
    mut socket: TcpStream,
    method: &str,
    route: &str,
    range_hdr: Option<&str>,
    proxy: Arc<ProxyState>,
) -> std::io::Result<()> {
    let Some((info_hash, archive_name, prefix)) = parse_archive_route(route) else {
        return write_http_error(&mut socket, "404 Not Found", "Invalid archive route").await;
    };
    let Some(handle) = proxy.handles.lock().get(&info_hash).cloned() else {
        return write_http_error(&mut socket, "404 Not Found", "Torrent not loaded").await;
    };
    let files: Vec<(usize, String, u64)> = handle
        .with_metadata(|meta| {
            let mut list: Vec<(usize, String, u64)> = meta
                .file_infos
                .iter()
                .enumerate()
                .filter_map(|(idx, fi)| {
                    let rel = fi.relative_filename.to_string_lossy().replace('\\', "/");
                    if let Some(ref p) = prefix {
                        if !rel.starts_with(p.as_str()) {
                            return None;
                        }
                    }
                    Some((idx, rel, fi.len))
                })
                .collect();
            list.sort_by(|a, b| valor_core::path_utils::natural_cmp(&a.1, &b.1));
            list
        })
        .unwrap_or_default();
    if files.is_empty() {
        return write_http_error(&mut socket, "404 Not Found", "No matching files in torrent").await;
    }

    let total = tar_total_size(&files);
    let (status, start, end) = match range_hdr {
        Some(hdr) => match parse_range(hdr, total) {
            Some((s, e)) => ("206 Partial Content", s, e),
            None => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                return socket.write_all(resp.as_bytes()).await;
            }
        },
        None => ("200 OK", 0, total.saturating_sub(1)),
    };
    let len = end - start + 1;
    let mut hdr = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: application/x-tar\r\n\
         Content-Disposition: attachment; filename=\"{archive_name}\"\r\n\
         Accept-Ranges: bytes\r\n\
         ETag: \"{info_hash}-tar\"\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Cache-Control: no-store\r\n\
         Content-Length: {len}\r\n\
         Connection: close\r\n"
    );
    if status.starts_with("206") {
        hdr.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    hdr.push_str("\r\n");
    socket.write_all(hdr.as_bytes()).await?;
    if method == "HEAD" || len == 0 {
        return Ok(());
    }

    let mut cursor = 0u64;
    let zeros = [0u8; 512];
    let mut buf = vec![0u8; 256 * 1024];

    for (file_id, rel, file_len) in files {
        if cursor > end || proxy.stop.load(Ordering::Relaxed) {
            break;
        }
        // 1) Header slice
        let tar_hdr = build_ustar_header(&rel, file_len);
        write_range_slice(&mut socket, &tar_hdr, cursor, start, end).await?;
        cursor += 512;

        // 2) File data slice
        let file_end = cursor + file_len;
        if file_end > start && cursor <= end && file_len > 0 {
            let local_start = start.saturating_sub(cursor);
            let local_end = (end + 1).min(file_end) - cursor;
            let mut stream = Arc::clone(&handle)
                .stream(file_id)
                .await
                .map_err(std::io::Error::other)?;
            if local_start > 0 {
                stream.seek(SeekFrom::Start(local_start)).await?;
            }
            let mut rem = local_end - local_start;
            while rem > 0 && !proxy.stop.load(Ordering::Relaxed) {
                let want = (rem as usize).min(buf.len());
                let n = stream.read(&mut buf[..want]).await?;
                if n == 0 {
                    break;
                }
                socket.write_all(&buf[..n]).await?;
                rem -= n as u64;
            }
        }
        cursor = file_end;

        // 3) 512-byte padding slice
        let pad = ((512 - (file_len % 512)) % 512) as usize;
        if pad > 0 {
            write_range_slice(&mut socket, &zeros[..pad], cursor, start, end).await?;
            cursor += pad as u64;
        }
    }
    // 4) EOF two zero blocks (1024 bytes)
    for _ in 0..2 {
        if cursor <= end {
            write_range_slice(&mut socket, &zeros, cursor, start, end).await?;
            cursor += 512;
        }
    }
    Ok(())
}

async fn write_range_slice(
    socket: &mut TcpStream,
    data: &[u8],
    cursor: u64,
    start: u64,
    end: u64,
) -> std::io::Result<()> {
    let seg_end = cursor + data.len() as u64;
    if seg_end <= start || cursor > end {
        return Ok(());
    }
    let a = start.saturating_sub(cursor) as usize;
    let b = ((end + 1).min(seg_end) - cursor) as usize;
    socket.write_all(&data[a..b]).await
}

fn collect_files(path: &Path, out: &mut Vec<(PathBuf, u64, std::time::SystemTime)>) {
    let Ok(read) = std::fs::read_dir(path) else {
        return;
    };
    for entry in read.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else if let Ok(meta) = entry.metadata() {
            let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            out.push((p, meta.len(), mtime));
        }
    }
}

/// Recover an entry from a live loopback URL or a persisted port-zero placeholder.
pub fn parse_stream_url(url: &str) -> Option<(String, usize, String)> {
    let rest = url.strip_prefix("http://127.0.0.1:")?;
    let (port, _) = rest.split_once('/')?;
    port.parse::<u16>().ok()?;
    parse_proxy_route(&rest[port.len()..])
}

/// Parses `/valor-torrent/<infohash>/<file_id>/<optional-name>`.
pub fn parse_proxy_route(route: &str) -> Option<(String, usize, String)> {
    let path = route.split('?').next().unwrap_or(route);
    let rest = path.strip_prefix("/valor-torrent/")?;
    let mut parts = rest.splitn(3, '/');
    let hash = parts.next()?.to_owned();
    if hash.is_empty() {
        return None;
    }
    let file_id = parts.next()?.parse::<usize>().ok()?;
    let name = parts.next().unwrap_or("stream").to_owned();
    Some((hash, file_id, name))
}

async fn serve_client(mut socket: TcpStream, proxy: Arc<ProxyState>) -> std::io::Result<()> {
    let _ = socket.set_nodelay(true);
    let mut req_buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = tokio::time::timeout(Duration::from_secs(10), socket.read(&mut tmp))
            .await
            .map_err(|_| std::io::ErrorKind::TimedOut)??;
        if n == 0 {
            return Ok(());
        }
        req_buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = req_buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if req_buf.len() > 16384 {
            return Ok(());
        }
    };

    let header_text = String::from_utf8_lossy(&req_buf[..header_end]).to_string();
    let first_line = header_text.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let route = parts.next().unwrap_or("/");

    if method == "OPTIONS" {
        socket
            .write_all(
                b"HTTP/1.1 204 No Content\r\n\
                  Access-Control-Allow-Origin: *\r\n\
                  Access-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\
                  Access-Control-Allow-Headers: Range, If-Match\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await?;
        return Ok(());
    }
    if method != "GET" && method != "HEAD" {
        return write_http_error(&mut socket, "405 Method Not Allowed", "Method not allowed").await;
    }

    if route.starts_with("/valor-torrent-archive/") {
        let mut range_hdr: Option<&str> = None;
        for line in header_text.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("range") {
                    range_hdr = Some(v.trim());
                }
            }
        }
        return serve_tar_archive(socket, method, route, range_hdr, proxy).await;
    }

    let Some((info_hash, file_id, file_name)) = parse_proxy_route(route) else {
        return write_http_error(&mut socket, "404 Not Found", "Invalid torrent stream route").await;
    };
    let handle = proxy.handles.lock().get(&info_hash).cloned();
    let Some(handle) = handle else {
        return write_http_error(&mut socket, "404 Not Found", "Torrent not loaded").await;
    };

    let file_info = handle
        .with_metadata(|meta| meta.file_infos.get(file_id).cloned())
        .ok()
        .flatten();
    let Some(file_info) = file_info else {
        return write_http_error(&mut socket, "404 Not Found", "File not found in torrent").await;
    };
    let total = file_info.len;

    let etag = format!("\"{info_hash}-{file_id}\"");
    let mut range_hdr: Option<&str> = None;
    let mut if_match: Option<&str> = None;
    for line in header_text.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("range") {
                range_hdr = Some(val);
            } else if key.eq_ignore_ascii_case("if-match") {
                if_match = Some(val);
            }
        }
    }
    if let Some(m) = if_match {
        if m != "*" && m != etag {
            return write_http_error(&mut socket, "412 Precondition Failed", "ETag mismatch").await;
        }
    }

    let (status, start, end) = match range_hdr {
        Some(hdr) => match parse_range(hdr, total) {
            Some((s, e)) => ("206 Partial Content", s, e),
            None => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                return socket.write_all(resp.as_bytes()).await;
            }
        },
        None => ("200 OK", 0, total.saturating_sub(1)),
    };
    let len = if total == 0 { 0 } else { end - start + 1 };
    let mime = mime_for(Path::new(&file_name));

    let mut hdr = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {mime}\r\n\
         Accept-Ranges: bytes\r\n\
         ETag: {etag}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Cache-Control: no-store\r\n\
         Content-Length: {len}\r\n\
         Connection: close\r\n"
    );
    if status.starts_with("206") {
        hdr.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    hdr.push_str("\r\n");
    socket.write_all(hdr.as_bytes()).await?;
    if method == "HEAD" || len == 0 {
        return Ok(());
    }

    let mut stream = handle
        .stream(file_id)
        .await
        .map_err(std::io::Error::other)?;
    if start > 0 {
        stream.seek(SeekFrom::Start(start)).await?;
    }
    proxy.linger.lock().record(&info_hash, file_id, start);

    let mut remaining = len;
    let mut pos = start;
    let mut buf = vec![0u8; 256 * 1024];
    while remaining > 0 && !proxy.stop.load(Ordering::Relaxed) {
        let want = (remaining as usize).min(buf.len());
        let n = stream.read(&mut buf[..want]).await?;
        if n == 0 {
            break;
        }
        socket.write_all(&buf[..n]).await?;
        remaining -= n as u64;
        pos += n as u64;
        // Periodically refresh reader-linger window every ~2 MiB.
        if (pos - start) % (2 * 1024 * 1024) < n as u64 {
            proxy.linger.lock().record(&info_hash, file_id, pos);
        }
    }
    Ok(())
}

async fn write_http_error(socket: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(hdr.as_bytes()).await
}

fn dir_size(path: &Path) -> u64 {
    let Ok(read) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in read.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(meta) = entry.metadata() {
            total += meta.len();
        }
    }
    total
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

/// Extracts `dn=` display name from a magnet URI if present.
pub fn extract_magnet_display_name(magnet: &str) -> Option<String> {
    let trimmed = magnet.trim();
    if !trimmed.to_ascii_lowercase().starts_with("magnet:") {
        return None;
    }
    let query = trimmed.split_once('?')?.1;
    for part in query.split('&') {
        if let Some(val) = part.strip_prefix("dn=").or_else(|| part.strip_prefix("DN=")) {
            let decoded = percent_decode(val.replace('+', " ").as_bytes());
            let clean = decoded.trim();
            if !clean.is_empty() {
                return Some(clean.to_owned());
            }
        }
    }
    None
}

fn percent_decode(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex_str, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_episode_code(name: &str) -> Option<(u32, u32)> {
    let b = name.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if !matches!(c, b's' | b'S') {
            continue;
        }
        let tail = &name[i + 1..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !matches!(tail.as_bytes().get(digits), Some(b'e' | b'E')) {
            continue;
        }
        let rest = &tail[digits + 1..];
        let end = rest.bytes().take_while(u8::is_ascii_digit).count();
        if end == 0 {
            continue;
        }
        if let (Ok(s), Ok(e)) = (tail[..digits].parse(), rest[..end].parse()) {
            return Some((s, e));
        }
    }
    None
}

fn parse_range(hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = hdr.strip_prefix("bytes=")?.trim();
    let (a, b) = spec
        .split_once(',')
        .map(|(first, _)| first)
        .unwrap_or(spec)
        .split_once('-')?;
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
    if let Some(m) = valor_core::path_utils::audio_mime(path) {
        return m;
    }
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
        Some("zip") => "application/zip",
        Some("srt") => "application/x-subrip",
        Some("vtt") => "text/vtt",
        Some("ass" | "ssa") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Classify a pasted/opened string before touching the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaySourceKind {
    LocalFile,
    TorrentFile,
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
        let path_part = low.split(['?', '#']).next().unwrap_or(&low);
        if path_part.ends_with(".m3u8") || path_part.contains(".m3u8/") {
            return PlaySourceKind::HlsPlaylist;
        }
        if path_part.ends_with(".torrent") {
            return PlaySourceKind::TorrentFile;
        }
        return PlaySourceKind::DirectStream;
    }
    if low.ends_with(".torrent") {
        return PlaySourceKind::TorrentFile;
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
            classify_source("MAGNET:?xt=urn:btmh:1220abc"),
            PlaySourceKind::Magnet
        );
        assert_eq!(
            classify_source("https://example.com/season1.torrent?token=1"),
            PlaySourceKind::TorrentFile
        );
        assert_eq!(
            classify_source("/Users/me/Downloads/movie.torrent"),
            PlaySourceKind::TorrentFile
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
    fn stream_identity_survives_port_changes() {
        for port in [0, 49152] {
            let url = build_stream_url(port, "deadbeef", 7, "Show/episode 8.mkv");
            assert_eq!(parse_stream_url(&url), Some(("deadbeef".into(), 7, "episode_8.mkv".into())));
        }
        assert!(parse_stream_url("http://remote:90/valor-torrent/hash/3/file").is_none());
        assert!(parse_stream_url("http://127.0.0.1:90/valor-zip/hash/3/file").is_none());
    }

    #[test]
    fn proxy_route_parses() {
        assert_eq!(
            parse_proxy_route("/valor-torrent/deadbeef/3/Ep04.mkv"),
            Some(("deadbeef".into(), 3, "Ep04.mkv".into()))
        );
        assert_eq!(
            parse_proxy_route("/valor-torrent/abc/0/Season1.zip?foo=1"),
            Some(("abc".into(), 0, "Season1.zip".into()))
        );
        assert_eq!(parse_proxy_route("/valor-zip/abc/0/a.mkv"), None);
    }

    #[test]
    fn collection_matches_subtitles_and_archives() {
        let ep1 = TorrentEntry {
            file_id: 0,
            relative_path: "Show/Show.S01E01.mkv".into(),
            file_name: "Show.S01E01.mkv".into(),
            length: 1_000,
            kind: TorrentEntryKind::Video,
            stream_url: "u0".into(),
            downloaded_bytes: 0,
        };
        let sub1 = TorrentEntry {
            file_id: 1,
            relative_path: "Show/Subs/Show.S01E01.en.srt".into(),
            file_name: "Show.S01E01.en.srt".into(),
            length: 50,
            kind: TorrentEntryKind::Subtitle,
            stream_url: "u1".into(),
            downloaded_bytes: 0,
        };
        let sub2 = TorrentEntry {
            file_id: 2,
            relative_path: "Show/Subs/Show.S01E02.srt".into(),
            file_name: "Show.S01E02.srt".into(),
            length: 50,
            kind: TorrentEntryKind::Subtitle,
            stream_url: "u2".into(),
            downloaded_bytes: 0,
        };
        let zip = TorrentEntry {
            file_id: 3,
            relative_path: "Extras/Extras.zip".into(),
            file_name: "Extras.zip".into(),
            length: 500,
            kind: TorrentEntryKind::ZipArchive,
            stream_url: "u3".into(),
            downloaded_bytes: 0,
        };
        let col = TorrentCollection {
            info_hash: "abc".into(),
            title: "Show".into(),
            source: "magnet:?xt=urn:btih:abc".into(),
            total_bytes: 1_600,
            entries: vec![ep1.clone(), sub1.clone(), sub2.clone(), zip.clone()],
            subtitles: vec![sub1, sub2],
            archives: vec![zip],
        };
        assert!(!col.is_audio_only());
        assert_eq!(col.playable_entries().len(), 1);
        assert_eq!(col.matching_subtitles(&ep1).len(), 1);
        assert_eq!(col.focus_ids_for(0), vec![0, 1]);
        assert_eq!(col.archives.len(), 1);
    }

    #[test]
    fn linger_tracker_records_and_bounds() {
        let mut tracker = LingerTracker::default();
        tracker.record("hash", 0, 1024);
        tracker.record("hash", 1, 2048);
        assert_eq!(tracker.active_len(), 2);
    }

    #[test]
    fn magnet_display_name_decodes() {
        assert_eq!(
            extract_magnet_display_name(
                "magnet:?xt=urn:btih:abc&dn=Sintel+2010%204K.mkv"
            ),
            Some("Sintel 2010 4K.mkv".into())
        );
    }

    #[test]
    fn tar_archive_route_and_header_are_deterministic() {
        assert_eq!(
            parse_archive_route("/valor-torrent-archive/deadbeef/Show.tar?prefix=Season%201/"),
            Some(("deadbeef".into(), "Show.tar".into(), Some("Season 1/".into())))
        );
        let h = build_ustar_header("Season 1/Ep1.mkv", 1024);
        assert_eq!(&h[257..263], b"ustar\0");
        assert_eq!(h[156], b'0');
        assert_eq!(
            tar_total_size(&[(0, "a.mkv".into(), 10), (1, "b.mkv".into(), 512)]),
            (512 + 10 + 502) + (512 + 512) + 1024
        );
        assert_eq!(TorrentEntryKind::from_path("pack.rar"), TorrentEntryKind::CompressedArchive);
        assert_eq!(TorrentEntryKind::from_path("pack.7z"), TorrentEntryKind::CompressedArchive);
    }
}

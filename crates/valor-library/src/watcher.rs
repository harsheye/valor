use crate::parser::parse_media_filename;
use crate::scanner::{is_media_file, passes_size_floor};
use chrono::Utc;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use tracing::{error, info};
use valor_core::db::Database;
use valor_core::fingerprint::compute_fingerprint;
use valor_core::models::{MediaItem, ScannedFileRecord};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatcherProgressEvent {
    FileDiscovered(PathBuf),
    FileStabilizing {
        path: PathBuf,
        current_size: u64,
        elapsed_millis: u64,
    },
    FileIngested(PathBuf),
    FileRelinked {
        old_path: PathBuf,
        new_path: PathBuf,
        fingerprint: String,
    },
    FileRemoved(PathBuf),
    Ignored(PathBuf, String),
}

#[derive(Debug, Clone)]
pub struct FolderWatchConfig {
    pub path: PathBuf,
    pub folder_type: String,
    pub ignore_globs: Vec<String>,
    pub debounce_stability_millis: u64,
}

impl Default for FolderWatchConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            folder_type: "Other".into(),
            ignore_globs: vec![
                "*.tmp".into(),
                "*.part".into(),
                "*.crdownload".into(),
                "*.!ut".into(),
                "*.aria2".into(),
                "*.~*".into(),
                "*.nfo".into(),
                "*.txt".into(),
                "*.sample.*".into(),
            ],
            debounce_stability_millis: 1000,
        }
    }
}

pub struct ActiveWatcher {
    _watcher: RecommendedWatcher,
    pub rx: Receiver<notify::Result<Event>>,
    pub config: FolderWatchConfig,
    pub pending_writes: HashMap<PathBuf, (u64, Instant)>,
}

impl ActiveWatcher {
    pub fn new(config: FolderWatchConfig) -> Result<Self, notify::Error> {
        let (tx, rx) = channel();
        let mut watcher = RecommendedWatcher::new(
            move |res| {
                let _ = tx.send(res);
            },
            Config::default().with_poll_interval(Duration::from_millis(500)),
        )?;

        if config.path.exists() {
            watcher.watch(&config.path, RecursiveMode::Recursive)?;
        }

        Ok(Self {
            _watcher: watcher,
            rx,
            config,
            pending_writes: HashMap::new(),
        })
    }

    pub fn is_ignored(&self, path: &Path) -> Option<String> {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        for glob in &self.config.ignore_globs {
            if glob.starts_with("*.") && name.ends_with(&glob[1..]) {
                return Some(glob.clone());
            }
            if glob.ends_with(".*") && name.starts_with(&glob[..glob.len() - 1]) {
                return Some(glob.clone());
            }
            if glob.starts_with('*') && glob.ends_with('*') {
                let inner = &glob[1..glob.len() - 1];
                if name.contains(inner) {
                    return Some(glob.clone());
                }
            }
        }
        None
    }

    pub fn tick<F>(&mut self, db: &Database, mut on_event: F)
    where
        F: FnMut(WatcherProgressEvent),
    {
        while let Ok(res) = self.rx.try_recv() {
            if let Ok(event) = res {
                for path in event.paths {
                    if let Some(glob) = self.is_ignored(&path) {
                        on_event(WatcherProgressEvent::Ignored(path.clone(), glob));
                        continue;
                    }

                    match event.kind {
                        EventKind::Create(_) | EventKind::Modify(_) => {
                            if path.is_file() && is_media_file(&path) {
                                if let Ok(meta) = fs::metadata(&path) {
                                    let size = meta.len();
                                    use std::collections::hash_map::Entry;
                                    if let Entry::Vacant(e) =
                                        self.pending_writes.entry(path.clone())
                                    {
                                        on_event(WatcherProgressEvent::FileDiscovered(path));
                                        e.insert((size, Instant::now()));
                                    }
                                }
                            }
                        }
                        EventKind::Remove(_) => {
                            self.pending_writes.remove(&path);
                            let path_str = path.to_string_lossy().to_string();
                            if let Err(error) = db.mark_file_missing(&path_str) {
                                error!(%error, "Could not mark missing file");
                                continue;
                            }
                            on_event(WatcherProgressEvent::FileRemoved(path));
                        }
                        _ => {}
                    }
                }
            }
        }

        let mut ready_to_ingest = Vec::new();
        let mut still_pending = HashMap::new();
        let required_stability = Duration::from_millis(self.config.debounce_stability_millis);

        for (path, (last_size, first_seen)) in self.pending_writes.drain() {
            if let Ok(meta) = fs::metadata(&path) {
                let current_size = meta.len();
                if current_size != last_size {
                    on_event(WatcherProgressEvent::FileStabilizing {
                        path: path.clone(),
                        current_size,
                        elapsed_millis: first_seen.elapsed().as_millis() as u64,
                    });
                    still_pending.insert(path, (current_size, Instant::now()));
                } else if first_seen.elapsed() >= required_stability {
                    ready_to_ingest.push((path, current_size));
                } else {
                    still_pending.insert(path, (last_size, first_seen));
                }
            }
        }
        self.pending_writes = still_pending;

        for (path, size_bytes) in ready_to_ingest {
            // Same 5 MiB floor as the scanner: samples/clips dropped
            // by watchers never re-enter the library.
            if !passes_size_floor(std::path::Path::new(&path), size_bytes) {
                continue;
            }
            match db.is_path_excluded(&path) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => {
                    error!(%error, "Could not check media exclusions");
                    continue;
                }
            }
            let path_str = path.to_string_lossy().to_string();
            let fingerprint = match compute_fingerprint(&path) {
                Ok(fp) => fp,
                Err(e) => {
                    error!("Fingerprint error for {:?}: {:?}", path, e);
                    continue;
                }
            };

            if let Ok(Some(existing_item)) = db.find_item_by_fingerprint(&fingerprint) {
                if existing_item.file_path != path_str {
                    info!(
                        "Relinking moved/renamed media: '{}' -> '{}'",
                        existing_item.file_path, path_str
                    );
                    let old_path = PathBuf::from(&existing_item.file_path);
                    if let Err(error) = db.relink_file_path(&existing_item.file_path, &path_str, &fingerprint) {
                        error!(%error, "Could not relink media file");
                        continue;
                    }

                    on_event(WatcherProgressEvent::FileRelinked {
                        old_path,
                        new_path: path,
                        fingerprint,
                    });
                    continue;
                }
            }

            let parsed = parse_media_filename(&path_str);
            let now = Utc::now();
            let path_hash = blake3::hash(path_str.as_bytes()).to_hex();

            let mut item = MediaItem {
                peer_metadata: None,
                id: format!("item_{}", path_hash),
                fingerprint: fingerprint.clone(),
                file_path: path_str.clone(),
                title: parsed.title.clone(),
                duration: 0.0,
                size_bytes,
                width: Some(1920),
                height: Some(1080),
                is_hdr: false,
                video_codec: parsed.video_codec,
                audio_codec: parsed.audio_codec,
                series_id: parsed.episode.map(|_| parsed.title),
                season_number: parsed.season,
                episode_number: parsed.episode,
                is_missing: false,
                created_at: now,
                updated_at: now,
            };

            crate::scanner::apply_music_fields(&mut item);
            let record = ScannedFileRecord {
                id: format!("file_{}", path_hash),
                path: path_str,
                size_bytes,
                mtime_secs: now.timestamp(),
                fingerprint,
                legacy_fingerprint: None,
                item,
            };

            if let Err(error) = db.batch_upsert_scanned_files(&[record]) {
                error!(%error, "Could not save discovered media file");
                continue;
            }
            on_event(WatcherProgressEvent::FileIngested(path));
        }
    }
}

/// Coalesce filesystem changes into requests for the regular incremental
/// scanner. It owns exclusions, metadata, deduplication and audio detection.
pub struct RootWatch {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    wake: std::sync::mpsc::SyncSender<()>,
}

impl Drop for RootWatch {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

impl RootWatch {
    pub fn start(root: PathBuf, changed: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        use std::sync::{atomic::{AtomicBool, Ordering}, mpsc::sync_channel, Arc};
        let stop = Arc::new(AtomicBool::new(false));
        let (wake, rx) = sync_channel(1);
        let handle = Self { stop: stop.clone(), wake: wake.clone() };
        std::thread::Builder::new().name("valor-folder-watch".into()).spawn(move || {
            let mut initial = true;
            while !stop.load(Ordering::Acquire) {
                let tx = wake.clone();
                let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
                    let relevant = match event {
                        Err(_) => true,
                        Ok(e) if e.need_rescan() => true,
                        Ok(e) if matches!(e.kind, EventKind::Access(_)) => false,
                        Ok(e) => e.paths.iter().any(|p| is_media_file(p) || p.is_dir()
                            || matches!(e.kind, EventKind::Remove(notify::event::RemoveKind::Folder))),
                    };
                    if relevant {
                        let _ = tx.try_send(());
                    }
                }).and_then(|mut watcher| {
                    watcher.watch(&root, RecursiveMode::Recursive)?;
                    Ok(watcher)
                });
                // Register before asking for the first scan so a file arriving
                // during enumeration always schedules a follow-up pass.
                if initial || root.is_dir() {
                    changed();
                    initial = false;
                }
                if watcher.is_err() {
                    // Unmounted drive or a filesystem without native events.
                    let _ = rx.recv_timeout(Duration::from_secs(30));
                    continue;
                }
                while !stop.load(Ordering::Acquire) {
                    if rx.recv_timeout(Duration::from_secs(30)).is_err() {
                        if !root.is_dir() {
                            changed();
                            break;
                        }
                        continue;
                    }
                    while !stop.load(Ordering::Acquire)
                        && rx.recv_timeout(Duration::from_millis(1200)).is_ok() {}
                    if stop.load(Ordering::Acquire) { return; }
                    changed();
                    if !root.is_dir() { break; }
                }
            }
        })?;
        Ok(handle)
    }
}

#[test]
fn watched_root_picks_up_nested_audio_and_renamed_video() {
    use crate::scanner::{scan_directory, MIN_MEDIA_SIZE_BYTES};
    use std::sync::{atomic::AtomicBool, Arc};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let db = Database::in_memory().unwrap();
    let (tx, rx) = channel();
    let _watch = RootWatch::start(root.clone(), move || { let _ = tx.send(()); }).unwrap();
    let scan = || {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        scan_directory(&root, &db, Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)), |_| {}).unwrap();
        db.get_all_items().unwrap()
    };
    assert!(scan().is_empty());
    let sub = root.join("Season 1");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("Song.mp3"), b"test audio").unwrap();
    assert_eq!(scan().len(), 1);
    let part = sub.join("incoming.part");
    fs::File::create(&part).unwrap().set_len(MIN_MEDIA_SIZE_BYTES + 1).unwrap();
    fs::rename(part, sub.join("Vigilante.S01E02.mkv")).unwrap();
    let items = scan();
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|i| i.episode_number == Some(2)));
}

use super::{PlaybackState, ValorShellApp};
use std::{io, path::PathBuf, sync::mpsc};
use valor_core::settings::MediaOpenSettings;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

pub(super) fn index_roots<'a, W>(
    enabled: bool,
    roots: &'a [PathBuf],
    watches: &mut HashMap<PathBuf, W>,
    pending: &mut HashSet<PathBuf>,
    scanning: &HashMap<PathBuf, Arc<AtomicBool>>,
) -> &'a [PathBuf] {
    if enabled { return roots; }
    if !watches.is_empty() || !pending.is_empty() {
        tracing::debug!(watchers = watches.len(), scans = scanning.len(), "Stopping library indexing");
    }
    watches.clear();
    pending.clear();
    for cancel in scanning.values() {
        cancel.store(true, Ordering::Relaxed);
    }
    &[]
}

#[test]
fn vlc_library_disables_indexing_without_forgetting_roots() {
    let roots = vec![PathBuf::from("Movies")];
    let mut watches = HashMap::from([(roots[0].clone(), ())]);
    let mut pending = HashSet::from([roots[0].clone()]);
    let cancel = Arc::new(AtomicBool::new(false));
    let scanning = HashMap::from([(roots[0].clone(), cancel.clone())]);
    assert_eq!(index_roots(true, &roots, &mut watches, &mut pending, &scanning), roots);
    assert!(!cancel.load(Ordering::Relaxed) && watches.len() == 1 && pending.len() == 1);
    assert!(index_roots(false, &roots, &mut watches, &mut pending, &scanning).is_empty());
    assert!(cancel.load(Ordering::Relaxed) && watches.is_empty() && pending.is_empty());
    assert_eq!(index_roots(true, &roots, &mut watches, &mut pending, &scanning), roots);
    assert!(cancel.load(Ordering::Relaxed));
}

pub(super) struct Pending {
    token: u64,
    result: mpsc::Receiver<io::Result<Vec<PathBuf>>>,
}

fn collect(root: PathBuf, options: MediaOpenSettings) -> io::Result<Vec<PathBuf>> {
    let mut folders = vec![root];
    let mut files = Vec::new();
    let mut remaining = 100_000usize;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            remaining = remaining.checked_sub(1).ok_or_else(|| io::Error::other("folder limit"))?;
            let entry = entry?;
            if !options.show_hidden && entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() && !options.current_only {
                folders.push(entry.path());
            } else if kind.is_file() {
                let path = entry.path();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "webm" | "m4v" | "ts" | "mts" |
                    "m2ts" | "avi" | "wmv" | "flv") || valor_core::path_utils::AUDIO_EXTENSIONS.contains(&ext.as_str()) {
                    files.push(path);
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

impl ValorShellApp {
    pub(super) fn append_music(&self) -> bool {
        let settings = &self.state.settings;
        settings.skin_id == "vlc" && settings.vlc_open.enqueue && self.music.has_queue()
    }

    pub(super) fn append_selection(&self) -> bool {
        let settings = &self.state.settings;
        if settings.skin_id != "vlc" || !settings.vlc_open.enqueue { return false; }
        let snapshot = self.player.snapshot();
        let snap = snapshot.read();
        !snap.queue.is_empty() && !matches!(snap.state, PlaybackState::Idle | PlaybackState::Error)
    }

    pub(super) fn begin_folder_open(&mut self, dir: PathBuf, ctx: egui::Context) {
        if self.folder_open.is_some() {
            self.player_error = Some("A folder is already being opened".into());
            return;
        }
        let options = self.state.settings.vlc_open;
        let token = self.player.snapshot().read().token;
        let (tx, result) = mpsc::channel();
        tracing::debug!(token, recursive = !options.current_only, "Opening media folder");
        match std::thread::Builder::new().name("valor-open-folder".into()).spawn(move || {
            let _ = tx.send(collect(dir, options));
            ctx.request_repaint();
        }) {
            Ok(_) => self.folder_open = Some(Pending { token, result }),
            Err(error) => {
                tracing::warn!(token, cause = ?error.kind(), "Folder worker unavailable");
                self.player_error = Some("Could not start folder scan".into());
            }
        }
    }

    pub(super) fn poll_folder_open(&mut self) {
        let Some(pending) = &self.folder_open else { return };
        let token = pending.token;
        let result = match pending.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(io::ErrorKind::BrokenPipe.into()),
            Ok(result) => result,
        };
        self.folder_open = None;
        if token != self.player.snapshot().read().token { return; }
        match result {
            Ok(files) if files.is_empty() => self.player_ui.playback_notice = Some((
                "No playable files in folder".into(),
                std::time::Instant::now() + std::time::Duration::from_secs(3),
            )),
            Ok(mut files) => {
                tracing::debug!(token, count = files.len(), "Media folder ready");
                if self.append_selection() {
                    self.open_media_paths(files);
                } else {
                    self.music.separate(&mut files, self.append_music());
                    if !files.is_empty() { self.open_explicit_queue(files); }
                }
            }
            Err(error) => {
                tracing::warn!(token, cause = ?error.kind(), "Media folder scan failed");
                self.player_error = Some(if error.kind() == io::ErrorKind::Other {
                    "Folder too large. Select a smaller folder or choose Current folder only."
                } else { "Could not read media folder. Check folder permissions." }.into());
            }
        }
    }
}

#[test]
fn vlc_folder_open_choices() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for name in ["nested", ".private"] { std::fs::create_dir(root.join(name)).unwrap(); }
    for name in ["nested/b.MKV", ".private/a.mp4", ".song.flac", "a.mp4", "notes.txt"] {
        std::fs::write(root.join(name), []).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(root, root.join("loop")).unwrap();
    let mut settings: valor_core::settings::Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(collect(root.into(), settings.vlc_open).unwrap(), [root.join("a.mp4"), root.join("nested/b.MKV")]);
    assert!(settings.vlc_open.use_library);
    settings.vlc_open = MediaOpenSettings { use_library: false, current_only: true, show_hidden: true, enqueue: true, ..Default::default() };
    let saved = serde_json::to_string(&settings).unwrap();
    let restored: valor_core::settings::Settings = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored.vlc_open, settings.vlc_open);
    assert_eq!(collect(root.into(), restored.vlc_open).unwrap(), [root.join(".song.flac"), root.join("a.mp4")]);
    settings.vlc_open.current_only = false;
    assert_eq!(collect(root.into(), settings.vlc_open).unwrap().len(), 4);
    assert!(collect(root.join("absent"), settings.vlc_open).is_err());
}

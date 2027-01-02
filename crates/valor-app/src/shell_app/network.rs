pub(super) mod selector;
mod direct;
mod handoff_dialog;
mod picker;

fn formatted_size(size: u64) -> String {
    if size < 1_000_000 {
        format!("{:.1} KB", size as f64 / 1e3)
    } else if size < 1_000_000_000 {
        format!("{:.1} MB", size as f64 / 1e6)
    } else {
        format!("{:.2} GB", size as f64 / 1e9)
    }
}
use super::*;
use valor_ui::netflix_library::details::{Archive, ArchiveAction};
use valor_player::remote_zip::{self, DirectMedia, InspectedSource, Source, Stream};
type BackgroundCheck = (String, Arc<String>, mpsc::Receiver<Result<Source, &'static str>>);
type ProbeResult = (usize, Result<(u32, u32), &'static str>);
enum NetOutcome {
    DirectPreview(DirectMedia),
    List(remote_zip::Collection),
    Play(Stream),
}
impl From<Source> for NetOutcome {
    fn from(value: Source) -> Self {
        match value {
            Source::Direct(u) => Self::DirectPreview(DirectMedia::from_cache(u)),
            Source::List(c) => Self::List(c),
            Source::Play(s) => Self::Play(s),
        }
    }
}
type Outcome = Result<NetOutcome, &'static str>;
const LINK_STATS_KV: &str = "link_stats_v1";
const ZIP_ARCHIVE_CACHE_KV: &str = "network_zip_archive_cache_v1";
const DIRECT_CATALOG_KV: &str = "direct_library_v1";

fn save_zip_collection(
    db: &valor_core::db::Database,
    retention_minutes: i32,
    input: &str,
    col: &remote_zip::Collection,
) {
    if retention_minutes <= 0 {
        return;
    }
    let mut map: HashMap<String, remote_zip::CachedCollection> = match db.get_kv(ZIP_ARCHIVE_CACHE_KV) {
        Ok(Some(json)) => serde_json::from_str(&json).unwrap_or_default(),
        Ok(None) => HashMap::new(),
        Err(error) => {
            tracing::warn!(%error, "Could not read ZIP cache");
            return;
        }
    };
    let now = chrono::Utc::now().timestamp();
    map.retain(|_, v| remote_zip::is_cached_fresh(v, retention_minutes, now));
    let mut next = col.to_cached(now);
    if let Some(previous) = map.get(input) {
        for (new, old) in next.archives.iter_mut().zip(&previous.archives) {
            if new.url == old.url && new.len == old.len && new.tag == old.tag
                && new.entries == old.entries
            {
                for (&offset, &start) in &old.starts {
                    new.starts.entry(offset).or_insert(start);
                }
            }
        }
    }
    map.insert(input.to_owned(), next);
    if let Ok(json) = serde_json::to_string(&map) {
        if let Err(error) = db.set_kv(ZIP_ARCHIVE_CACHE_KV, &json) {
            tracing::warn!(%error, "Could not persist network data");
        }
    }
}

fn checkpoint_zip(
    db: &valor_core::db::Database,
    input: &str,
    stream: &Stream,
) {
    let Ok(Some(json)) = db.get_kv(ZIP_ARCHIVE_CACHE_KV) else { return };
    let Ok(mut map) = serde_json::from_str::<HashMap<String, remote_zip::CachedCollection>>(&json) else { return };
    let Some(col) = map.get_mut(input) else { return };
    if stream.checkpoint_index(col, chrono::Utc::now().timestamp()) {
        if let Ok(next) = serde_json::to_string(&map) {
            if let Err(error) = db.set_kv(ZIP_ARCHIVE_CACHE_KV, &next) {
                tracing::warn!(%error, "Could not persist ZIP resume index");
            }
        }
    }
}

impl Network {
    pub(super) fn checkpoint_zip_for(&self, db: &valor_core::db::Database, path: &std::path::Path, fingerprint: &str) {
        let Some(stream) = &self.stream else { return };
        if !stream.urls.iter().any(|url| Some(url.as_str()) == path.to_str()) { return; }
        if let Some(input) = self.saved.get(fingerprint) {
            checkpoint_zip(db, input, stream);
        }
    }
}

fn load_zip_collection(
    db: &valor_core::db::Database,
    retention_minutes: i32,
    input: &str,
) -> Option<remote_zip::Collection> {
    if retention_minutes <= 0 {
        return None;
    }
    let json = db.get_kv(ZIP_ARCHIVE_CACHE_KV).ok().flatten()?;
    let map: HashMap<String, remote_zip::CachedCollection> = serde_json::from_str(&json).ok()?;
    let cached = map.get(input)?;
    if !remote_zip::is_cached_fresh(cached, retention_minutes, chrono::Utc::now().timestamp()) {
        return None;
    }
    remote_zip::Collection::from_cached(cached.clone()).ok()
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct SavedLinkStat {
    pub(super) url: String,
    pub(super) canonical_key: String,
    pub(super) fingerprint: String,
    pub(super) display_title: String,
    pub(super) quality: String,
    pub(super) height: u32,
    pub(super) size_bytes: u64,
    pub(super) is_hdr: bool,
    pub(super) codec: Option<String>,
    pub(super) speed_kbps: u32,
    pub(super) latency_ms: u32,
    pub(super) last_ok: bool,
    pub(super) last_played_unix: i64,
    #[serde(default)]
    pub(super) added_unix: i64,
}

enum PickerIntent {
    Library,
    Inspect,
    PlayDirect(DirectMedia),
}

struct SourcePicker {
    view: picker::View,
    intent: PickerIntent,
    canonical_key: String,
    title: String,
    resume_secs: f64,
    audio_only: bool,
    options: Vec<valor_ui::media_stats::MediaSourceOption>,
    probe_rx: Option<mpsc::Receiver<ProbeResult>>,
}

struct BrowserHandoff {
    filename: Option<String>,
    tmdb_id: Option<u64>,
    title: Option<String>,
    media_type: Option<String>,
}

#[derive(Default)]
pub(super) struct Network {
    refresh_target: Option<(u64, PathBuf)>,
    browser_handoff: Option<BrowserHandoff>,
    incoming: std::collections::VecDeque<(String, BrowserHandoff)>,
    enqueue_handoff: bool,
    selected_queue_entries: Vec<usize>,
    pub(super) queue_picker: Option<queue_sources::QueuePicker>,
    pending_paths: std::collections::VecDeque<PathBuf>,
    // Each queued archive owns its loopback server until playback releases it.
    queued_archives: Vec<Stream>,
    request_id: u64,
    lookup_title: String,
    lookup: Option<mpsc::Receiver<valor_ui::shell_state::TmdbSeriesInfo>>,
    details: Option<valor_ui::shell_state::TmdbSeriesInfo>,
    stop: remote_zip::PreviewCancel,
    events: Option<mpsc::Receiver<(u64, remote_zip::PreviewEvent)>>,
    repaint: Option<egui::Context>,
    size: Option<u64>,
    next_markers: Option<NextMarkers>,
    preview_stream: Option<(usize, mpsc::Receiver<Option<Stream>>, Option<Stream>)>,
    pending: Option<mpsc::Receiver<Outcome>>,
    archive_hint: Option<mpsc::Receiver<()>>,
    loading_zip: bool,
    zip_preview: Option<selector::ZipPreview>,
    pub(super) archive: Option<Archive>,
    pub(super) detail_action: Option<ShellAction>,
    pending_since: Option<std::time::Instant>,
    result: Option<Outcome>,
    pub(super) stream: Option<Stream>,
    pub(super) stream_idle_since: Option<std::time::Instant>,
    input: String,
    remember: bool,
    entries: Vec<remote_zip::Entry>,
    pub(super) saved: HashMap<String, Arc<String>>,
    remembered: std::collections::HashSet<String>,
    opening: bool,
    resume: Option<(String, f64)>,
    bg_check: Option<BackgroundCheck>,
    source_picker: Option<SourcePicker>,
    picked_link: bool,
    selector_ui: selector::SelectorUiState,
    pub(super) link_stats: HashMap<String, SavedLinkStat>,
    last_stat_saved_at: Option<std::time::Instant>,
}
struct NextMarkers {
    url: String,
    providers: (bool, bool, bool),
    duration: f64,
    bookmarks: Vec<valor_core::models::Bookmark>,
    pending: Option<mpsc::Receiver<BookmarkSyncResult>>,
}

impl ValorShellApp {
    pub(super) fn zip_opening(&mut self, snapshot: &valor_player::PlayerSnapshot) -> remote_zip::Opening {
        let settings = &self.state.settings;
        let mut plan = remote_zip::Opening::default();
        if !settings.auto_next || snapshot.shuffle || snapshot.repeat == valor_player::queue::RepeatMode::One
            || snapshot.duration_secs <= 1. || snapshot.position_secs <= 0.
            || !snapshot.path.as_deref().and_then(|p| p.to_str()).is_some_and(|url| url.contains("/valor-zip/"))
        { return plan; }
        let Some(entry) = snapshot.queue.get(snapshot.queue_index + 1) else { return plan };
        plan.duration = entry.duration_secs.unwrap_or_default() as f64;
        if snapshot.duration_secs - snapshot.position_secs > 120.
            && !(settings.auto_skip_outro && self.player_ui.bookmarks.iter().any(|b|
                matches!(b.category.as_str(), "credits" | "outro")
                && b.start_secs - snapshot.position_secs <= 120.
                && b.end_secs.unwrap_or(snapshot.duration_secs) >= snapshot.duration_secs - 0.5))
        { return plan; }
        let Some(url) = entry.path.to_str() else { return plan };
        let providers = (settings.introdb_enabled, settings.theintrodb_enabled, settings.auto_skip_intro);
        if self.network.next_markers.as_ref().is_none_or(|m| m.url != url || m.providers != providers) {
            let Some(row) = self.state.all_remote_items.iter()
                .find(|r| r.server_kind == "network-zip" && r.stream_url == url) else { return plan };
            let fp = row.fingerprint.clone();
            let mut bookmarks = self.db.get_bookmarks(&fp).unwrap_or_default();
            bookmarks.retain(|b| (!b.id.starts_with("tidb-") || providers.1)
                && (!b.id.starts_with("introdb-") || providers.0));
            let duration = row.duration_secs.max(plan.duration);
            self.network.next_markers = Some(NextMarkers {
                url: url.into(), providers, duration, bookmarks, pending: None,
            });
            if settings.auto_skip_intro {
                let rematched = self.db.get_kv(&format!("rematched/{fp}")).ok().flatten().is_some();
                let mut lookup = segments::Lookup {
                    tmdb: self.state.media_telemetry.get(&fp).and_then(|t| t.tmdb_id),
                    introdb: providers.0, theintrodb: providers.1, ..Default::default()
                };
                if !rematched { lookup.tags(row.file_name.as_deref().unwrap_or_default()); }
                let (season, episode) = (row.season_number, row.episode_number);
                let title = row.title.clone();
                let token = self.tmdb_token.clone();
                let (tx, rx) = mpsc::channel();
                self.network.next_markers.as_mut().unwrap().pending = Some(rx);
                std::thread::spawn(move || {
                    let result = fetch_web_db_and_tidb_bookmarks(
                        &fp,
                        lookup,
                        false,
                        rematched,
                        BookmarkMedia { title: &title, season, episode, duration_secs: duration },
                        &token,
                    );
                    let _ = tx.send(result);
                });
            }
        }
        let markers = self.network.next_markers.as_mut().unwrap();
        plan.duration = markers.duration;
        if !settings.auto_skip_intro { return plan; }
        if let Some(rx) = markers.pending.as_ref() {
            match rx.try_recv() {
                Ok(result) => {
                    markers.pending = None;
                    for b in result.bookmarks {
                        if !matches!(b.category.as_str(), "intro" | "recap") { continue; }
                        markers.bookmarks.retain(|old| old.id != b.id);
                        markers.bookmarks.push(b);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => plan.pending = true,
                Err(mpsc::TryRecvError::Disconnected) => markers.pending = None,
            }
        }
        plan.skips = markers.bookmarks.iter()
            .filter(|b| matches!(b.category.as_str(), "intro" | "recap"))
            .filter_map(|b| Some((b.start_secs, b.end_secs?))).collect();
        plan
    }

}
impl Network {
    pub(super) fn take_zip_markers(&mut self, fp: &str) -> Vec<valor_core::models::Bookmark> {
        let Some(markers) = self.next_markers.take() else { return vec![] };
        markers.bookmarks.into_iter().filter(|b| b.fingerprint == fp
            && matches!(b.category.as_str(), "intro" | "recap")).collect()
    }
}

impl Network {
    pub(super) fn activate_queued_archive(&mut self, url: &str) {
        let Some(index) = self.queued_archives.iter().position(|s| s.urls.iter().any(|u| u == url)) else { return };
        let next = self.queued_archives.swap_remove(index);
        if let Some(previous) = self.stream.replace(next) {
            previous.pause_prefetch();
            self.queued_archives.push(previous);
        }
        self.stream_idle_since = None;
    }

    pub(super) fn keep_queue_archives(&mut self, paths: &[PathBuf], state: &mut ShellState) {
        let needed = |stream: &Stream| stream.urls.iter().any(|url| paths.iter().any(|p| p == std::path::Path::new(url)));
        self.queued_archives.retain(&needed);
        if let Some(stream) = self.stream.take_if(|s| needed(s)) {
            stream.pause_prefetch();
            self.queued_archives.push(stream);
            self.stream_idle_since = None;
        }
        self.refresh_availability(state);
    }

    pub(super) fn release_queued_archives(&mut self, state: &mut ShellState) {
        if !self.queued_archives.is_empty() {
            self.queued_archives.clear();
            self.refresh_availability(state);
        }
    }

    pub(super) fn refresh_availability(&self, state: &mut valor_ui::shell_state::ShellState) {
        state.history_zip_links.clone_from(&self.saved);
        let live: std::collections::HashSet<_> = self.stream.iter().chain(self.queued_archives.iter())
            .flat_map(|stream| stream.urls.iter().map(String::as_str)).collect();
        let live_names: std::collections::HashSet<_> = live.iter()
            .filter_map(|u| u.rsplit('/').next()).collect();
        let mut changed = false;
        for row in state.all_remote_items.iter_mut().filter(|r| r.server_kind == "network-zip") {
            let matches_live = live.contains(row.stream_url.as_str())
                || row.file_name.as_deref().is_some_and(|n| live_names.contains(proxy_name(n).as_str()));
            let has_saved = self.saved.get(&row.fingerprint).is_some_and(|link| !link.trim().is_empty());
            let missing = !matches_live && !has_saved;
            changed |= row.source_unavailable != missing;
            row.source_unavailable = missing;
        }
        if changed { state.bump_data_revision(); }
    }

    fn reject_saved_link(&mut self, input: &str, error: &str, state: &mut valor_ui::shell_state::ShellState) {
        if matches!(error, remote_zip::ACCESS_DENIED | remote_zip::LINK_GONE) {
            self.saved.retain(|_, link| link.as_str() != input);
            self.refresh_availability(state);
        }
    }

    fn run(&mut self, f: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.pending_since = Some(std::time::Instant::now());
        self.result = None;
        let ctx = self.repaint.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            if let Some(ctx) = ctx { ctx.request_repaint(); }
        });
    }
    fn replace_pending_drive(&mut self, link: &str) {
        if let Some(id) = remote_zip::drive::file_id(link) {
            self.incoming.retain(|(old, _)| remote_zip::drive::file_id(old).as_ref() != Some(&id));
        }
    }

    pub(super) fn paste(&mut self, input: String) {
        valor_player::disk_cache::drive_event(input.trim(), "paste");
        self.replace_pending_drive(input.trim());
        if remote_zip::drive::file_id(input.trim()).is_some() {
            valor_player::disk_cache::clear_request_headers(input.trim());
        }
        self.submit(input);
    }

    pub(super) fn open(&mut self, input: String) {
        self.resume = None;
        self.submit(input);
    }
    pub(super) fn dismiss_preview(&mut self) {
        self.refresh_target = None;
        self.browser_handoff = None;
        self.enqueue_handoff = false;
        self.selected_queue_entries.clear();
        self.stop.cancel();
        self.lookup = None;
        self.details = None;
        self.events = None;
        self.pending = None;
        self.result = None;
        self.zip_preview = None;
        self.archive = None;
        self.source_picker = None;
    }
    pub(super) fn submit(&mut self, input: String) {
        self.refresh_target = None;
        self.browser_handoff = None;
        self.enqueue_handoff = false;
        self.selected_queue_entries.clear();
        self.stop.cancel();
        self.lookup = None;
        self.details = None;
        self.lookup_title.clear();
        self.stop = remote_zip::PreviewCancel::new();
        self.request_id = self.request_id.wrapping_add(1);
        let id = self.request_id;
        let stop = self.stop.clone();
        let ctx = self.repaint.clone();
        let (events, rx) = mpsc::channel();
        self.events = Some(rx);
        self.size = None;
        if let Some(ctx) = &ctx { ctx.request_repaint(); }
        self.preview_stream = None;
        self.remember = true;
        self.picked_link = false;
        self.source_picker = None;
        let links = direct::links(&input);
        tracing::info!(id, count = links.len(), "remote links resolved");
        let input = links.join("\n");
        self.input = input.clone();
        self.loading_zip = remote_zip::url_hints_zip(&input) || remote_zip::split_links(&input).len() > 1;
        let (tx, rx) = mpsc::channel();
        self.archive_hint = Some(rx);
        self.entries.clear();
        self.zip_preview = selector::ZipPreview::from_link(&input);
        self.archive = None;
        self.selector_ui = selector::SelectorUiState::default();
        self.opening = false;
        if links.len() > 1 && (links.iter().any(|link| remote_zip::is_direct_stream_fast_path(link))
            || direct::same_file_links(&links)) {
            self.result = None;
            self.pending = None;
            self.source_picker = Some(direct::picker(links));
            return;
        }
        self.run(move || {
            let wake = ctx.clone();
            remote_zip::inspect_events(input, || { let _ = tx.send(()); if let Some(ctx) = &ctx { ctx.request_repaint(); } }, stop, Arc::new(move |event| {
                if events.send((id, event)).is_ok() {
                    if let Some(ctx) = &wake { ctx.request_repaint(); }
                }
            })).map(|res| match res {
                InspectedSource::Direct(d) => NetOutcome::DirectPreview(d),
                InspectedSource::List(c) => NetOutcome::List(c),
            })
        });
    }
    pub(super) fn queue_link(&mut self, url: String) {
        self.open_handoff(url, BrowserHandoff { filename: None, tmdb_id: None, title: None, media_type: None });
        self.enqueue_handoff = true;
    }

    fn open_handoff(&mut self, url: String, handoff: BrowserHandoff) {
        // Drive and other download endpoints can hide archives behind opaque URLs.
        self.open(url);
        self.browser_handoff = Some(handoff);
    }

    fn take_direct_handoff(&mut self, outcome: &Outcome) -> Option<BrowserHandoff> {
        if outcome.is_err() { return None; }
        let handoff = self.browser_handoff.take();
        if !matches!(outcome, Ok(NetOutcome::DirectPreview(_))) { return None; }
        // A replacement URL can lose the browser metadata. Keep the queue intent
        // so the direct result never reaches the interactive details renderer.
        handoff.or_else(|| self.enqueue_handoff.then_some(BrowserHandoff {
            filename: None, tmdb_id: None, title: None, media_type: None,
        }))
    }

    fn accept_probe(&mut self, outcome: Outcome) {
        if self.enqueue_handoff && self.resume.is_none() {
            if let Ok(NetOutcome::List(collection)) = &outcome {
                let mut playable = collection.entries.iter().filter(|e| e.supported);
                if let Some(entry) = playable.next().filter(|_| playable.next().is_none()) {
                    // Reuse the saved-entry selection path when no picker is needed.
                    self.resume = Some((item(&entry.name, entry.size, String::new()).fingerprint, 0.));
                }
            }
        }
        if matches!(outcome, Ok(NetOutcome::DirectPreview(_))) {
            self.resume = None;
            self.opening = false;
        }
        if outcome.is_err() {
            self.zip_preview = None;
        }
        self.result = Some(outcome);
    }
    pub(super) fn resuming(&self) -> bool {
        self.resume.is_some()
    }
    pub(super) fn abort_resume(&mut self) {
        if self.resume.take().is_some() {
            self.stop.cancel();
            self.pending = None;
            self.result = None;
        }
    }
    pub(super) fn cancel_resume(&mut self) {
        self.resume = None;
    }
    pub(super) fn preview_path(
        &mut self,
        path: &std::path::Path,
        cache: valor_core::settings::NetworkCache,
        ctx: &egui::Context,
    ) -> Option<PathBuf> {
        if let Some(Ok(NetOutcome::DirectPreview(media))) = &self.result {
            if path == std::path::Path::new(&media.url) { return None; }
        }
        let Some(index) = path.to_str()?.strip_prefix("http://127.0.0.1:0/valor-zip/") else {
            return Some(path.to_owned());
        };
        let index = index.parse::<usize>().ok()?;
        if self.preview_stream.as_ref().is_none_or(|p| p.0 != index) {
            let Some(Ok(NetOutcome::List(collection))) = &self.result else { return None };
            let collection = collection.clone();
            let (tx, rx) = mpsc::channel();
            self.preview_stream = Some((index, rx, None));
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let stream = match collection.select_with_cache(index, cache) {
                    Ok(remote_zip::Source::Play(stream)) => Some(stream),
                    _ => None,
                };
                let _ = tx.send(stream);
                ctx.request_repaint();
            });
        }
        let (_, rx, stream) = self.preview_stream.as_mut()?;
        if stream.is_none() {
            *stream = rx.try_recv().ok()?;
        }
        Some(stream.as_ref()?.url.clone().into())
    }

    fn background_inspection(&self) -> bool {
        self.refresh_target.is_some() || (self.enqueue_handoff && self.pending.is_some() && self.result.is_none())
    }

    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.result.is_some() || self.source_picker.is_some()
    }
}

fn proxy_name(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}
type Item = valor_ui::shell_state::ServerMediaItem;
const CATALOG: &str = "zip_library_v1";
fn identify(name: &str) -> valor_library::parser::ParsedFilename {
    let name = percent_encoding::percent_decode_str(name).decode_utf8_lossy();
    let mut name = name.replace('\\', "/");
    static END_TOKEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\.(?:\d{4}|s\d{1,2}e\d{1,3}|\d{1,2}x\d{1,3})$").unwrap()
    });
    if END_TOKEN.is_match(&name) { name.push_str(".mkv"); }
    let mut parsed = valor_library::parser::parse_media_filename(&name);
    static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:4k|576p|hdr10?|hdr|dvdrip|remux|av1|h[ .]?26[45]|dts|aac|ddp|atmos|web[ -]dl)\b").unwrap()
    });
    if let Some(tag) = TAG.find(&parsed.title).filter(|m| m.start() > 0) {
        parsed.title.truncate(tag.start());
        parsed.title = parsed.title.trim_end_matches([' ', '-', '.', '[', '(']).to_owned();
    }
    parsed
}
fn direct_item(
    media: &DirectMedia,
    tmdb: Option<&valor_core::models::MetadataOverride>,
    tmdb_id: Option<u64>,
) -> Item {
    let raw = media
        .raw_name
        .as_deref()
        .or(media.file_name.as_deref())
        .map(str::to_owned)
        .unwrap_or_else(|| valor_player::display_name_from_url(&media.url));
    let parsed = identify(&raw);
    let clean = valor_player::clean_remote_media_title(&raw);
    let mut r = Item::default();
    let series = tmdb
        .map(|o| {
            o.series_title.is_some() || o.episode_number.is_some() || o.season_number.is_some()
        })
        .unwrap_or(parsed.episode.is_some());
    r.title = tmdb
        .and_then(|o| o.title.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            (!parsed.title.trim().is_empty()
                && (!valor_player::is_generic_or_opaque_remote_title(&parsed.title) || network_titles::is_numeric_title(&parsed.title)))
            .then(|| parsed.title.trim_matches(['.', ' ', '·']).to_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or(clean);
    r.series_name = series.then(|| {
        tmdb.and_then(|o| o.series_title.clone())
            .unwrap_or_else(|| r.title.clone())
    });
    if series {
        r.season_number = tmdb.and_then(|o| o.season_number).or(parsed.season);
        r.episode_number = tmdb.and_then(|o| o.episode_number).or(parsed.episode);
    }
    r.year = tmdb.and_then(|o| o.year).or(parsed.year);
    r.tmdb_id = tmdb_id.or(parsed.tmdb_id.map(u64::from));
    r.kind = if series { "episode" } else { "movie" }.into();
    r.media_kind = Some(if series { "series" } else { "movie" }.into());
    r.server_kind = "network-direct".into();
    r.server_name = "Network streams".into();
    r.height = parsed.resolution.as_deref().and_then(parse_resolution_height);
    let hash = |value: &str| {
        hex::encode(ring::digest::digest(
            &ring::digest::SHA256,
            value.as_bytes(),
        ))
    };
    r.server_id = format!("direct-{}", hash(&media.url));
    r.fingerprint = valor_core::network_history::key(&media.url);
    r.id = r.fingerprint.clone();
    r.file_name = media
        .raw_name
        .clone()
        .or_else(|| media.file_name.clone())
        .or_else(|| (!raw.is_empty()).then_some(raw));
    r.stream_url = media.url.clone();
    r.size_bytes = media.size_bytes.unwrap_or(0);
    r
}

fn handoff_row(
    url: &str,
    filename: &str,
    tmdb_id: Option<u64>,
    title: Option<String>,
    media_type: Option<&str>,
) -> Item {
    let media = DirectMedia {
        url: url.to_owned(),
        raw_name: Some(filename.to_owned()),
        file_name: None,
        size_bytes: None,
    };
    let mut row = direct_item(&media, None, tmdb_id);
    if let Some(title) = title.filter(|_| tmdb_id.is_some()) {
        if row.series_name.is_some() {
            row.series_name = Some(title.clone());
        }
        row.title = title;
    }
    if tmdb_id.is_some() {
        match media_type {
            Some("tv") => {
                row.kind = "episode".into();
                row.media_kind = Some("series".into());
                row.series_name.get_or_insert_with(|| row.title.clone());
            }
            Some("movie") => {
                row.kind = "movie".into();
                row.media_kind = Some("movie".into());
                row.series_name = None;
                row.season_number = None;
                row.episode_number = None;
            }
            _ => {}
        }
    }
    row
}

fn matches_active_handoff(current: &Item, link: &str, incoming: &BrowserHandoff) -> bool {
    if current.server_kind != "network-direct" || remote_zip::url_hints_zip(link) {
        return false;
    }
    if let (Some(old), Some(new)) = (remote_zip::drive::file_id(&current.stream_url), remote_zip::drive::file_id(link)) {
        return old == new && !incoming.filename.as_deref().is_some_and(|name| name.to_ascii_lowercase().ends_with(".zip"));
    }
    let fallback = valor_player::display_name_from_url(link);
    let name = incoming.filename.as_deref().unwrap_or(&fallback);
    if name.to_ascii_lowercase().ends_with(".zip") { return false; }
    let candidate = handoff_row(link, name, incoming.tmdb_id, incoming.title.clone(), incoming.media_type.as_deref());
    if current.tmdb_id.zip(candidate.tmdb_id).is_some_and(|(a, b)| a != b)
        || current.episode_number != candidate.episode_number
        || current.season_number != candidate.season_number
    {
        return false;
    }
    current.stream_url == link
        || (current.tmdb_id.is_some() && current.tmdb_id == candidate.tmdb_id
            && current.kind == candidate.kind
            && (current.kind == "movie" || current.episode_number.is_some()))
        || (current.file_name.as_deref().is_some_and(|old| old.eq_ignore_ascii_case(name))
            && browser_filename_identity(&candidate, name).is_some())
}

fn browser_filename_identity(row: &Item, filename: &str) -> Option<String> {
    let norm = ValorShellApp::normalize_media_title(&row.title);
    if valor_player::is_generic_or_opaque_remote_title(&row.title)
        || !ValorShellApp::is_meaningful_media_title(&norm)
    {
        return None;
    }
    Some(format!(
        "temporary-stream:handoff-{}",
        hex::encode(ring::digest::digest(
            &ring::digest::SHA256,
            format!("filename:{}", filename.to_lowercase()).as_bytes(),
        ))
    ))
}

fn browser_identity(row: &Item, filename: &str) -> Option<String> {
    if let Some(id) = row.tmdb_id {
        let identity = format!("{}:{id}:{:?}:{:?}", row.kind, row.season_number, row.episode_number);
        return Some(format!(
            "temporary-stream:handoff-{}",
            hex::encode(ring::digest::digest(&ring::digest::SHA256, identity.as_bytes()))
        ));
    }
    browser_filename_identity(row, filename)
}

fn matched_item(row: &Item, index: usize, matched: &selector::TmdbMatchItem,
    previous: Option<&valor_core::models::MetadataOverride>)
    -> (valor_core::models::MetadataOverride, valor_core::models::MediaItem) {
    let tv = matched.media_type == "tv";
    let season = previous.and_then(|o| o.season_number).or(row.season_number).unwrap_or(1);
    let episode = previous.and_then(|o| o.episode_number).or(row.episode_number).unwrap_or(index as u32 + 1);
    let ov = valor_core::models::MetadataOverride {
        fingerprint: row.fingerprint.clone(),
        title: Some(matched.title.clone()),
        year: matched.year.parse().ok(),
        series_title: tv.then(|| matched.title.clone()),
        season_number: tv.then_some(season),
        episode_number: tv.then_some(episode),
        updated_at: chrono::Utc::now(),
    };
    let mut media = row.media_item();
    media.peer_metadata = None;
    media.series_id = ov.series_title.clone();
    media.season_number = ov.season_number;
    media.episode_number = ov.episode_number;
    valor_ui::view_models::accept_override_locally(&mut media, &ov);
    (ov, media)
}

fn parse_resolution_height(res: &str) -> Option<u32> {
    match res.trim().to_ascii_uppercase().as_str() {
        "2160P" | "4K" | "UHD" => Some(2160),
        "1440P" => Some(1440),
        "1080P" | "FHD" => Some(1080),
        "720P" | "HD" => Some(720),
        "480P" | "SD" => Some(480),
        _ => None,
    }
}

fn reuse_title_details(row: &mut Item, state: &mut ShellState) {
    let fp = &row.fingerprint;
    let kind = if row.episode_number.is_some() { "tv" } else { "movie" };
    let known = row.tmdb_id.filter(|id| *id > 0);
    if !state.tmdb_library_details.contains_key(fp) {
        let pattern = network_titles::title_pattern(&row.title);
        let mut candidates = state.tmdb_library_details.values().filter(|info| {
            info.media_type == kind && info.tmdb_id > 0 && match known {
                Some(id) => info.tmdb_id == id,
                None => row.year.is_some_and(|year| info.release_year.parse::<u32>() == Ok(year))
                    && pattern.as_ref().is_some_and(|p| p.is_match(&info.name)),
            }
        });
        if let Some(info) = candidates.next().cloned() {
            if candidates.all(|other| other.tmdb_id == info.tmdb_id) {
                state.tmdb_library_details.insert(fp.clone(), info);
            }
        }
    }
    if let Some(info) = state.tmdb_library_details.get(fp)
        .filter(|d| d.media_type == kind && known.is_none_or(|id| id == d.tmdb_id)) {
        row.tmdb_id = Some(info.tmdb_id);
        let telemetry = state.media_telemetry.entry(fp.clone()).or_default();
        telemetry.fingerprint = fp.clone();
        telemetry.tmdb_id = row.tmdb_id;
    }
}

fn apply_archive_metadata(r: &mut Item, state: &ShellState) {
    if let Some(ov) = state.tmdb_overrides.get(&r.fingerprint) {
        if let Some(title) = &ov.title { r.title = title.clone(); }
        r.series_name = ov.series_title.clone();
        r.season_number = ov.season_number;
        r.episode_number = ov.episode_number;
        r.year = ov.year.or(r.year);
        let tv = r.series_name.is_some();
        r.kind = if tv { "episode" } else { "movie" }.into();
        r.media_kind = Some(if tv { "series" } else { "movie" }.into());
    }
    if let Some(id) = state.media_telemetry.get(&r.fingerprint).and_then(|t| t.tmdb_id) {
        r.tmdb_id = Some(id);
    }
}

fn item(name: &str, size: u64, url: String) -> Item {
    let parsed = identify(name);
    let mut r = Item::default();
    let series = parsed.episode.is_some();
    r.title = parsed.title.trim_matches(['.', ' ', '·']).to_owned();
    r.series_name = series.then(|| r.title.clone());
    r.season_number = parsed.season;
    r.episode_number = parsed.episode;
    r.year = parsed.year;
    r.kind = if series { "episode" } else { "movie" }.into();
    r.media_kind = Some(if series { "series" } else { "movie" }.into());
    r.height = parsed.resolution.as_deref().and_then(parse_resolution_height);
    r.server_kind = "network-zip".into();
    r.server_name = "Network streams".into();
    let hash = |value: &str| {
        hex::encode(ring::digest::digest(
            &ring::digest::SHA256,
            value.as_bytes(),
        ))
    };
    r.server_id = format!("zip-{}", hash(&r.title.to_lowercase()));
    r.fingerprint = format!("zip-{}", hash(&format!("{}|{}", name, size)));
    r.id = r.fingerprint.clone();
    r.file_name = Some(name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned());
    r.stream_url = url;
    r.size_bytes = size;
    r
}
impl ValorShellApp {
    pub(super) fn restore_archives(&mut self) {
        let now_unix = chrono::Utc::now().timestamp();
        self.state
            .all_remote_items
            .retain(|r| !matches!(r.server_kind.as_str(), "network-zip" | "network-direct"));
        if let Ok(Some(json)) = self.db.get_kv(CATALOG) {
            if let Ok((rows, links)) =
                serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&json)
            {
                self.network.remembered = links.values().cloned().collect();
                self.network.saved = links.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
                for mut r in rows {
                    if let Some(pos) = self.positions.get(&r.fingerprint) {
                        r.duration_secs = pos.duration_secs;
                    }
                    self.state.set_server_connected(&r.server_id, true);
                    self.state.all_remote_items.push(r);
                }
            }
        }
        if let Ok(Some(json)) = self.db.get_kv(DIRECT_CATALOG_KV) {
            if let Ok(mut direct_rows) = serde_json::from_str::<Vec<Item>>(&json) {
                let before = direct_rows.len();
                direct_rows.retain(|r| {
                    valor_ui::media_stats::inspect_url(&r.stream_url)
                        .expires_at_unix
                        .is_none_or(|exp| exp > now_unix)
                });
                if direct_rows.len() != before {
                    self.save_direct_catalog(&direct_rows);
                }
                for mut r in direct_rows {
                    if let Some(pos) = self.positions.get(&r.fingerprint) {
                        r.duration_secs = pos.duration_secs;
                    }
                    self.state.set_server_connected(&r.server_id, true);
                    self.state.all_remote_items.push(r);
                }
            }
        }
        self.network.refresh_availability(&mut self.state);
        self.state.bump_data_revision();
    }

    fn save_direct_catalog(&mut self, rows: &[Item]) {
        let message = "Could not save remote links";
        match serde_json::to_string(rows) {
            Ok(json) => {
                if let Err(error) = self.db.set_kv(DIRECT_CATALOG_KV, &json) {
                    self.persistence_error(message, error);
                }
            }
            Err(error) => self.persistence_error(message, error),
        }
    }

    fn register_direct_item(&mut self, media: &DirectMedia) -> Item {
        let mut r = direct::row(media, &self.state);
        if let Some(pos) = self.positions.get(&r.fingerprint) {
            r.duration_secs = pos.duration_secs;
        }
        if self.network.remember {
            let now_unix = chrono::Utc::now().timestamp();
            let valid_url = valor_ui::media_stats::inspect_url(&r.stream_url)
                .expires_at_unix
                .is_none_or(|exp| exp > now_unix);
            if valid_url {
                self.state.set_server_connected(&r.server_id, true);
                self.state
                    .all_remote_items
                    .retain(|old| old.fingerprint != r.fingerprint);
                self.state.all_remote_items.push(r.clone());
                let direct_rows: Vec<_> = self
                    .state
                    .all_remote_items
                    .iter()
                    .filter(|it| it.server_kind == "network-direct")
                    .cloned()
                    .collect();
                self.save_direct_catalog(&direct_rows);
                self.state.bump_data_revision();
                self.state.ensure_library_models(&self.items, &self.positions);
                if !self.tmdb_token.is_empty() && !self.has_cached_match(&r.fingerprint) {
                    self.refresh_matches(vec![r.media_item()]);
                }
            }
        }
        r
    }

    fn register_archives(&mut self) {
        let net = &mut self.network;
        let Some(stream) = net.stream.as_ref() else {
            net.refresh_availability(&mut self.state);
            return;
        };
        let input = Arc::new(net.input.clone());
        let mut persistent = vec![];
        let mut refresh_items = vec![];
        for (e, url) in net.entries.iter().filter(|e| e.supported).zip(&stream.urls) {
            let mut r = item(&e.name, e.size, url.clone());
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            apply_archive_metadata(&mut r, &self.state);
            self.state.set_server_connected(&r.server_id, true);
            self.state
                .all_remote_items
                .retain(|old| old.fingerprint != r.fingerprint);
            if !input.is_empty() {
                net.saved.insert(r.fingerprint.clone(), input.clone());
            }
            persistent.push(r.fingerprint.clone());
            refresh_items.push(r.media_item());
            self.state.all_remote_items.push(r);
        }
        net.refresh_availability(&mut self.state);
        let rows: Vec<_> = self
            .state
            .all_remote_items
            .iter()
            .filter(|r| r.server_kind == "network-zip")
            .cloned()
            .map(|mut r| {
                r.stream_url = format!("http://127.0.0.1:0/valor-zip/{}", r.id);
                r
            })
            .collect();
        let mut remembered = match self.db.get_kv(CATALOG) {
            Ok(Some(json)) => match serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&json) {
                Ok((_, links)) => links,
                Err(error) => {
                    self.persistence_error("Could not read saved ZIP links", error);
                    self.state.bump_data_revision();
                    return;
                }
            },
            Ok(None) => HashMap::new(),
            Err(error) => {
                self.persistence_error("Could not read saved ZIP links", error);
                self.state.bump_data_revision();
                return;
            }
        };
        for id in persistent {
            if net.remember && !net.input.trim().is_empty() {
                remembered.insert(id, net.input.clone());
            }
        }
        net.remembered = remembered.values().cloned().collect();
        if let Ok(json) = serde_json::to_string(&(rows, remembered)) {
            if let Err(error) = self.db.set_kv(CATALOG, &json) {
                self.persistence_error("Could not save ZIP links", error);
            }
        }
        if !self.tmdb_token.is_empty() {
            let missing: Vec<_> = refresh_items
                .into_iter()
                .filter(|it| !self.has_cached_match(&it.fingerprint))
                .collect();
            if !missing.is_empty() {
                self.refresh_matches(missing);
            }
        }
        self.state.bump_data_revision();
    }
    pub(super) fn resume_archive(&mut self, path: &std::path::Path, secs: f64) -> bool {
        let Some(url) = path
            .to_str()
            .filter(|s| s.starts_with("http://127.0.0.1:") && s.contains("/valor-zip/"))
        else {
            return false;
        };
        let basename = url.rsplit('/').next().unwrap_or_default();
        let mut candidates = self.state.all_remote_items.iter().filter(|r| {
            r.server_kind == "network-zip"
                && (r.matches_stream(url)
                    || r.file_name
                        .as_deref()
                        .is_some_and(|name| proxy_name(name) == basename))
        });
        let first = candidates.next();
        let matched = self
            .state
            .all_remote_items
            .iter()
            .find(|r| r.server_kind == "network-zip" && r.matches_stream(url))
            .or_else(|| first.filter(|_| candidates.next().is_none()));
        let target = matched
            .map_or(basename, |r| r.fingerprint.as_str())
            .to_owned();
        let display_title = matched
            .map(|r| r.playback_title())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                valor_player::clean_remote_media_title(&valor_player::display_name_from_url(url))
            });
        let seconds = if secs > 0. {
            secs
        } else {
            self.positions
                .get(&target)
                .filter(|p| !p.completed)
                .map_or(0., |p| p.position_secs)
        };
        if let Some(stream) = self.network.stream.as_ref() {
            if let Some(start_index) = stream.urls.iter().position(|u| u == url) {
                self.network.stream_idle_since = None;
                let paths: Vec<PathBuf> = stream.urls.iter().map(PathBuf::from).collect();
                self.player_error = None;
                self.playback_started_at = chrono::Utc::now();
                self.begin_opening(display_title);
                let _ = self.player.send(PlayerCommand::Open {
                    paths,
                    start_index,
                    start_position_secs: seconds,
                    origin: valor_player::OpenOrigin::default(),
                    server_started: false,
                });
                if let Some(input) = self.network.saved.get(&target).cloned() {
                    let (tx, rx) = mpsc::channel();
                    let link = input.as_ref().clone();
                    self.network.bg_check = Some((target, input, rx));
                    std::thread::spawn(move || {
                        let _ = tx.send(remote_zip::detect(link));
                    });
                }
                return true;
            }
        }
        if let Some(input) = self.network.saved.get(&target).cloned() {
            let mins = self.state.settings.network_cache.retention_minutes;
            if let Some(col) = load_zip_collection(&self.db, mins, input.as_str()) {
                let mut matches = col.entries.iter().enumerate().filter(|(_, e)| {
                    e.supported
                        && (item(&e.name, e.size, String::new()).fingerprint == target
                            || proxy_name(&e.name) == basename)
                });
                if let Some((idx, _)) = matches.next().filter(|_| matches.next().is_none()) {
                    let cache = self.state.settings.network_cache;
                    self.network.entries = col.entries.clone();
                    self.network.input = input.as_ref().clone();
                    self.network.remember = self.network.remembered.contains(input.as_str());
                    self.network.resume = Some((target.clone(), seconds));
                    self.network.opening = true;
                    self.begin_opening(display_title);
                    let link = input.as_ref().clone();
                    let (tx, rx) = mpsc::channel();
                    let (det_tx, det_rx) = mpsc::channel();
                    self.network.bg_check = Some((target, input, rx));
                    std::thread::spawn(move || {
                        let _ = det_tx.send(remote_zip::detect(link));
                    });
                    self.network.run(move || match col.select_with_cache(idx, cache) {
                        Ok(stream) => {
                            std::thread::spawn(move || {
                                if let Ok(res) = det_rx.recv() {
                                    let _ = tx.send(res);
                                }
                            });
                            Ok(NetOutcome::from(stream))
                        }
                        Err(_) => det_rx.recv().unwrap_or(Err(remote_zip::LINK_GONE)).map(NetOutcome::from),
                    });
                    return true;
                }
            }
            self.network.resume = Some((target, seconds));
            self.begin_opening(display_title);
            let remember = self.network.remembered.contains(input.as_str());
            self.network.submit(input.as_ref().clone());
            self.network.remember = remember;
        } else {
            self.opening_media = None;
            self.network.resume = Some((target, seconds));
            self.stream_bar = Some(clipboard::StreamBar::for_resume());
        }
        true
    }

}
impl ValorShellApp {
    pub(super) fn restore_link_stats(&mut self) {
        let Ok(Some(json)) = self.db.get_kv(LINK_STATS_KV) else {
            return;
        };
        if let Ok(stats) = serde_json::from_str::<HashMap<String, SavedLinkStat>>(&json) {
            self.network.link_stats = stats;
        }
    }

    fn persist_link_stats(&self) {
        if let Ok(json) = serde_json::to_string(&self.network.link_stats) {
            if let Err(error) = self.db.set_kv(LINK_STATS_KV, &json) {
                tracing::warn!(%error, "Could not persist network data");
            }
        }
    }

    pub(super) fn record_link_stat(
        &mut self,
        url: &str,
        peer_index: Option<usize>,
        snapshot: &valor_player::PlayerSnapshot,
        last_ok: bool,
        force: bool,
    ) {
        if url.is_empty() || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return;
        }
        if !force
            && self
                .network
                .last_stat_saved_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(15))
        {
            return;
        }
        let resolved = peer_index.and_then(|i| self.state.all_remote_items.get(i))
            .map(|peer| peer.fingerprint.clone())
            .or_else(|| self.fingerprint_for_path(std::path::Path::new(url)))
            .unwrap_or_default();
        let fingerprint = resolved.as_str();
        let stable_url = if url.contains("/valor-zip/") {
            let Some(input) = self.network.saved.get(fingerprint)
                .filter(|input| self.network.remembered.contains(input.as_str())) else { return };
            let Some(link) = input.lines().map(str::trim).find(|l| !l.is_empty()) else { return };
            if valor_cast::torrent::parse_stream_url(link).is_some() { return; }
            link.to_owned()
        } else if url.contains("/valor-torrent/") {
            let Some(link) = self.state.saved_torrent_links.get(fingerprint) else { return };
            link.clone()
        } else {
            url.to_owned()
        };
        let canonical_key = self
            .state
            .library_cache
            .source_key_by_path
            .get(url)
            .or_else(|| self.state.library_cache.source_key_by_fp.get(fingerprint))
            .cloned()
            .or_else(|| self.canonical_media_key_for(std::path::Path::new(url), fingerprint))
            .unwrap_or_else(|| {
                if let Some(m) = self
                    .state
                    .library_cache
                    .active_items
                    .iter()
                    .find(|i| i.fingerprint == fingerprint || i.file_path == url)
                {
                    let tmdb_id = m
                        .peer_metadata
                        .and_then(|p| p.tmdb_id)
                        .or_else(|| self.state.tmdb_library_details.get(&m.fingerprint).map(|d| d.tmdb_id));
                    valor_ui::media_stats::canonical_media_key(m, tmdb_id)
                } else {
                    fingerprint.to_owned()
                }
            });
        let display_title = snapshot
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| valor_player::display_name_from_url(&stable_url));
        let entry = self
            .network
            .link_stats
            .entry(stable_url.clone())
            .or_insert_with(|| SavedLinkStat {
                url: stable_url.clone(),
                canonical_key: canonical_key.clone(),
                fingerprint: fingerprint.to_owned(),
                display_title: display_title.clone(),
                ..Default::default()
            });
        entry.canonical_key = canonical_key;
        entry.fingerprint = fingerprint.to_owned();
        if !display_title.trim().is_empty() {
            entry.display_title = display_title;
        }
        if snapshot.video_height > 0 {
            entry.height = snapshot.video_height as u32;
            entry.quality = format!("{}p", snapshot.video_height);
        } else if entry.quality.is_empty() {
            entry.quality = if !snapshot.active_quality.is_empty() {
                snapshot.active_quality.clone()
            } else {
                "Auto".into()
            };
        }
        if snapshot.file_size_bytes > 0 {
            entry.size_bytes = snapshot.file_size_bytes;
        }
        entry.is_hdr |= snapshot.is_hdr;
        if let Some(c) = snapshot.video_codec.as_deref().filter(|s| !s.is_empty()) {
            entry.codec = Some(c.to_owned());
        }
        if snapshot.measured_bw_kbps > 0 {
            entry.speed_kbps = snapshot.measured_bw_kbps;
        }
        entry.last_ok = last_ok;
        entry.last_played_unix = chrono::Utc::now().timestamp();
        self.network.last_stat_saved_at = Some(std::time::Instant::now());
        self.persist_link_stats();
    }

    pub(super) fn archive_part_label(&self, url: &str) -> Option<String> {
        let stream = self.network.stream.as_ref()?;
        let idx = stream.urls.iter().position(|u| u == url)?;
        let total = stream.urls.len();
        Some(format!("Item {} of {} in active ZIP stream", idx + 1, total))
    }

    pub(super) fn maybe_open_source_picker(
        &mut self,
        path: &std::path::Path,
        start_secs: f64,
        audio_only: bool,
    ) -> bool {
        let path_str = path.to_string_lossy();
        let canonical_key = self
            .state
            .library_cache
            .source_key_by_path
            .get(path_str.as_ref())
            .or_else(|| self.state.library_cache.source_key_by_fp.get(path_str.as_ref()))
            .cloned()
            .unwrap_or_default();
        let mut options = self.state.sources_for_path(&path_str);
        let mut seen_urls: std::collections::HashSet<String> = options
            .iter()
            .map(|o| o.url_or_path.clone())
            .collect();
        for stat in self.network.link_stats.values() {
            if !canonical_key.is_empty() && stat.canonical_key == canonical_key {
                if let Some(existing) = options.iter_mut().find(|o| o.url_or_path == stat.url || o.fingerprint == stat.fingerprint) {
                    if existing.speed_kbps.is_none() && stat.speed_kbps > 0 {
                        existing.speed_kbps = Some(stat.speed_kbps);
                        existing.latency_ms = (stat.latency_ms > 0).then_some(stat.latency_ms);
                        existing.probe_state = if stat.last_ok {
                            valor_ui::media_stats::SourceProbeState::Ready
                        } else {
                            valor_ui::media_stats::SourceProbeState::Failed("Last failed".into())
                        };
                    }
                    if existing.height == 0 && stat.height > 0 {
                        existing.height = stat.height;
                        existing.quality = stat.quality.clone();
                    }
                    if existing.size_bytes == 0 && stat.size_bytes > 0 {
                        existing.size_bytes = stat.size_bytes;
                    }
                    continue;
                }
                if seen_urls.insert(stat.url.clone()) {
                    let meta = valor_ui::media_stats::inspect_url(&stat.url);
                    let mut parts = vec![if stat.quality.is_empty() { "Auto".into() } else { stat.quality.clone() }];
                    if stat.is_hdr {
                        parts.push("HDR".into());
                    }
                    if let Some(c) = stat.codec.as_deref().filter(|s| !s.is_empty()) {
                        parts.push(c.to_ascii_uppercase());
                    }
                    if stat.size_bytes > 0 {
                        parts.push(valor_ui::media_stats::fmt_bytes(stat.size_bytes));
                    }
                    options.push(valor_ui::media_stats::MediaSourceOption {
                        url_or_path: stat.url.clone(),
                        fingerprint: stat.fingerprint.clone(),
                        label: parts.join(" · "),
                        host: meta.host,
                        quality: stat.quality.clone(),
                        height: stat.height,
                        size_bytes: stat.size_bytes,
                        is_local: false,
                        is_hdr: stat.is_hdr,
                        is_tokenized: meta.is_tokenized,
                        expires_at_unix: meta.expires_at_unix,
                        codec: stat.codec.clone(),
                        speed_kbps: (stat.speed_kbps > 0).then_some(stat.speed_kbps),
                        latency_ms: (stat.latency_ms > 0).then_some(stat.latency_ms),
                        probe_state: if stat.last_ok {
                            valor_ui::media_stats::SourceProbeState::Ready
                        } else {
                            valor_ui::media_stats::SourceProbeState::Failed("Last failed".into())
                        },
                    });
                }
            }
        }
        if options.len() < 2 {
            return false;
        }
        let title = self
            .state
            .library_cache
            .path_index
            .get(path_str.as_ref())
            .and_then(|&i| self.state.library_cache.active_items.get(i))
            .map(|m| match (m.season_number, m.episode_number) {
                (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", m.title),
                _ => m.title.clone(),
            })
            .unwrap_or_else(|| {
                valor_player::clean_remote_media_title(&valor_player::display_name_from_url(
                    &path_str,
                ))
            });
        let resume_secs = if start_secs > 0.0 {
            start_secs
        } else {
            self.resume_secs_for(path)
        };
        self.network.source_picker = Some(SourcePicker {
            view: Default::default(),
            intent: PickerIntent::Library,
            canonical_key,
            title,
            resume_secs,
            audio_only,
            options,
            probe_rx: None,
        });
        true
    }

    pub(super) fn poll_source_picker(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.network.source_picker.take() else {
            return;
        };
        if let Some(rx) = picker.probe_rx.take() {
            let mut open = true;
            loop {
                match rx.try_recv() {
                    Ok((idx, Ok((kbps, latency_ms)))) => {
                        if let Some(opt) = picker.options.get_mut(idx) {
                            opt.speed_kbps = Some(kbps);
                            opt.latency_ms = Some(latency_ms);
                            opt.probe_state = valor_ui::media_stats::SourceProbeState::Ready;
                            if !matches!(picker.intent, PickerIntent::Library) || picker.view.added.contains(&idx) { continue; }
                            let entry = self
                                .network
                                .link_stats
                                .entry(opt.url_or_path.clone())
                                .or_insert_with(|| SavedLinkStat {
                                    url: opt.url_or_path.clone(),
                                    canonical_key: picker.canonical_key.clone(),
                                    fingerprint: opt.fingerprint.clone(),
                                    display_title: picker.title.clone(),
                                    quality: opt.quality.clone(),
                                    height: opt.height,
                                    size_bytes: opt.size_bytes,
                                    is_hdr: opt.is_hdr,
                                    codec: opt.codec.clone(),
                                    last_played_unix: 0,
                                    added_unix: chrono::Utc::now().timestamp(),
                                    ..Default::default()
                                });
                            entry.speed_kbps = kbps;
                            entry.latency_ms = latency_ms;
                            entry.last_ok = true;
                            self.persist_link_stats();
                        }
                    }
                    Ok((idx, Err(err))) => {
                        if let Some(opt) = picker.options.get_mut(idx) {
                            opt.probe_state =
                                valor_ui::media_stats::SourceProbeState::Failed(err.into());
                            opt.speed_kbps = None;
                            opt.latency_ms = None;
                            if let Some(entry) = self.network.link_stats.get_mut(&opt.url_or_path) {
                                entry.last_ok = false;
                                self.persist_link_stats();
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(80));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        open = false;
                        break;
                    }
                }
            }
            if open {
                picker.probe_rx = Some(rx);
            }
        }

        let lookup_stat = |opt: &valor_ui::media_stats::MediaSourceOption| -> Option<&SavedLinkStat> {
            self.network
                .link_stats
                .get(&opt.url_or_path)
                .or_else(|| {
                    if opt.url_or_path.contains("/valor-zip/") {
                        let raw = self.network.saved.get(&opt.fingerprint)?;
                        let first = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
                        self.network.link_stats.get(first)
                    } else if opt.url_or_path.contains("/valor-torrent/") {
                        let raw = self.state.saved_torrent_links.get(&opt.fingerprint)?;
                        self.network.link_stats.get(raw)
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    (!opt.fingerprint.is_empty()).then(|| {
                        self.network
                            .link_stats
                            .values()
                            .filter(|s| s.fingerprint == opt.fingerprint)
                            .max_by_key(|s| s.last_played_unix)
                    }).flatten()
                })
        };
        let lookup_last_played = |opt: &valor_ui::media_stats::MediaSourceOption| -> Option<i64> {
            let from_stat = lookup_stat(opt)
                .map(|s| s.last_played_unix)
                .filter(|&t| t > 0);
            let from_tel = (!opt.fingerprint.is_empty())
                .then(|| {
                    self.state
                        .media_telemetry
                        .get(&opt.fingerprint)
                        .and_then(|t| t.last_played_at)
                        .map(|dt| dt.timestamp())
                        .filter(|&t| t > 0)
                })
                .flatten();
            from_stat.max(from_tel)
        };
        let last_used_idx = picker
            .options
            .iter()
            .enumerate()
            .filter_map(|(i, o)| lookup_last_played(o).map(|t| (i, t)))
            .max_by_key(|&(_, t)| t)
            .map(|(i, _)| i);
        if !picker.view.initialized {
            picker.view.initialized = true;
            let fresh_drive = matches!(&picker.intent, PickerIntent::PlayDirect(media)
                if remote_zip::drive::file_id(&media.url).is_some());
            if fresh_drive {
                picker.view.selected = 0;
            } else if let Ok(Some(saved)) = self.db.get_kv(&picker.preference_key()) {
                if let Some(index) = picker
                    .options
                    .iter()
                    .position(|o| picker::identity(o) == saved)
                {
                    picker.view.selected = index;
                    picker.view.remember = true;
                }
            }
            if matches!(picker.intent, PickerIntent::Library) {
                picker.probe(&self.network);
            }
        }
        match picker.show(ctx, &self.tokens, &self.network, last_used_idx) {
            picker::Action::Close => return,
            picker::Action::Test => {
                picker.probe(&self.network);
                ctx.request_repaint();
            }
            picker::Action::Wait => {}
            picker::Action::Confirm => {
                let index = picker.view.selected;
                let opt = &picker.options[index];
                let choice = if picker.view.remember {
                    picker::identity(opt)
                } else {
                    String::new()
                };
                if let Err(err) = self.db.set_kv(&picker.preference_key(), &choice) {
                    self.persistence_error("Could not save the source preference", err);
                }
                let url = opt.url_or_path.clone();
                let secs = picker.resume_secs;
                if picker.view.added.contains(&index) {
                    self.network.open(url);
                    self.network.picked_link = true;
                    ctx.request_repaint();
                    return;
                }
                match picker.intent {
                    PickerIntent::Inspect => {
                        self.network.open(url);
                        self.network.picked_link = true;
                        ctx.request_repaint();
                        return;
                    }
                    PickerIntent::PlayDirect(media) => {
                        if url == media.url {
                            self.play_direct(media, secs);
                            return;
                        }
                    }
                    PickerIntent::Library => {}
                }
                let audio_only = picker.audio_only;
                if url.starts_with("http://") || url.starts_with("https://") {
                    let matched = self
                        .state
                        .all_remote_items
                        .iter()
                        .find(|r| r.matches_stream(&url))
                        .cloned();
                    let title = matched
                        .as_ref()
                        .map(|r| r.playback_title())
                        .unwrap_or_default();
                    self.begin_opening(if title.is_empty() {
                        "Connecting to server…".into()
                    } else {
                        title
                    });
                    self.open_remote_media(url, secs, matched);
                } else {
                    self.player_ui.audio_only = audio_only;
                    self.start_playback(PathBuf::from(url));
                }
                return;
            }
        }
        self.network.source_picker = Some(picker);
    }

    pub(super) fn poll_network(&mut self, parent: &egui::Ui) {
        let ctx = parent.ctx();
        self.network.repaint = Some(ctx.clone());
        if !self.network.busy() && !self.network.pending_paths.is_empty() {
            let paths = self.network.pending_paths.drain(..).collect();
            let snapshot = self.player.snapshot().read().clone();
            self.enqueue_media_paths(paths, &snapshot);
        }
        self.poll_browser_handoffs(ctx);
        let reduced = stream_ui::reduced_motion(&self.state);
        if let Some(since) = self.network.stream_idle_since {
            let mins = self.state.settings.network_cache.retention_minutes;
            if should_expire_zip_stream(mins, since.elapsed()) {
                if let Some(stream) = self.network.stream.take() {
                    stream.discard_disk_cache();
                    self.network.refresh_availability(&mut self.state);
                }
                self.network.stream_idle_since = None;
            }
        }
        if self.matcher.is_none() {
            self.poll_source_picker(ctx);
        }
        if let Some((target, input, rx)) = self.network.bg_check.take() {
            if self.network.pending.is_some() || self.network.input != *input {
                if self.network.input == *input {
                    self.network.bg_check = Some((target, input, rx));
                }
            } else {
                match rx.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => {
                        self.network.bg_check = Some((target, input, rx));
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    }
                    Ok(Ok(Source::List(a))) => {
                        save_zip_collection(
                            &self.db,
                            self.state.settings.network_cache.retention_minutes,
                            input.as_str(),
                            &a,
                        );
                        self.network.input = input.as_ref().clone();
                        self.network.remember = self.network.remembered.contains(input.as_str());
                        self.network.entries = a.entries;
                        self.register_archives();
                        self.state.bump_data_revision();
                        self.state.ensure_library_models(&self.items, &self.positions);
                    }
                    Ok(Ok(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    }
                    Ok(Err(err)) => {
                        if self.network.saved.get(&target) == Some(&input) {
                            if self.network.stream.is_none() {
                                self.network.reject_saved_link(&input, err, &mut self.state);
                            }
                            tracing::warn!("Background link validation failed for {target}: {err}");
                        }
                    }
                }
            }
        }
        let net = &mut self.network;
        if let Some(events) = &net.events {
            for (id, event) in events.try_iter() {
                if id != net.request_id { continue; }
                match event {
                    remote_zip::PreviewEvent::Kind(zip) => net.loading_zip = zip,
                    remote_zip::PreviewEvent::Headers(size, _, seekable) => {
                        net.size = size;
                        tracing::info!(id, seekable, "received preview headers");
                    }
                    remote_zip::PreviewEvent::Name(name) => {
                        selector::ZipPreview::update_name(&mut net.zip_preview, &name);
                    }
                }
            }
        }
        if !net.background_inspection() && !net.loading_zip && !self.tmdb_token.trim().is_empty() {
            if let Some(preview) = &net.zip_preview {
                let info = &preview.info;
                if !net.lookup_title.eq_ignore_ascii_case(&info.title) {
                    let title = info.title.clone();
                    net.lookup_title = title.clone();
                    net.details = None;
                    let year = info.year;
                    let kind = if info.episode.is_some() { "tv" } else { "movie" };
                    let token = self.tmdb_token.clone();
                    let ctx = ctx.clone();
                    let stop = net.stop.clone();
                    let (tx, rx) = mpsc::channel();
                    net.lookup = Some(rx);
                    std::thread::spawn(move || {
                        if stop.is_cancelled() { return; }
                        let Some(id) = network_titles::search_id(&token, kind, &title, year) else {
                            drop(tx);
                            ctx.request_repaint();
                            return;
                        };
                        if stop.is_cancelled() { return; }
                        let publish = |info: &valor_ui::shell_state::TmdbSeriesInfo| {
                            if !stop.is_cancelled() && tx.send(info.clone()).is_ok() { ctx.request_repaint(); }
                        };
                        if let Some(info) = fetch_progressive_details(&token, kind, id, publish) { publish(&info); }
                        drop(tx);
                        ctx.request_repaint();
                    });
                }
            }
            while let Some(rx) = &net.lookup {
                match rx.try_recv() {
                    Ok(info) => net.details = Some(info),
                    Err(mpsc::TryRecvError::Disconnected) => net.lookup = None,
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
        }
        if let Some(rx) = &net.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60))
                }
                r => {
                    net.pending = None;
                    if let Some(start) = net.pending_since {
                        tracing::info!(id = net.request_id, elapsed_ms = start.elapsed().as_millis() as u64,
                            archive = net.loading_zip, "Remote inspection complete");
                    }
                    let outcome = r.unwrap_or(Err("Unable to inspect this stream."));
                    if outcome.is_err() {
                        let links = direct::links(&net.input);
                        if links.len() > 1 && links.iter().any(|l| !remote_zip::url_hints_zip(l)) {
                            net.source_picker = Some(direct::picker(links));
                            net.zip_preview = None;
                            self.opening_media = None;
                            ctx.request_repaint();
                            return;
                        }
                    }
                    if let Err(error) = &outcome {
                        tracing::warn!(id = net.request_id, cause = error, "remote inspection failed");
                        let input = net.input.clone();
                        net.reject_saved_link(&input, error, &mut self.state);
                    }
                    if let Some((token, previous)) = net.refresh_target.take() {
                        let id = net.request_id;
                        net.dismiss_preview();
                        match outcome {
                            Ok(NetOutcome::DirectPreview(media)) => {
                                self.refresh_browser_link(token, previous, media);
                            }
                            _ => {
                                tracing::warn!(id, token, "Browser refresh did not resolve to a direct stream");
                                self.state.notify("Could not refresh link", "Current playback was left unchanged.");
                            }
                        }
                        return;
                    }
                    if let Some(mut handoff) = net.take_direct_handoff(&outcome) {
                        if let Ok(NetOutcome::DirectPreview(media)) = outcome {
                            net.events = None;
                            net.zip_preview = None;
                            net.lookup = None;
                            if handoff.filename.as_deref().is_none_or(valor_player::is_generic_or_opaque_remote_title) {
                                handoff.filename = media.raw_name.or(media.file_name).or(handoff.filename);
                            }
                            self.play_browser_media(media.url, handoff);
                            return;
                        }
                    }
                    net.accept_probe(outcome);
                }
            }
        }
        if let (Some((target, _)), Some(Ok(NetOutcome::List(_)))) = (&net.resume, &net.result) {
            if let Some(Ok(NetOutcome::List(a))) = net.result.take() {
                save_zip_collection(
                    &self.db,
                    self.state.settings.network_cache.retention_minutes,
                    &net.input,
                    &a,
                );
                let mut matches = a.entries.iter().enumerate().filter(|(_, e)| {
                    e.supported
                        && (item(&e.name, e.size, String::new()).fingerprint == *target
                            || proxy_name(&e.name) == *target)
                });
                if let Some((i, _)) = matches.next().filter(|_| matches.next().is_none()) {
                    net.entries = a.entries.clone();
                    net.opening = !net.enqueue_handoff;
                    let cache = self.state.settings.network_cache;
                    net.run(move || a.select_with_cache(i, cache).map(NetOutcome::from));
                    ctx.request_repaint();
                } else {
                    net.resume = None;
                    net.result = Some(Ok(NetOutcome::List(a)));
                    self.opening_media = None;
                }
            }
        }
        if let Some(Ok(NetOutcome::DirectPreview(media))) = &net.result {
            let fp = valor_core::network_history::key(&media.url);
            if let Some(info) = net.details.take().filter(|_| !self.state.tmdb_overrides.contains_key(&fp)) {
                self.state.tmdb_library_details.insert(fp.clone(), info);
            }
            valor_ui::netflix_library::details::set_preview_pending(ctx, &fp, net.lookup.is_some());
        }
        if net.pending.is_none() && net.result.is_none() {
            if let (Some(fp), Some(info)) = (&self.opening_art, net.details.take()) {
                if self.opening_media.is_some() && !self.state.tmdb_overrides.contains_key(fp) {
                    self.state.tmdb_library_details.insert(fp.clone(), info);
                }
            }
            return;
        }
        if matches!(net.result, Some(Ok(NetOutcome::Play(_)))) {
            let Some(Ok(NetOutcome::Play(stream))) = net.result.take() else { unreachable!() };
            let url = stream.url.clone();
            let mut paths: Vec<_> = stream.urls.iter().map(PathBuf::from).collect();
            let mut start_index = stream.index;
            if net.enqueue_handoff {
                let selected = std::mem::take(&mut net.selected_queue_entries);
                paths = net.entries.iter().enumerate().filter(|(_, e)| e.supported)
                    .zip(&stream.urls).filter(|((idx, _), _)| selected.contains(idx))
                    .map(|(_, url)| PathBuf::from(url)).collect();
                if paths.is_empty() { paths.push(PathBuf::from(&url)); }
                start_index = 0;
            }
            if self.state.settings.network_cache.retention_minutes > 0 {
                checkpoint_zip(&self.db, &net.input, &stream);
            }
            if std::mem::take(&mut net.enqueue_handoff) && (self.state.settings.skin_id == "netflix" || playback_active(self.player.snapshot().read().state)) {
                net.resume = None;
                net.opening = false;
                let playing = net.stream.replace(stream);
                self.register_archives();
                let net = &mut self.network;
                if let Some(queued) = net.stream.take() {
                    queued.pause_prefetch();
                    net.queued_archives.push(queued);
                }
                net.stream = playing;
                self.opening_media = None;
                self.enqueue_browser_items(paths);
                return;
            }
            net.stream = Some(stream);
            net.stream_idle_since = None;
            self.player_error = None;
            self.playback_started_at = chrono::Utc::now();
            self.begin_opening(valor_player::clean_remote_media_title(
                &valor_player::display_name_from_url(&url),
            ));
            let _ = self.player.send(PlayerCommand::Open {
                start_position_secs: self
                    .network
                    .resume
                    .take()
                    .map(|(_, secs)| secs)
                    .unwrap_or_else(|| self.resume_secs_for(std::path::Path::new(&url))),
                paths,
                start_index,
                origin: valor_player::OpenOrigin::default(),
                server_started: false,
            });
            self.register_archives();
            self.state.bump_data_revision();
            self.state.ensure_library_models(&self.items, &self.positions);
            return;
        }
        if self.matcher.is_some() || net.background_inspection() { return; }
        if net.result.is_none() {
            if self.opening_media.is_some() {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    net.pending = None;
                    net.resume = None;
                    self.opening_media = None;
                }
                return;
            }
            if net.opening {
                let title = net.entries.first()
                    .map(|entry| identify(&entry.name).title)
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| valor_player::clean_remote_media_title(
                        &valor_player::display_name_from_url(&net.input),
                    ));
                self.begin_opening(title);
                ctx.request_repaint();
                return;
            }
            if net.archive_hint.as_ref().is_some_and(|rx| rx.try_recv().is_ok()) {
                net.loading_zip = true;
            }
        } else {
            self.opening_media = None;
        }
        let mut cancel = false;
        let mut pick = None;
        let mut retry_open = false;
        let mut edit = false;
        let mut confirm_drive = false;
        let mut paste_retry = false;
        let mut search_tmdb = None;
        let mut apply_tmdb: Option<selector::TmdbMatchItem> = None;
        let has_tmdb_key = !self.tmdb_token.trim().is_empty();
        let mut start_secs = None;
        if net.archive.is_none() {
            if let Some(Ok(NetOutcome::DirectPreview(media))) = &net.result {
                if self.state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                    let (preview, item) = direct::preview(media, &mut self.state, &self.positions);
                    net.archive = Some(preview);
                    if has_tmdb_key && net.lookup_title.is_empty() && item.episode_number.is_some() { self.refresh_matches(vec![item]); }
                }
            } else if let Some(Ok(NetOutcome::List(collection))) = &net.result {
                let mut rows: Vec<_> = collection.entries.iter().enumerate()
                    .filter(|(_, e)| e.supported)
                    .map(|(index,e)| {
                        let mut row = item(&e.name, e.size, format!("http://127.0.0.1:0/valor-zip/{index}"));
                        apply_archive_metadata(&mut row, &self.state);
                        reuse_title_details(&mut row, &mut self.state);
                        (index, row)
                    }).collect();
                let items: Vec<_> = rows.iter().map(|(_,r)| selector::SelectorItem {
                    raw_name: r.file_name.clone().unwrap_or_default(),
                    display_name: r.title.clone(),
                    fingerprint: r.fingerprint.clone(),
                    detail: String::new(),
                    supported: true,
                }).collect();
                net.selector_ui.prepare(&items, &self.state, &self.positions);
                if let Some(mut preview) = net.zip_preview.take() {
                    preview.prefetch(ctx, &self.tmdb_token);
                    preview.reconcile(&items, &mut net.selector_ui);
                }
                if let Some((_, row)) = rows.first_mut() {
                    if let Some(hit) = net.selector_ui.active_match.as_ref().filter(|hit| hit.id > 0
                        && row.tmdb_id.is_none()
                        && (hit.media_type == "tv") == row.episode_number.is_some()
                        && network_titles::title_pattern(&row.title).is_some_and(|p| p.is_match(&hit.title))
                        && row.year.is_none_or(|year| hit.year == year.to_string())) {
                        row.tmdb_id = Some(hit.id);
                        reuse_title_details(row, &mut self.state);
                    }
                }
                let mut history = HashMap::new();
                let mut refresh = Vec::new();
                let mut entries = Vec::new();
                for (index, row) in &mut rows {
                    if let Some(pos) = net.selector_ui.position(&self.positions, &row.fingerprint) {
                        row.duration_secs = pos.duration_secs;
                        history.insert(row.fingerprint.clone(), pos.clone());
                    }
                    let mut media = row.media_item();
                    entries.push((*index, media.clone()));
                    media.file_path = collection.entries[*index].name.clone();
                    refresh.push(media);
                }
                net.archive = Archive::new(entries, history);
                if net.archive.is_none() {
                    net.result = Some(Err("No playable titles found in this archive."));
                } else if has_tmdb_key && (refresh.len() > 1 || refresh[0].episode_number.is_some()) {
                    self.refresh_matches(refresh);
                }
            }
        }
        let net = &mut self.network;
        if let Some(archive) = net.archive.as_mut().filter(|_| !net.selector_ui.show_search) {
            match archive.show(ctx, &mut self.state, &self.positions, &mut self.textures, &mut net.remember) {
                ArchiveAction::None => return,
                ArchiveAction::Close => cancel = true,
                ArchiveAction::AddPart => edit = true,
                ArchiveAction::ChangeMatch(title) => {
                    net.selector_ui.change_match(title, has_tmdb_key);
                    if has_tmdb_key && !net.selector_ui.query.is_empty() {
                        net.selector_ui.search(ctx.clone(), self.tmdb_token.clone(), net.selector_ui.query.clone());
                    }
                    ctx.request_repaint();
                    return;
                }
                ArchiveAction::Queue(indices) => {
                    pick = indices.first().copied();
                    net.selected_queue_entries = indices;
                    net.enqueue_handoff = true;
                }
                ArchiveAction::Play(index, seconds) => {
                    pick = Some(index);
                    start_secs = Some(seconds);
                }
                ArchiveAction::Library(action) => {
                    net.detail_action = Some(action);
                    if !archive.closed() { return; }
                    cancel = true;
                }
            }
        } else if net.result.is_none() && self.state.settings.skin_id.eq_ignore_ascii_case("netflix") {
            if let Some(preview) = net.zip_preview.as_mut().filter(|_| net.loading_zip) {
                preview.prefetch(ctx, &self.tmdb_token);
            }
            let mut heading = net.zip_preview.as_ref().map(selector::ZipPreview::heading);
            if let Some(size) = net.size {
                heading = Some(heading.map_or_else(|| formatted_size(size), |s| format!("{s} · {}", formatted_size(size))));
            }
            let art = net.details.as_ref().and_then(|info| {
                let path = info.backdrop_path.as_ref().or(info.poster_path.as_ref())?;
                self.textures.get_or_request(ctx, &path.to_string_lossy(), Some(path))
            });
            cancel = valor_ui::netflix_library::details::show_remote_loading(ctx, reduced, heading.as_deref(), art);
        } else {
            let modal = stream_ui::contents(parent, reduced, |ui| {
                match &net.result {
                    None => {
                        cancel = if let Some(preview) = net.zip_preview.as_mut().filter(|_| net.loading_zip) {
                            preview.show(ui, reduced, &self.tmdb_token)
                        } else {
                            selector::show_loading(ui, !net.loading_zip, reduced)
                        };
                    }
                    Some(Err(e)) => {
                        let failed_host = net.input.lines().map(str::trim)
                            .find(|line| !line.is_empty())
                            .map(|line| valor_ui::media_stats::inspect_url(line).host)
                            .unwrap_or_default();
                        let (retry, paste_new, change, dismiss) = stream_ui::error_dialog(ui, e, &failed_host);
                        if *e == remote_zip::drive::WARNING {
                            ui.vertical_centered(|ui| {
                                let button = if let Some(t) = valor_ui::playback_dialog::vlc_theme(ctx) {
                                    valor_ui::playback_dialog::vlc_button(t,"Stream anyway",true)
                                } else { stream_ui::primary("Stream anyway", 196., 38.) };
                                confirm_drive = ui.add(button).clicked();
                            });
                        }
                        if let Some(page) = remote_zip::provider_page(&net.input) {
                            ui.hyperlink_to("Open file page in browser", page);
                        }
                        retry_open = retry;
                        paste_retry = paste_new;
                        edit = change;
                        cancel = dismiss;
                    }
                    Some(Ok(NetOutcome::List(_) | NetOutcome::DirectPreview(_))) if net.selector_ui.show_search => {
                        let action = selector::show_match_search(
                            ui, &mut net.selector_ui, &mut self.textures,
                            has_tmdb_key, reduced, &mut net.remember,
                        );
                        search_tmdb = action.search_tmdb;
                        apply_tmdb = action.apply_tmdb;
                    }
                    Some(Ok(NetOutcome::DirectPreview(media))) => {
                        let raw_name = media
                            .raw_name
                            .clone()
                            .or_else(|| media.file_name.clone())
                            .unwrap_or_else(|| valor_player::display_name_from_url(&media.url));
                        let info = identify(&raw_name);
                        let mut detail_parts = Vec::new();
                        if let Some(sz) = media.size_bytes.filter(|&s| s > 0) {
                            detail_parts.push(format!("{:.2} GB", sz as f64 / 1e9));
                        }
                        if let Some(res) = info.resolution.filter(|s| !s.is_empty()) {
                            detail_parts.push(res);
                        }
                        let one = [selector::SelectorItem {
                            raw_name,
                            display_name: media.file_name.clone().unwrap_or_default(),
                            fingerprint: valor_core::network_history::key(&media.url),
                            detail: detail_parts.join(" · "),
                            supported: true,
                        }];
                        net.selector_ui.prepare(&one, &self.state, &self.positions);
                        let action = selector::show_with_tmdb(
                            ui,
                            &one,
                            1,
                            false,
                            reduced,
                            &self.positions,
                            &mut net.remember,
                            &mut net.selector_ui,
                            &mut self.textures,
                            has_tmdb_key,
                        );
                        cancel = action.close;
                        pick = action.pick;
                        search_tmdb = action.search_tmdb;
                        apply_tmdb = action.apply_tmdb;
                    }
                    _ => {}
                }
            });
            cancel |= modal.should_close();
        }
        if let Some(query) = search_tmdb {
            net.selector_ui.search(ctx.clone(), self.tmdb_token.clone(), query);
        }
        if let Some(matched) = apply_tmdb {
            let rows: Vec<_> = match &net.result {
                Some(Ok(NetOutcome::List(a))) => a.entries.iter()
                    .map(|e| item(&e.name, e.size, String::new())).collect(),
                Some(Ok(NetOutcome::DirectPreview(media))) => vec![direct_item(media, None, Some(matched.id))],
                _ => vec![],
            };
            let (overrides, refresh_list): (Vec<_>, Vec<_>) = rows.iter().enumerate()
                .map(|(i, row)| matched_item(row, i, &matched, self.state.tmdb_overrides.get(&row.fingerprint)))
                .unzip();
            if !overrides.is_empty() {
                if let Err(error) = self.db.save_tmdb_mapping(&overrides, matched.id) {
                    net.selector_ui.status = "Could not save this match. The previous match is unchanged.".into();
                    self.persistence_error("Could not save the metadata match", error);
                    return;
                }
                net.archive = None;
                net.selector_ui.selected(matched.clone());
                for ov in &overrides {
                    for row in self.state.all_remote_items.iter_mut().filter(|r| r.fingerprint == ov.fingerprint) {
                        row.tmdb_id = Some(matched.id);
                        row.title = matched.title.clone();
                        row.year = ov.year.or(row.year);
                        row.series_name = ov.series_title.clone();
                        row.season_number = ov.season_number;
                        row.episode_number = ov.episode_number;
                    }
                    if self.state.tmdb_library_details.get(&ov.fingerprint)
                        .is_some_and(|d| d.tmdb_id != matched.id || d.media_type != matched.media_type) {
                        self.state.tmdb_library_details.remove(&ov.fingerprint);
                    }
                    let entry = self.state.media_telemetry.entry(ov.fingerprint.clone()).or_default();
                    entry.fingerprint = ov.fingerprint.clone();
                    entry.tmdb_id = Some(matched.id);
                    entry.vote_average = matched.rating;
                    self.state.tmdb_overrides.insert(ov.fingerprint.clone(), ov.clone());
                }
                if !self.tmdb_token.is_empty() && !refresh_list.is_empty() {
                    self.refresh_matches(refresh_list);
                }
                self.state.bump_data_revision();
            }
        }
        let net = &mut self.network;
        if confirm_drive {
            let input = net.input.clone();
            let stop = net.stop.clone();
            net.run(move || {
                let url = remote_zip::drive::confirmed_url(&input, &stop)?;
                match remote_zip::inspect_events(url, || {}, stop, Arc::new(|_| {}))? {
                    InspectedSource::Direct(media) => Ok(NetOutcome::DirectPreview(media)),
                    InspectedSource::List(collection) => Ok(NetOutcome::List(collection)),
                }
            });
            return;
        }
        if retry_open {
            let enqueue = net.enqueue_handoff;
            let handoff = net.browser_handoff.take();
            net.submit(net.input.clone());
            net.enqueue_handoff = enqueue;
            net.browser_handoff = handoff;
            return;
        }
        if paste_retry {
            match clipboard::read() {
                Ok(link) if net.enqueue_handoff => net.queue_link(link),
                Ok(link) => net.paste(link),
                Err(code) => {
                    let (_, _, help) = valor_ui::playback_dialog::explain(code);
                    net.result = Some(Err(help));
                }
            }
            return;
        }
        if edit {
            self.stream_bar = Some(clipboard::StreamBar::with_parts(
                &net.input,
                net.resume.is_some(),
                matches!(net.result, Some(Ok(NetOutcome::List(_) | NetOutcome::DirectPreview(_)))),
            ));
            cancel = true;
        }
        let prepared = if cancel || pick.is_some() {
            net.archive = None;
            self.hero_preview.stop();
            net.preview_stream.take().and_then(|(index, _, stream)| {
                stream.filter(|_| Some(index) == pick)
            })
        } else {
            None
        };
        if cancel {
            net.dismiss_preview();
            if !edit {
                net.resume = None;
            }
        } else if let Some(i) = pick {
            match net.result.take() {
                Some(Ok(NetOutcome::List(a))) => {
                    save_zip_collection(
                        &self.db,
                        self.state.settings.network_cache.retention_minutes,
                        &net.input,
                        &a,
                    );
                    net.entries = a.entries.clone();
                    let e = &a.entries[i];
                    let fp = item(&e.name, e.size, String::new()).fingerprint;
                    let seconds = start_secs.unwrap_or_default();
                    net.resume = Some((fp, seconds));
                    net.opening = !net.enqueue_handoff;
                    let cache = self.state.settings.network_cache;
                    net.run(move || match prepared {
                        Some(stream) => Ok(NetOutcome::from(remote_zip::Source::Play(stream))),
                        None => a.select_with_cache(i, cache).map(NetOutcome::from),
                    });
                }
                Some(Ok(NetOutcome::DirectPreview(media))) => {
                    let seconds = start_secs.unwrap_or_else(|| self.resume_secs_for(std::path::Path::new(&media.url)));
                    if !self.network.picked_link {
                        if let Some(picker) = direct::alternatives(&media, &self.state, seconds) {
                            self.network.source_picker = Some(picker);
                            ctx.request_repaint();
                            return;
                        }
                    }
                    self.play_direct(media, seconds);
                }
                _ => {}
            }
        }
    }

    pub(super) fn enqueue_media_paths(&mut self, paths: Vec<PathBuf>, snapshot: &valor_player::PlayerSnapshot) {
        let mut ready = Vec::new();
        let mut remaining = paths.into_iter();
        while let Some(path) = remaining.next() {
            let url = path.to_string_lossy();
            if url.starts_with("http://127.0.0.1:") && url.contains("/valor-zip/")
                && !self.network.stream.iter().chain(&self.network.queued_archives)
                    .any(|s| s.urls.iter().any(|u| u == url.as_ref())) {
                if let Some(row) = self.state.all_remote_items.iter().find(|r| r.matches_stream(&url)) {
                    if let Some(link) = self.network.saved.get(&row.fingerprint).cloned() {
                        self.network.open(link.as_ref().clone());
                        self.network.resume = Some((row.fingerprint.clone(), 0.));
                        self.network.enqueue_handoff = true;
                        self.network.pending_paths.extend(remaining);
                        break;
                    }
                }
                self.state.notify("Unavailable episode", "Open the archive again to refresh the link.");
                continue;
            }
            ready.push(path);
        }
        if ready.is_empty() { return; }
        if playback_active(snapshot.state) {
            if let Err(error) = self.player.send(PlayerCommand::Enqueue { token: snapshot.token, paths: ready }) {
                self.state.notify("Could not queue media", error);
            }
        } else {
            if self.state.settings.skin_id == "netflix" {
                self.library_queue.append(ready);
                self.state.netflix_detail = None;
                self.state.selected_series = None;
            } else {
                self.open_explicit_queue(ready);
            }
        }
    }

    pub(super) fn open_browser_handoff(
        &mut self,
        url: String,
        filename: Option<String>,
        tmdb_id: Option<u64>,
        title: Option<String>,
        media_type: Option<String>,
    ) {
        if self.network.pending.is_some() && self.network.browser_handoff.is_some()
            && self.network.input == url { return; }
        self.network.replace_pending_drive(&url);
        self.network.incoming.retain(|(pending, _)| pending != &url);
        self.network.incoming.push_back((url, BrowserHandoff { filename, tmdb_id, title, media_type }));
    }

    fn poll_browser_handoffs(&mut self, ctx: &egui::Context) {
        if self.network.busy() || self.matcher.is_some() { return; }
        let Some((link, incoming)) = self.network.incoming.front() else { return };
        let mut enqueue = false;
        let (active, token, path) = {
            let shared = self.player.snapshot();
            let snapshot = shared.read();
            (playback_active(snapshot.state), snapshot.token, snapshot.path.clone())
        };
        let refresh = path.filter(|path| active && self.state.all_remote_items.iter().any(|row|
            row.stream_url == path.to_string_lossy() && matches_active_handoff(row, link, incoming)));
        if active && refresh.is_none() {
            let poster = incoming.tmdb_id.and_then(|id| self.state.tmdb_library_details.values()
                .chain(self.state.tmdb_series_cache.values())
                .find(|info| info.tmdb_id == id && incoming.media_type.as_ref().is_none_or(|kind| *kind == info.media_type)))
                .and_then(|info| info.poster_path.as_ref())
                .and_then(|path| self.textures.get_or_request(ctx, &format!("handoff:{}", path.display()), Some(path)))
                .map(|t| t.id());
            use handoff_dialog::Choice;
            match handoff_dialog::show(ctx, &self.tokens, link, incoming, poster) {
                Choice::Wait => return,
                Choice::Cancel => {
                    self.network.incoming.pop_front();
                    ctx.request_repaint();
                    return;
                }
                Choice::Queue => enqueue = true,
                Choice::Play => {}
            }
            tracing::debug!(enqueue, "Browser handoff action selected");
        }
        let Some((url, handoff)) = self.network.incoming.pop_front() else { return };
        self.player_error = None;
        self.stream_bar = None;
        valor_player::disk_cache::drive_event(&url, if refresh.is_some() { "handoff-refresh" } else { "handoff-open" });
        self.network.open_handoff(url, handoff);
        self.network.refresh_target = refresh.map(|path| (token, path));
        self.network.enqueue_handoff = enqueue;
        ctx.request_repaint();
    }

    fn refresh_browser_link(&mut self, token: u64, previous: PathBuf, media: DirectMedia) {
        if self.player.refresh_direct_link(token, &previous, &media.url) {
            self.record_link_refresh(&previous, media.url);
        } else {
            self.state.notify("Could not refresh link", "The player could not switch to the new source.");
        }
    }

    pub(super) fn record_link_refresh(&mut self, previous: &std::path::Path, url: String) {
        let Some(row) = self.state.all_remote_items.iter_mut()
            .find(|row| row.server_kind == "network-direct" && row.stream_url == previous.to_string_lossy())
        else { return };
        let key = row.fingerprint.clone();
        row.stream_url = url.clone();
        let expiry = valor_ui::media_stats::inspect_url(&url).expires_at_unix;
        if let Some(name) = self.remote_name_cache.remove(previous.to_string_lossy().as_ref()) {
            self.remote_name_cache.insert(url.clone(), name);
        }
        self.state.file_share.select(Some(&url));
        self.state.live_temp_links.insert(key.clone(), (url.clone(), expiry));
        self.remote_stream_urls.insert(key, url);
        Self::save_live_temp_links(&self.db, &mut self.state.live_temp_links, &mut self.remote_stream_urls);
        let rows: Vec<_> = self.state.all_remote_items.iter()
            .filter(|item| item.server_kind == "network-direct").cloned().collect();
        self.save_direct_catalog(&rows);
        self.state.bump_data_revision();
        self.state.ensure_library_models(&self.items, &self.positions);
        self.state.notify("Link refreshed", "Resuming from the current position.");
    }

    fn enqueue_browser_items(&mut self, paths: Vec<PathBuf>) {
        if self.state.settings.skin_id == "netflix" && !playback_active(self.player.snapshot().read().state) {
            self.community.queued(None, self.library_queue.paths.len(), paths.clone());
            self.library_queue.append(paths);
            return;
        }
        let (token, start) = {
            let snap = self.player.snapshot();
            let snap = snap.read();
            (snap.token, snap.queue.len())
        };
        match self.player.send(PlayerCommand::Enqueue { token, paths: paths.clone() }) {
            Ok(()) => self.community.queued(Some(token), start, paths),
            Err(error) => self.state.notify("Could not queue media", error),
        }
    }

    fn play_browser_media(&mut self, url: String, handoff: BrowserHandoff) {
        let BrowserHandoff { filename, tmdb_id, title, media_type } = handoff;
        let path = std::path::Path::new(&url);
        let filename = filename.or_else(|| title.clone())
            .unwrap_or_else(|| valor_player::display_name_from_url(&url));
        let mut row = handoff_row(&url, &filename, tmdb_id, title, media_type.as_deref());
        let key = browser_identity(&row, &filename);
        if let Some(ref key) = key {
            self.remote_stream_urls.retain(|fp, u| !(fp.starts_with("temporary-stream:handoff-") && u == &url && fp != key));
            self.state.live_temp_links.retain(|fp, (u, _)| !(fp.starts_with("temporary-stream:handoff-") && u == &url && fp != key));
            let expiry = valor_ui::media_stats::inspect_url(&url).expires_at_unix;
            self.state.live_temp_links.insert(key.clone(), (url.clone(), expiry));
            self.remote_stream_urls.insert(key.clone(), url.clone());
            Self::save_live_temp_links(&self.db, &mut self.state.live_temp_links, &mut self.remote_stream_urls);
            row.fingerprint = key.clone();
            row.id = row.fingerprint.clone();
            let cache_name = if tmdb_id.is_some() { row.playback_title() } else { filename.clone() };
            self.remote_name_cache.insert(url.clone(), Some(cache_name.clone()));
            self.remote_name_cache.insert(row.fingerprint.clone(), Some(cache_name));
        } else {
            self.remote_stream_urls.retain(|fp, u| !(fp.starts_with("temporary-stream:handoff-") && u == &url));
            self.state.live_temp_links.retain(|fp, (u, _)| !(fp.starts_with("temporary-stream:handoff-") && u == &url));
            Self::save_live_temp_links(&self.db, &mut self.state.live_temp_links, &mut self.remote_stream_urls);
        }
        self.state.all_remote_items.retain(|item| item.fingerprint != row.fingerprint && !item.matches_stream(&url));
        self.state.set_server_connected(&row.server_id, true);
        self.state.all_remote_items.insert(0, row.clone());
        let rows: Vec<_> = self.state.all_remote_items.iter()
            .filter(|item| item.server_kind == "network-direct").cloned().collect();
        self.save_direct_catalog(&rows);
        self.state.bump_data_revision();
        self.state.ensure_library_models(&self.items, &self.positions);
        if std::mem::take(&mut self.network.enqueue_handoff) && (self.state.settings.skin_id == "netflix" || playback_active(self.player.snapshot().read().state)) {
            self.enqueue_browser_items(vec![PathBuf::from(&url)]);
            return;
        }
        let mut seconds = self.resume_secs_for(path);
        if seconds <= 0.0 && tmdb_id.is_some() && self.state.settings.save_playback_progress {
            let without_tmdb = handoff_row(&url, &filename, None, None, None);
            if let Some(alt_key) = browser_filename_identity(&without_tmdb, &filename) {
                if let Some(pos) = self.positions.get(&alt_key).filter(|p| !p.completed) {
                    seconds = pos.position_secs;
                }
            }
        }
        self.player_error = None;
        self.playback_started_at = chrono::Utc::now();
        self.begin_opening(row.playback_title());
        self.opening_art = Some(row.fingerprint.clone());
        self.open_remote_media(url, seconds, Some(row));
    }

    fn play_direct(&mut self, media: DirectMedia, resume_secs: f64) {
        tracing::info!(resume = resume_secs > 0.0, "remote play");
        let reg = self.register_direct_item(&media);
        let display_title = self
            .state
            .tmdb_overrides
            .get(&reg.fingerprint)
            .and_then(|o| o.title.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&reg.title)
            .to_owned();
        if let Some(title_hint) = media
            .file_name
            .as_deref()
            .or(media.raw_name.as_deref())
            .map(valor_player::clean_remote_media_title)
            .filter(|s| !valor_player::is_generic_or_opaque_remote_title(s))
        {
            self.remote_name_cache
                .entry(media.url.clone())
                .or_insert(Some(title_hint.clone()));
            self.remote_name_cache
                .entry(reg.fingerprint.clone())
                .or_insert(Some(title_hint));
        }
        self.network.stream = None;
        self.network.stream_idle_since = None;
        self.network.refresh_availability(&mut self.state);
        self.player_error = None;
        self.playback_started_at = chrono::Utc::now();
        self.begin_opening(display_title);
        self.opening_art = Some(reg.fingerprint.clone());
        self.open_remote_media(media.url, resume_secs, Some(reg));
    }
}

fn probe_source_speed(url: &str) -> Result<(u32, u32), &'static str> {
    remote_zip::probe_speed(url)
}

fn playback_active(state: PlaybackState) -> bool {
    !matches!(state, PlaybackState::Idle | PlaybackState::Finished | PlaybackState::Error)
}

fn should_expire_zip_stream(retention_minutes: i32, elapsed: std::time::Duration) -> bool {
    retention_minutes <= 0
        || elapsed >= std::time::Duration::from_secs(retention_minutes as u64 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_refresh_requires_a_matching_direct_item() {
        let old = "https://old.example/file?sig=old";
        let new = "https://new.example/file?sig=new";
        let name = "Orbit.S01E02.mkv";
        let row = handoff_row(old, name, None, None, None);
        let incoming = |filename: &str| BrowserHandoff {
            filename: Some(filename.into()), tmdb_id: None, title: None, media_type: None,
        };
        assert!(matches_active_handoff(&row, new, &incoming(name)));
        assert!(!matches_active_handoff(&row, new, &incoming("Orbit.S01E03.mkv")));
        assert!(!matches_active_handoff(&row, new, &incoming("Orbit.S02E02.mkv")));
        assert!(!matches_active_handoff(&row, new, &incoming("Other.S01E02.mkv")));
        assert!(!matches_active_handoff(&row, new, &incoming("Orbit.zip")));
        let generic = handoff_row(old, "video.mp4", None, None, None);
        assert!(!matches_active_handoff(&generic, new, &incoming("video.mp4")));
        let episode = handoff_row(old, name, Some(42), None, Some("tv"));
        let mut next = incoming("Orbit.S01E02.720p.mp4");
        next.tmdb_id = Some(42);
        assert!(matches_active_handoff(&episode, new, &next));
        next.filename = Some("Orbit.S01E03.mp4".into());
        assert!(!matches_active_handoff(&episode, new, &next));
    }

    #[test]
    fn drive_handoff_matches_file_id_before_title() {
        let link = "https://drive.usercontent.google.com/download?id=a&uuid=old";
        let current = handoff_row(link, "Film.mkv", None, None, None);
        let mut next = sample_handoff();
        next.filename = Some("Film.mkv".into());
        assert!(matches_active_handoff(&current, &link.replace("old","new"), &next));
        assert!(!matches_active_handoff(&current, &link.replace("id=a","id=b"), &next));
    }

    #[test]
    fn drive_handoff_replaces_only_the_same_file() {
        let mut net = Network::default();
        for id in ["a", "b", "a"] {
            net.incoming.push_back((format!("https://drive.usercontent.google.com/download?id={id}&uuid=old"),sample_handoff()));
        }
        net.replace_pending_drive("https://drive.usercontent.google.com/download?id=a&uuid=new");
        assert_eq!(net.incoming.len(),1);
        assert!(net.incoming[0].0.contains("id=b"));
    }

    #[test]
    fn queue_handoff_bypasses_details_even_without_browser_metadata() {
        for browser in [true, false] {
            let mut net = Network::default();
            net.enqueue_handoff = true;
            net.browser_handoff = browser.then(sample_handoff);
            let result = Ok(NetOutcome::DirectPreview(DirectMedia {
                url: "https://example.org/movie.mkv".into(),
                raw_name: None, file_name: None, size_bytes: None,
            }));
            let handoff = net.take_direct_handoff(&result).expect("must bypass details");
            assert_eq!(handoff.tmdb_id, browser.then_some(123));
            assert!(net.result.is_none() && net.archive.is_none());
            assert!(Network::default().take_direct_handoff(&result).is_none());
        }
    }

    #[test]
    fn queue_inspection_keeps_loading_modal_off_player() {
        let mut net = Network::default();
        let (tx, rx) = mpsc::channel();
        net.pending = Some(rx);
        assert!(!net.background_inspection());
        net.enqueue_handoff = true;
        assert!(net.background_inspection());
        tx.send(Err("Inspection failed")).unwrap();
        let result = net.pending.take().unwrap().try_recv().unwrap();
        net.accept_probe(result);
        assert!(!net.background_inspection());
        net.dismiss_preview();
        assert!(!net.background_inspection());
    }

    #[test]
    fn browser_handoff_choice_respects_playback_and_cancellation() {
        for state in [PlaybackState::Playing, PlaybackState::Paused, PlaybackState::Loading, PlaybackState::Buffering] {
            assert!(playback_active(state));
        }
        for state in [PlaybackState::Idle, PlaybackState::Finished, PlaybackState::Error] {
            assert!(!playback_active(state));
        }
        let mut net = Network::default();
        net.enqueue_handoff = true;
        net.dismiss_preview();
        assert!(!net.enqueue_handoff);
    }

    #[test]
    fn removing_a_handoff_keeps_its_history_and_hides_duplicate_tiles() {
        let mut state = ShellState::default();
        let row = handoff_row("https://example.org/download", "Pilot.mkv", Some(123),
            Some("Demo".to_owned()), Some("movie"));
        let fp = row.fingerprint.clone();
        state.set_server_connected(&row.server_id, true);
        state.history_metadata.insert(fp.clone(), row.media_item());
        state.network_tiles.insert(fp.clone(), row.media_item());
        state.all_remote_items.push(row);
        state.ensure_library_models(&[], &Default::default());
        assert_eq!(state.library_cache.active_items.len(), 1);
        state.removed_from_library.insert(fp.clone());
        state.bump_data_revision();
        state.ensure_library_models(&[], &Default::default());
        assert!(state.library_cache.active_items.is_empty());
        assert!(state.history_metadata.contains_key(&fp));
    }

    fn sample_handoff() -> BrowserHandoff {
        BrowserHandoff {
            filename: Some("download".into()),
            tmdb_id: Some(123),
            title: Some("Series".into()),
            media_type: Some("tv".into()),
        }
    }

    #[test]
    fn opaque_browser_archive_reaches_network_episode_picker() {
        use std::io::{BufRead, BufReader, Write};
        use valor_player::disk_cache::{set_request_headers, RequestHeaders};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/download?id=test", listener.local_addr().unwrap());
        set_request_headers(&url, RequestHeaders {
            user_agent: Some("ValorTestBrowser".into()),
            ..Default::default()
        }).unwrap();
        let server = std::thread::spawn(move || {
            let zip = include_bytes!("fixtures/episodes.zip");
            // Short prefix forces a second request for the archive directory.
            for len in [32, zip.len()] {
                let (mut socket, _) = listener.accept().unwrap();
                let headers = BufReader::new(&socket).lines().map(Result::unwrap)
                    .take_while(|line| !line.is_empty()).collect::<Vec<_>>();
                assert!(headers.iter().any(|h| h.eq_ignore_ascii_case("user-agent: ValorTestBrowser")));
                write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nContent-Range: bytes 0-{}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n", len - 1, zip.len()).unwrap();
                socket.write_all(&zip[..len]).unwrap();
            }
        });
        let mut net = Network::default();
        net.open_handoff(url, sample_handoff());
        net.enqueue_handoff = true;
        let result = net.pending.take().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(net.take_direct_handoff(&result).is_none());
        net.accept_probe(result);
        assert!(!net.background_inspection());
        assert!(net.resume.is_none());
        let NetOutcome::List(mut list) = net.result.take().unwrap().unwrap() else { panic!("expected picker") };
        assert_eq!(list.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Series.S01E01.mkv", "Series.S01E02.mkv"]);
        list.entries.truncate(1);
        net.accept_probe(Ok(NetOutcome::List(list)));
        assert!(net.resume.is_some(), "single playable entry skips the details picker");
        server.join().unwrap();
    }

    #[test]
    fn direct_browser_media_keeps_metadata_until_replaced() {
        let mut net = Network::default();
        net.open_handoff("https://example.org/live.m3u8".into(), sample_handoff());
        let result = net.pending.take().unwrap().recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(net.take_direct_handoff(&result).unwrap().tmdb_id, Some(123));
        net.open_handoff("https://example.org/live.m3u8".into(), sample_handoff());
        net.open("https://example.org/other.m3u8".into());
        assert!(net.browser_handoff.is_none());
    }

    #[test]
    fn remote_handoff_reuses_progress_after_url_rotation() {
        let key = |url: &str, name: &str, tmdb| {
            let media = DirectMedia { url: url.into(), raw_name: Some(name.into()), file_name: None, size_bytes: None };
            browser_identity(&direct_item(&media, None, tmdb), name)
        };
        let old = "https://old.example/123?sig=a";
        let new = "https://new.example/456?sig=b";
        let name = "Show.S01E03.1080p.mkv";
        let positions = HashMap::from([(key(old, name, Some(55)).unwrap(), 93)]);
        assert_eq!(positions.get(&key(new, "Show.S01E03.720p.mp4", Some(55)).unwrap()), Some(&93));
        assert!(!positions.contains_key(&key(new, "Show.S01E04.mkv", Some(55)).unwrap()));
        assert_eq!(key(old, name, None).unwrap(), key(new, name, None).unwrap());
        assert_eq!(key(new, "video.mp4", None), None);
        assert_eq!(key(new, "download!.mkv", None), None);

        let tv_opaque = handoff_row(new, "Pilot.mkv", Some(1396), Some("Breaking Bad".into()), Some("tv"));
        assert_eq!(tv_opaque.kind, "episode");
        assert_eq!(tv_opaque.series_name.as_deref(), Some("Breaking Bad"));
        assert_eq!(
            browser_identity(&tv_opaque, "Pilot.mkv"),
            browser_identity(&handoff_row(old, "video.mp4", Some(1396), Some("Breaking Bad".into()), Some("tv")), "video.mp4")
        );
    }

    #[test]
    fn zip_background_validation_preserves_only_matching_offsets() {
        let db = valor_core::db::Database::in_memory().unwrap();
        let mut cached = remote_zip::CachedCollection {
            archives: vec![remote_zip::CachedArchive {
                url: "http://127.0.0.1:1/archive".into(), len: 5000, tag: Some("v1".into()),
                entries: vec![], starts: [(100, 145)].into(),
            }],
            entries: vec![], saved_at_epoch_secs: 0,
        };
        let save = |index| save_zip_collection(&db, 5, "link",
            &remote_zip::Collection::from_cached(index).unwrap());
        let starts = || load_zip_collection(&db, 5, "link").unwrap().to_cached(0).archives[0].starts.clone();
        save(cached.clone());
        cached.archives[0].starts.clear();
        save(cached.clone());
        assert_eq!(starts().get(&100), Some(&145));
        cached.archives[0].tag = Some("v2".into());
        save(cached);
        assert!(starts().is_empty());
    }

    #[test]
    fn direct_paste_after_archive_retry_uses_its_own_preview_and_position() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/Ghost.Soldier.2026.mkv", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            for line in BufReader::new(&socket).lines() {
                if line.unwrap().is_empty() { break; }
            }
            socket.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Type: video/x-matroska\r\nContent-Length: 4\r\nContent-Range: bytes 0-3/4\r\nConnection: close\r\n\r\n\x1a\x45\xdf\xa3").unwrap();
        });
        let mut net = Network::default();
        net.resume = Some(("zip-anatomy-of-a-fall".into(), 1240.));
        net.accept_probe(Err("Connection failed"));
        assert!(net.resuming());
        net.submit(url.clone());
        let result = net.pending.take().unwrap().recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        net.accept_probe(result);
        assert!(!net.resuming());
        assert!(matches!(&net.result, Some(Ok(NetOutcome::DirectPreview(media)))
            if media.url == url && media.size_bytes == Some(4)));
        assert!(net.preview_path(std::path::Path::new(&url), Default::default(), &egui::Context::default()).is_none());
        server.join().unwrap();
    }

    #[test]
    fn archive_reuses_matching_movie_across_releases() {
        let mut state = ShellState::new();
        state.tmdb_library_details.insert("previous".into(), valor_ui::shell_state::TmdbSeriesInfo {
            name: "Don't Move".into(), release_year: "2024".into(), media_type: "movie".into(),
            tmdb_id: 1063877, overview: "Saved overview".into(), ..Default::default()
        });
        let mut row = item("Dont.Move.2024.2160p.mkv", 456, String::new());
        reuse_title_details(&mut row, &mut state);
        assert_eq!(row.tmdb_id, Some(1063877));
        assert_eq!(state.tmdb_library_details[&row.fingerprint].overview, "Saved overview");
        let mut other = item("Dont.Move.2004.mkv", 123, String::new());
        reuse_title_details(&mut other, &mut state);
        assert_eq!(other.tmdb_id, None);
    }

    #[test]
    fn pasted_zip_refreshes_resume_after_movie_match() {
        use egui::{Event, PointerButton, RawInput};
        use valor_core::models::PlaybackPosition;

        let ctx = egui::Context::default();
        valor_ui::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let mut old = item("The.Voyeurs.2021.1080p.mkv", 123, String::new());
        old.tmdb_id = Some(645710);
        let new = item("The.Voyeurs.2021.2160p.mkv", 456,
            "http://127.0.0.1:0/valor-zip/7".into());
        assert_ne!(old.fingerprint, new.fingerprint);
        let mut history = HashMap::from([(old.fingerprint.clone(), PlaybackPosition {
            fingerprint: old.fingerprint.clone(), position_secs: 3197., duration_secs: 6980.,
            completed: false, updated_at: chrono::Utc::now(),
        })]);
        state.all_remote_items.push(old.clone());
        let mut archive = Archive::new(vec![(7, new.media_item())], HashMap::new()).unwrap();
        let mut textures = valor_ui::LruTextureCache::new();
        let mut clicked = None;
        let mut frame = |state: &mut ShellState, history: &HashMap<_, _>, time, events, label| {
            let mut out = ctx.run_ui(RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100., 920.))),
                time: Some(time), events, ..Default::default()
            }, |ui| {
                if let ArchiveAction::Play(i, secs) = archive.show(ui.ctx(), state, history, &mut textures, &mut true) {
                    clicked = Some((i, secs));
                }
            });
            out.textures_delta.clear();
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size()/2.),
                _ => None
            })
        };
        frame(&mut state, &history, 0., vec![], "Play");
        assert!(frame(&mut state, &history, 0.5, vec![], "Play").is_some());
        state.media_telemetry.entry(new.fingerprint).or_default().tmdb_id = Some(645710);
        state.bump_data_revision();
        assert!(frame(&mut state, &history, 0.6, vec![], "Resume").is_some());
        history.get_mut(&old.fingerprint).unwrap().completed = true;
        state.bump_data_revision();
        assert!(frame(&mut state, &history, 0.7, vec![], "Play").is_some());
        history.get_mut(&old.fingerprint).unwrap().completed = false;
        state.bump_data_revision();
        let pos = frame(&mut state, &history, 0.8, vec![], "Resume").unwrap();
        for pressed in [true, false] {
            frame(&mut state, &history, if pressed { 0.9 } else { 1. }, vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() },
            ], "Resume");
        }
        assert_eq!(clicked, Some((7, 3197.)));
    }

    #[test]
    fn archive_details_play_original_entry_and_unfinished_position() {
        use egui::{Event, PointerButton, RawInput};
        use valor_core::models::PlaybackPosition;
        let entry = |n, name| (n, item(name, 123, format!("http://127.0.0.1:0/valor-zip/{n}")).media_item());
        let movie = entry(4, "Closer.2004.1080p.mkv");
        let first = entry(9, "Secret.Service.S01E01.1080p.mkv");
        let next = entry(2, "Secret.Service.S01E02.1080p.mkv");
        for (entries, completed, seconds, index, expected) in [
            (vec![movie.clone()], false, 0., 4, 0.),
            (vec![movie], false, 76., 4, 76.),
            (vec![next.clone()], false, 0., 2, 0.),
            (vec![next.clone(),first.clone()], false, 0., 9, 0.),
            (vec![next.clone(),first.clone()], true, 300., 2, 0.),
            (vec![next,first], false, 81., 9, 81.),
        ] {
            let ctx = egui::Context::default();
            valor_ui::cnx_theme::install_cnx_fonts(&ctx);
            let mut state = ShellState::new();
            state.settings.skin_id = "netflix".into();
            let mut textures = valor_ui::LruTextureCache::new();
            let mut positions = HashMap::new();
            if seconds > 0. {
                let fp = entries.last().unwrap().1.fingerprint.clone();
                positions.insert(fp.clone(), PlaybackPosition {
                    fingerprint: fp, position_secs: seconds, duration_secs: 300.,
                    completed, updated_at: chrono::Utc::now(),
                });
            }
            let mut archive = Archive::new(entries, positions).unwrap();
            assert_eq!(archive.selected_series().is_some(), index != 4);
            let mut clicked = None;
            let mut frame = |time, events| {
                let mut out = ctx.run_ui(RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.,920.))),
                time: Some(time), events, ..Default::default()
            }, |ui| {
                if let ArchiveAction::Play(i, secs) = archive.show(ui.ctx(), &mut state, &Default::default(), &mut textures, &mut true) {
                    clicked = Some((i, secs));
                }
            });
                out.textures_delta.clear();
                out
            };
            let _ = frame(0., vec![]);
            let out = frame(0.5, vec![]);
            let label = if expected > 0. { "Resume" } else { "Play" };
            let pos = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size()/2.),
                _ => None
            }).expect("primary action");
            for pressed in [true, false] {
                let _ = frame(if pressed { 0.6 } else { 0.7 }, vec![Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
            assert_eq!(clicked, Some((index, expected)));
            assert!(state.netflix_detail.is_none());
        }
    }

    #[test]
    fn zip_stream_retention_respects_configured_minutes() {
        assert!(should_expire_zip_stream(0, std::time::Duration::from_secs(0)));
        assert!(!should_expire_zip_stream(10, std::time::Duration::from_secs(599)));
        assert!(should_expire_zip_stream(10, std::time::Duration::from_secs(600)));
    }
    #[test]
    fn unavailable_archive_episodes_keep_metadata_but_skip_playback() {
        let mut state = valor_ui::shell_state::ShellState::default();
        let mut net = Network::default();
        for n in 1..=4 {
            let row = item(&format!("Demo.Show.S01E{n:02}.mkv"), 100,
                format!("http://127.0.0.1:0/valor-zip/{n}"));
            state.set_server_connected(&row.server_id, true);
            if n > 1 {
                let link = if n == 4 { "https://example.org/live.zip" } else { "https://example.org/old.zip" };
                net.saved.insert(row.fingerprint.clone(), Arc::new(link.into()));
            }
            state.all_remote_items.push(row);
        }
        net.refresh_availability(&mut state);
        assert!(!state.all_remote_items[0].playable());
        net.reject_saved_link("https://example.org/old.zip", "Timeout", &mut state);
        assert!(state.all_remote_items[1].playable());
        net.reject_saved_link("https://example.org/old.zip", remote_zip::ACCESS_DENIED, &mut state);
        state.ensure_library_models(&[], &Default::default());
        let series = &state.library_cache.series[0];
        assert_eq!(series.episodes.len(), 4);
        assert_eq!(series.episodes.iter().filter(|e| e.is_missing).count(), 3);
        assert_eq!(series.next_episode_item.as_ref().unwrap().episode_number, Some(4));
        let data = valor_ui::series_provider::build_series_data(
            Some(std::path::Path::new(&state.all_remote_items[3].stream_url)), &[],
            &state.all_remote_items, &Default::default(), &[], &Default::default()).unwrap();
        assert_eq!(data.seasons[0].episodes.iter().filter(|e| e.is_available).count(), 1);
        net.saved.insert(state.all_remote_items[0].fingerprint.clone(), Arc::new("https://example.org/new.zip".into()));
        net.refresh_availability(&mut state);
        assert!(state.all_remote_items[0].playable());
    }

    #[test]
    fn zip_catalog_drives_library_and_player() {
        let mut state = valor_ui::shell_state::ShellState::default();
        for n in 1..=12 {
            let name=format!("Our.Sticky.Love.S01E{n:02}.Episode.{n}.2160p.NF.WEB-DL.MULTi.DDP5.1.Atmos.DV.HDR.H.265-4kHdHub.Com.mkv");
            let r = item(
                &name,
                123,
                format!("http://127.0.0.1:1234/valor-zip/secret/{n}/{name}"),
            );
            assert_eq!(r.title, "Our Sticky Love");
            assert_eq!(r.episode_number, Some(n));
            assert_eq!(
                r.fingerprint,
                item(&name, 123, "http://another".into()).fingerprint
            );
            state.set_server_connected(&r.server_id, true);
            state.all_remote_items.push(r);
        }
        state.ensure_library_models(&[], &Default::default());
        assert_eq!(state.library_cache.series.len(), 1);
        assert_eq!(state.library_cache.series[0].episodes.len(), 12);
        let path = std::path::Path::new(&state.all_remote_items[4].stream_url);
        let data = valor_ui::series_provider::build_series_data(
            Some(path),
            &[],
            &state.all_remote_items,
            &Default::default(),
            &[],
            &Default::default(),
        )
        .unwrap();
        assert!(data.has_episodes());
        assert_eq!(data.seasons[0].episodes.len(), 12);
    }

    #[test]
    fn direct_movie_item_classifies_as_movie_without_season_or_episode() {
        let mut state = valor_ui::shell_state::ShellState::default();
        let media = DirectMedia {
            url: "https://cdn.example.org/Anatomy.of.a.Fall.2024.1080p.mkv".into(),
            raw_name: Some("Anatomy.of.a.Fall.2024.1080p.mkv".into()),
            file_name: Some("Anatomy of a Fall (2024)".into()),
            size_bytes: Some(35_344_847_004),
        };
        let row = direct_item(&media, None, Some(915935));
        assert_eq!(row.kind, "movie");
        assert_eq!(row.season_number, None);
        assert_eq!(row.episode_number, None);
        assert_eq!(row.height, Some(1080));
        assert_eq!(row.server_kind, "network-direct");
        state.set_server_connected(&row.server_id, true);
        state.all_remote_items.push(row);
        state.ensure_library_models(&[], &Default::default());
        assert_eq!(state.library_cache.movies.len(), 1);
        assert_eq!(state.library_cache.series.len(), 0);
        assert_eq!(state.library_cache.movies[0].display_title, "Anatomy of a Fall");
    }
}

#[test]
fn replacing_remote_request_cancels_old_preview() {
    let mut net = Network::default();
    net.submit("rtsp://localhost/first".into());
    let old = net.stop.clone();
    let id = net.request_id;
    net.submit("rtsp://localhost/second".into());
    assert!(old.is_cancelled());
    assert!(!net.stop.is_cancelled());
    assert_ne!(net.request_id, id);
    let result = net.pending.take().unwrap().recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    assert!(matches!(result, Ok(NetOutcome::DirectPreview(media)) if media.url.ends_with("/second")));
}

#[test]
fn remote_episode_tokens_and_movie_numbers() {
    assert_eq!(identify("1917.2019").year, Some(2019));
    assert_eq!(identify("Blade.Runner.2049.2017").title, "Blade Runner 2049");
    assert_eq!(identify("Example.HDR10.REMUX-GRP.mkv").title, "Example");
    for (file, title, year) in [("1917.2019.mkv", "1917", 2019), ("Blade%20Runner.2049.2017.1080p-GROUP.mkv", "Blade Runner 2049", 2017)] {
        let parsed = identify(file);
        assert_eq!((parsed.title.as_str(), parsed.year), (title, Some(year)));
    }
    for (name, season, ep) in [
        ("Show.1x02.mkv", 1, 2),
        ("On.Your.Ground.S01E01.1080p.DSNP.WEB-DL.AAC2.0.H.264-Marco.mkv", 1, 1),
        ("Show/Season 2/E03.mkv", 2, 3),
        ("Show/Season 2/04.mkv", 2, 4),
        ("Show-E05.mkv", 1, 5),
        ("Show.Season.3.Episode.06.mkv", 3, 6),
        ("Show_2x07.mkv", 2, 7),
    ] {
        let parsed = identify(name);
        assert_eq!((parsed.season, parsed.episode), (Some(season), Some(ep)), "{name}");
    }
    for name in ["Blade.Runner.2049.2017.2160p.mkv", "Movie.2.1080p.x264.mkv"] {
        assert_eq!(identify(name).episode, None);
    }
}
